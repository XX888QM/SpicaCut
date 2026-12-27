
use crate::editor::Sessions;
use crate::error::{CmdError, Res};
use crate::settings::SettingsStore;
use crate::Emit;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use yunxin_ai::{
    Agent, AgentEvent, AgentSettings, ChatClient, ClientOptions, History, Provider, Role,
};
use yunxin_mcp::{Note, Reply, Say};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChatLine {
    pub role: &'static str,
    pub text: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
}

const REFS_HEAD: &str = "\n\n【用户在时间线上选中的片段】（说“这几段”“选中的”就是它们；改它们时 clip 用这里的 id）";
const MAX_REFS: usize = 50;

fn refs_text(p: &yunxin_core::Project, clips: &[String]) -> Res<String> {
    if clips.len() > MAX_REFS {
        return Err(CmdError::invalid(if crate::lang::en() { format!("Pick at most {MAX_REFS} clips at a time") } else { format!("一次最多带 {MAX_REFS} 段，少选几段") }));
    }
    let mut o = REFS_HEAD.to_string();
    for id in clips {
        let (t, c) = yunxin_core::query::find_clip(p, &yunxin_core::Id(id.clone()))
            .ok_or_else(|| CmdError::invalid(if crate::lang::en() { format!("Clip {id} is no longer on the timeline. Pick it again") } else { format!("片段 {id} 已经不在时间线上了，重新选一下") }))?;
        let tool = json!({ "clip": c.id, "track": t.id, "start": c.start, "end": c.end() });
        let label = format!(
            "{}「{}」{}–{}",
            c.source.label(),
            yunxin_core::query::display_name(c),
            yunxin_core::fmt_time(c.start),
            yunxin_core::fmt_time(c.end())
        );
        let label = if label.contains(['\n', '\r']) || label.contains(" · {") { json!(label).to_string() } else { label };
        o.push_str(&format!("\n- {label} · {tool}"));
    }
    Ok(o)
}

fn split_refs(content: &str) -> (String, Vec<String>) {
    let Some((said, mut tail)) = content.rsplit_once(REFS_HEAD) else {
        return (content.to_string(), vec![]);
    };
    let mut refs = Vec::new();
    while !tail.is_empty() {
        let Some((label, tool)) = tail.strip_prefix("\n- ").and_then(|s| s.split_once(" · {\"clip\":")) else {
            return (content.to_string(), vec![]);
        };
        refs.push(serde_json::from_str::<String>(label).unwrap_or_else(|_| label.to_string()));
        tail = &tool[tool.find('\n').unwrap_or(tool.len())..];
    }
    (said.to_string(), refs)
}

pub fn provider_of(settings: &SettingsStore) -> Res<Provider> {
    let (s, key) = settings.ai_config();
    let missing = |zh, en| CmdError::new("inactive", crate::lang::tr(zh, en));
    let url = s.base_url.filter(|url| Provider::valid_base_url(url))
        .ok_or_else(|| missing(Provider::INVALID_URL_ZH, Provider::INVALID_URL_EN))?;
    let model = s.model.filter(|m| !m.trim().is_empty())
        .ok_or_else(|| missing("请在设置里填写模型名称", "Enter a model name in Settings"))?;
    let key = key.filter(|key| !key.trim().is_empty())
        .ok_or_else(|| missing("请在设置里填写此接口的 Key", "Enter the key for this endpoint in Settings"))?;
    Ok(Provider::custom(url, key, model))
}

fn preview_allowed(settings: &SettingsStore, provider: &Provider) -> bool {
    let (s, key) = settings.ai_config();
    s.vision && s.base_url.as_deref() == Some(&provider.base_url)
        && s.model.as_deref() == Some(&provider.model)
        && key.as_deref() == Some(&provider.key)
}

struct RunningChat {
    token: yunxin_ai::CancellationToken,
    user: ChatLine,
    events: Vec<AgentEvent>,
    done: bool,
}

struct ChatRunGuard<H> {
    running: Arc<Mutex<ActiveChats>>,
    emit: Emit,
    id: String,
    hold: Option<H>,
    english: bool,
    finished: bool,
}

impl<H> Drop for ChatRunGuard<H> {
    fn drop(&mut self) {
        if !self.finished {
            let seq = {
                let mut r = self.running.lock().unwrap_or_else(|e| e.into_inner());
                let s = r.seq.entry(self.id.clone()).or_insert(0);
                *s += 1;
                let seq = *s;
                r.running.remove(&self.id);
                drop(self.hold.take());
                seq
            };
            let ev = AgentEvent::Error {
                kind: yunxin_ai::ErrorKind::Server,
                message: if self.english {
                    "The AI stopped unexpectedly. Try again".into()
                } else {
                    "AI 意外中断了，请重试".into()
                },
            };
            (self.emit)("ai:event", json!({ "id": self.id, "event": ev, "seq": seq }));
        }
    }
}

#[derive(Default)]
struct ActiveChats {
    running: HashMap<String, RunningChat>,
    seq: HashMap<String, usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatRunning {
    pub running: bool,
    pub seq: usize,
    pub history: Vec<ChatLine>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<ChatLine>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<AgentEvent>,
}

fn english_error(kind: yunxin_ai::ErrorKind) -> &'static str {
    use yunxin_ai::ErrorKind::*;
    match kind {
        Auth => "The model key was rejected. Check it in Settings",
        Balance => "The AI account is out of credit or quota",
        RateLimit => "Too many requests. Wait a moment and try again",
        ContextTooLong => "This conversation is too long. Start a new one",
        ContentBlocked => "The AI service refused this content",
        BadRequest => "The AI service rejected the request. Check the model name",
        Server => "The AI service is busy or failed. Try again later",
        Timeout => "The AI took too long to answer. Try again",
        Network => "Can't reach the AI service. Check the network or the address",
        Cancelled => "Stopped",
        BadResponse => "The AI's answer was cut off or unreadable. Try again",
    }
}

pub struct Chats {
    sessions: Arc<Sessions>,
    settings: Arc<SettingsStore>,
    running: Arc<Mutex<ActiveChats>>,
    persist: Arc<Mutex<()>>,
    emit: Emit,
}

fn chat_file(sessions: &Sessions, id: &str) -> Res<PathBuf> {
    Ok(sessions.store().dir(id)?.join("chat.json"))
}

fn requested_split_second(text: &str) -> Option<i64> {
    static CUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9]+)\s*秒(?:钟)?\s*(处|位置|时)?\s*(?:切开|分割|切一刀|切分|拆分|剪开|切割)").unwrap());
    static OTHER_TIME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)秒|[0-9]\s*(?:帧|分钟|小时|[分时:：]\s*(?:[0-9]|第|$)|[muµμ]?s)").unwrap());
    static TIME_LIST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|[第在于、,，])\s*[0-9]+\s*[、,，~～和与至到-]\s*第?$").unwrap());
    static QUALIFIED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:[不勿禁]|(?:^|[^分])别|倒数|片尾|结尾|末尾)[^，。；！？,;\n]*$").unwrap());
    let cut = CUT.captures(text)?;
    let span = cut.get(0)?;
    let before = text[..span.start()].trim_end();
    if (!before.is_empty() && !before.ends_with(['第', '在', '于']) && cut.get(2).is_none())
        || before.ends_with(['.', '．', '-', '负', '每', '隔'])
        || TIME_LIST.is_match(before)
        || QUALIFIED.is_match(before)
        || OTHER_TIME.is_match(before)
        || OTHER_TIME.is_match(&text[span.end()..])
    {
        return None;
    }
    cut[1].parse::<i64>().ok().filter(|&n| n > 0 && n.checked_mul(yunxin_core::SECOND).is_some())
}

struct ChatHost {
    permit: Option<crate::assistant::Permit>,
    host: Arc<dyn yunxin_mcp::Editor>,
    token: yunxin_ai::CancellationToken,
    split_second: Option<i64>,
}

tokio::task_local! {
    static CHAT_STOP: (yunxin_ai::CancellationToken, yunxin_ai::CancellationToken);
}

pub(crate) fn is_chat_call() -> bool {
    CHAT_STOP.try_with(|_| ()).is_ok()
}

fn on_stop(stop_ours: impl FnOnce() + Send + 'static) -> bool {
    CHAT_STOP.try_with(|(stop, done)| {
        if stop.is_cancelled() {
            return stop_ours();
        }
        let (stop, done) = (stop.clone(), done.clone());
        tauri::async_runtime::spawn(async move {
            tokio::select! {
                _ = done.cancelled() => {}
                _ = stop.cancelled() => stop_ours(),
            }
        });
    }).is_ok()
}

pub(crate) fn track_export(app: &Arc<crate::App>, job: &str) {
    let (app, job) = (app.clone(), job.to_owned());
    on_stop(move || { let _ = app.exports.cancel(&job); });
}

pub(crate) fn track_job(r: &yunxin_core::Reporter) -> Res<()> {
    let stop = r.clone();
    if on_stop(move || stop.cancel()) {
        r.check()?;
    }
    Ok(())
}

impl ChatHost {
    fn stoppable<T>(&self, work: impl FnOnce() -> Result<T, Say>) -> Result<T, Say> {
        if self.token.is_cancelled() {
            return Err(Say(crate::lang::tr("用户按了停止，没做", "The user pressed Stop; not done").into()));
        }
        let done = yunxin_ai::CancellationToken::new();
        let _finished = done.clone().drop_guard();
        CHAT_STOP.sync_scope((self.token.clone(), done), || crate::assistant::scoped(self.permit.as_ref(), work))
    }
}

impl yunxin_mcp::Editor for ChatHost {
    fn projects(&self) -> Result<Vec<yunxin_mcp::Project>, Say> { self.host.projects() }
    fn create(&self, name: &str) -> Result<yunxin_mcp::Project, Say> { self.stoppable(|| self.host.create(name)) }
    fn open(&self, project: &str) -> Result<(), Say> { self.stoppable(|| self.host.open(project)) }
    fn import(&self, project: &str, files: &[String]) -> Result<Vec<String>, Say> { self.stoppable(|| self.host.import(project, files)) }
    fn brief(&self, project: &str) -> Result<Reply, Say> { self.stoppable(|| self.host.brief(project)) }
    fn apply(&self, project: &str, ops: &[yunxin_core::Op], notes: &[String]) -> Result<Reply, Say> {
        self.stoppable(|| {
            if let Some(second) = self.split_second {
                if ops.iter().any(|op| matches!(op, yunxin_core::Op::Split { at, .. } if *at == second)) {
                    let micros = second * yunxin_core::SECOND;
                    return Err(Say(if crate::lang::en() {
                        format!("No edits applied. split.at uses timeline microseconds. {second} seconds equals {micros} microseconds. Recheck the user's request and retry only if the cut is intended. Do not undo.")
                    } else {
                        format!("这批操作未执行。split.at 要填时间线上的整数微秒，{second} 秒对应 {micros} 微秒。请核对用户原话，确认需要在这里切开再重试，不要撤销。")
                    }));
                }
            }
            self.host.apply(project, ops, notes)
        })
    }
    fn undo(&self, project: &str, one_click: bool) -> Result<Reply, Say> { self.stoppable(|| self.host.undo(project, one_click)) }
    fn frames(&self, project: &str, times: &[f64]) -> Result<Vec<Vec<u8>>, Say> { self.stoppable(|| self.host.frames(project, times)) }
    fn actions(&self) -> Result<Vec<yunxin_mcp::Action>, Say> { self.host.actions() }
    fn gate(&self) -> Result<(), Say> { self.host.gate() }
    fn secrets(&self) -> Vec<String> { self.host.secrets() }

    fn export(&self, project: &str, spec: &yunxin_mcp::ExportSpec, note: &Note) -> Result<Reply, Say> {
        self.stoppable(|| self.host.export(project, spec, note))
    }

    fn run(&self, project: &str, name: &str, input: &Value, confirmed: bool, note: &Note) -> Result<Reply, Say> {
        self.stoppable(|| self.host.run(project, name, input, confirmed, note))
    }
}

fn agent_tools(host: Arc<dyn yunxin_mcp::Editor>, sessions: Arc<Sessions>, customer: bool, draft: &str) -> yunxin_mcp::agent::AgentTools {
    let id = draft.to_string();
    yunxin_mcp::agent::AgentTools::bound(host, yunxin_mcp::Edition { customer }, draft, move || crate::bridge::unsaved(&sessions, &id))
}

impl Chats {
    pub fn new(
        sessions: Arc<Sessions>,
        settings: Arc<SettingsStore>,
        emit: Emit,
    ) -> Chats {
        Chats {
            sessions,
            settings,
            running: Arc::default(),
            persist: Arc::default(),
            emit,
        }
    }

    pub fn provider(&self) -> Res<Provider> {
        provider_of(&self.settings)
    }

    pub fn send(&self, app: &Arc<crate::App>, id: &str, text: &str, clips: &[String]) -> Res<()> {
        let text = text.trim();
        if text.is_empty() {
            return Err(CmdError::invalid(crate::lang::tr("说点什么再发", "Say something first")));
        }
        let file = chat_file(&self.sessions, id)?;
        let provider = self.provider()?;
        let token = yunxin_ai::CancellationToken::new();
        {
            let mut r = self.running.lock().unwrap_or_else(|e| e.into_inner());
            if r.running.contains_key(id) {
                return Err(CmdError::busy(crate::lang::tr("上一句还没说完，等它说完或者先停下", "The last message isn't finished yet. Wait for it or stop it first")));
            }
            let user = ChatLine { role: "user", text: text.to_string(), refs: vec![] };
            r.running.insert(id.into(), RunningChat { token: token.clone(), user, events: Vec::new(), done: false });
        }
        struct Unregister<'a>(&'a Chats, &'a str, bool);
        impl Drop for Unregister<'_> {
            fn drop(&mut self) {
                if !self.2 {
                    let seq = {
                        let mut r = self.0.running.lock().unwrap_or_else(|e| e.into_inner());
                        r.running.remove(self.1);
                        let seq = r.seq.entry(self.1.into()).or_default();
                        *seq += 1;
                        *seq
                    };
                    let message = crate::lang::tr("消息没发出去，请检查后重试", "Message not sent. Check it and try again");
                    (self.0.emit)("ai:event", json!({
                        "id": self.1, "seq": seq, "event": { "type": "error", "kind": "send_rejected", "message": message }
                    }));
                }
            }
        }
        let mut registered = Unregister(self, id, false);
        crate::history::keep(app, id, "AI 对话之前");
        let hold = self.sessions.hold_start(id)?;
        let initial = self.sessions.open(id)?;
        let split_second = requested_split_second(text);
        let text = if clips.is_empty() {
            text.to_string()
        } else {
            format!("{text}{}", refs_text(&self.sessions.project(id)?, clips)?)
        };
        let (said, refs) = split_refs(&text);
        if let Some(c) = self.running.lock().unwrap_or_else(|e| e.into_inner()).running.get_mut(id) {
            c.user = ChatLine { role: "user", text: said, refs };
        }
        let task_app = app.clone();
        let permit = crate::assistant::Permit::new(app.assistant.clone(), id);
        let settings = self.settings.clone();
        let host: Arc<dyn yunxin_mcp::Editor> = Arc::new(ChatHost { permit: Some(permit.clone()), host: Arc::new(crate::bridge::Host(app.clone())), token: token.clone(), split_second });
        let thinking = self.settings.load().ai.thinking;
        let brand_note = crate::brand::prompt(&self.settings);
        let english = crate::lang::en();
        let say = move |zh: &str, en: &str| if english { en.to_string() } else { zh.to_string() };
        let (running, persist, emit, sessions, id, text) = (
            self.running.clone(),
            self.persist.clone(),
            self.emit.clone(),
            self.sessions.clone(),
            id.to_string(),
            text.to_string(),
        );
        std::thread::Builder::new().spawn(move || {
            let mut run_guard = ChatRunGuard {
                running: running.clone(),
                emit: emit.clone(),
                id: id.clone(),
                hold: Some(hold),
                english,
                finished: false,
            };
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                let ev = AgentEvent::Error {
                    kind: yunxin_ai::ErrorKind::Server,
                    message: say("AI 没起来，重开软件试试", "The AI couldn't start. Restart the app and try again"),
                };
                let seq = {
                    let mut r = running.lock().unwrap_or_else(|e| e.into_inner());
                    let s = r.seq.entry(id.clone()).or_insert(0);
                    *s += 1;
                    let seq = *s;
                    r.running.remove(&id);
                    run_guard.finished = true;
                    drop(run_guard.hold.take());
                    seq
                };
                emit("ai:event", json!({ "id": id, "event": ev, "seq": seq }));
                return;
            };
            rt.block_on(async {
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<AgentEvent>();
                let (emit2, id2, running2) = (emit.clone(), id.clone(), running.clone());
                let forward = tokio::spawn(async move {
                    while let Some(mut ev) = rx.recv().await {
                        if let AgentEvent::Error { kind, message } = &mut ev {
                            if english && !message.is_ascii() {
                                *message = english_error(*kind).into();
                            }
                        }
                        if let AgentEvent::Error { kind: yunxin_ai::ErrorKind::Auth | yunxin_ai::ErrorKind::Balance, message } = &ev {
                            emit2("settings:open", json!({ "page": "ai", "reason": message }));
                        }
                        let seq = {
                            let mut r = running2.lock().unwrap_or_else(|e| e.into_inner());
                            let s = r.seq.entry(id2.clone()).or_insert(0);
                            *s += 1;
                            let seq = *s;
                            if let Some(c) = r.running.get_mut(&id2) {
                                if matches!(ev, AgentEvent::Done { .. } | AgentEvent::Error { .. }) {
                                    c.done = true;
                                }
                                c.events.push(ev.clone());
                            }
                            seq
                        };
                        emit2("ai:event", json!({ "id": id2, "event": ev, "seq": seq }));
                    }
                });
                let mut agent = Agent::new(
                    ChatClient::new(provider, ClientOptions::default()),
                    AgentSettings {
                        thinking,
                        english,
                        extra_prompt: brand_note,
                        ..Default::default()
                    },
                );
                agent.history = History::load(&file).unwrap_or_default();
                agent.set_preview_permission(move |provider| preview_allowed(&settings, provider));
                let tools = agent_tools(host, sessions, false, &id);
                let mut ed = crate::assistant::Steps::begin(task_app, initial, token.clone(), tools, permit);
                let result = agent.run(&mut ed, &text, &tx, &token).await;
                ed.finish(result.is_ok());
                drop(tx);
                let _ = forward.await;
                let save_err = {
                    let _guard = persist.lock().unwrap_or_else(|e| e.into_inner());
                    let err = agent.history.save(&file).err();
                    let mut r = running.lock().unwrap_or_else(|e| e.into_inner());
                    let failed = err.map(|e| {
                        let s = r.seq.entry(id.clone()).or_insert(0);
                        *s += 1;
                        (
                            *s,
                            AgentEvent::Error {
                                kind: yunxin_ai::ErrorKind::BadResponse,
                                message: format!("{}{e}", say("对话没存上：", "The conversation wasn't saved: ")),
                            },
                        )
                    });
                    r.running.remove(&id);
                    run_guard.finished = true;
                    drop(run_guard.hold.take());
                    failed
                };
                if let Some((seq, ev)) = save_err {
                    emit("ai:event", json!({ "id": id, "event": ev, "seq": seq }));
                }
            });
        })?;
        registered.2 = true;
        Ok(())
    }

    pub fn test(&self) -> Value {
        let p = match self.provider() {
            Ok(p) => p,
            Err(e) => return json!({ "ok": false, "message": e.message }),
        };
        let model = p.model.clone();
        let client = ChatClient::new(
            p,
            ClientOptions {
                max_retries: 0,
                ..Default::default()
            },
        );
        let req = yunxin_ai::ChatRequest {
            messages: vec![yunxin_ai::Message::user("回一个字：好")],
            max_tokens: Some(1),
            no_tools: true,
            ..Default::default()
        };
        let en = crate::lang::en();
        let (slow, broke) = if en {
            ("No answer in 20 seconds. Check the network or try another model", "Something went wrong while testing. Try again")
        } else {
            ("等了 20 秒没回话，看看网络或者换个型号", "试的时候出错了，再点一次")
        };
        let res = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            let cancel = yunxin_ai::CancellationToken::new();
            let limit = std::time::Duration::from_secs(20);
            rt.block_on(async {
                tokio::time::timeout(limit, client.chat(&req, &cancel, |_| {})).await
            })
            .map_err(|_| slow.to_string())?
            .map_err(|e| e.message)
        })
        .join()
        .unwrap_or_else(|_| Err(broke.into()));
        match res {
            Ok(_) => json!({ "ok": true, "message": if en { format!("Connected. {model} works") } else { format!("连上了，{model} 能用") } }),
            Err(m) => json!({ "ok": false, "message": m }),
        }
    }

    pub fn stop(&self, id: &str) {
        if let Some(c) = self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running
            .get(id)
        {
            c.token.cancel();
        }
    }

    pub async fn stop_and_wait(&self, id: &str, wait: Duration) -> bool {
        self.stop(id);
        let until = Instant::now() + wait;
        while self.running.lock().unwrap_or_else(|e| e.into_inner()).running.contains_key(id) {
            if Instant::now() >= until {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        true
    }

    pub fn state(&self, id: &str) -> Res<ChatRunning> {
        let _guard = self.persist.lock().unwrap_or_else(|e| e.into_inner());
        let history = self.history(id)?;
        let r = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let seq = r.seq.get(id).copied().unwrap_or(0);
        Ok(match r.running.get(id) {
            Some(c) => ChatRunning {
                running: !c.done,
                seq,
                history,
                user: Some(c.user.clone()),
                events: c.events.clone(),
            },
            None => ChatRunning {
                running: false,
                seq,
                history,
                user: None,
                events: Vec::new(),
            },
        })
    }

    pub fn history(&self, id: &str) -> Res<Vec<ChatLine>> {
        let h = History::load(&chat_file(&self.sessions, id)?)?;
        Ok(h.messages
            .into_iter()
            .filter(|m| !m.content.trim().is_empty())
            .filter_map(|m| match m.role {
                Role::User => {
                    let (text, refs) = split_refs(&m.content);
                    Some(ChatLine { role: "user", text, refs })
                }
                Role::Assistant => Some(ChatLine {
                    role: "assistant",
                    text: m.content,
                    refs: vec![],
                }),
                _ => None,
            })
            .collect())
    }

    pub fn clear(&self, id: &str) -> Res<()> {
        let _guard = self.persist.lock().unwrap_or_else(|e| e.into_inner());
        if self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running
            .contains_key(id)
        {
            return Err(CmdError::busy(crate::lang::tr("正在说话，先停下再清空", "The AI is still answering. Stop it before clearing")));
        }
        match std::fs::remove_file(chat_file(&self.sessions, id)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}
