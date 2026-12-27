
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use crate::bridge::Host;
    use crate::App;
    use yunxin_ai::Editor as _;

    #[test]
    fn split_seconds_require_one_explicit_cut() {
        for (text, second) in [
            ("把主轨这段视频在第 10 秒切开，保留前后两段，不要删画面，不做其他修改，不要导出。", 10),
            ("在7秒处分割", 7),
            ("23 秒处切一刀，保留2段", 23),
            ("片段3在第 125 秒位置拆分", 125),
            ("把片段3，在第10秒切开", 10),
            ("片段1和片段2在第10秒切开", 10),
            ("片段1和片段2分别在第10秒切开", 10),
            ("片段3，第10秒切开", 10),
        ] {
            assert_eq!(requested_split_second(text), Some(second), "{text}");
        }
        for text in [
            "第 10 微秒切开", "在10毫秒处分割", "10秒处加标记", "第0秒切开", "在-10秒切开",
            "在 1.25 秒处切一刀", "第1分10秒切开", "01:10秒切开", "第5、10秒切开", "第5秒和第10秒切开",
            "在10秒处分割，另一处在20微秒", "在第10秒切开，再在第5帧切开", "10000000000000秒处分割",
            "在第5, 10秒处分割", "在10秒处分割，再在15ms处切开", "每隔10秒切一刀", "前10秒切开",
            "第5, 10秒切开", "第5和第10秒处分割", "在5至10秒处切一刀",
            "倒数10秒处切开", "从片尾往前10秒处切开", "不要在第10秒切开", "请别在第10秒处分割",
        ] {
            assert_eq!(requested_split_second(text), None, "{text}");
        }
    }

    #[test]
    fn split_seconds_block_the_whole_chat_batch_before_saving() {
        let _zh = crate::lang::force(false);
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let (tx, changes) = std::sync::mpsc::channel();
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(move |name: &str, payload| {
            if name == "project:changed" { tx.send(payload).unwrap(); }
        })).unwrap());
        let id = app.store.create(Some("甲"), crate::new_project).unwrap().id;
        let other = app.store.create(Some("乙"), crate::new_project).unwrap().id;
        let add = serde_json::from_value(json!({"op": "add_clip", "track": "t1", "clip": {
            "id": "c1", "start": 0, "src_in": 0, "src_out": 41_275_792,
            "source": {"type": "video", "path": "a.mp4", "duration": 41_275_792}
        }})).unwrap();
        let before = app.sessions.apply(&id, &[add], crate::editor::By::Ui).unwrap();
        assert_eq!(changes.try_recv().unwrap()["by"], "ui");
        let saved = app.store.read(&id).unwrap();
        let token = yunxin_ai::CancellationToken::new();
        let chat = |text| Arc::new(ChatHost { permit: None, host: Arc::new(Host(app.clone())), token: token.clone(), split_second: requested_split_second(text) });
        let host = chat("在第 10 秒切开");
        let mut ed = agent_tools(host.clone(), app.sessions.clone(), false, &id);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mut edit = |ops| rt.block_on(ed.call("jianji_timeline", json!({ "ops": ops })));
        let split = |at| json!({"op": "split", "clip": "c1", "at": at});
        let other_before = app.sessions.open(&other).unwrap();
        let rejected = edit(json!([{"op":"set_project","path":"/name","value":"误改"}, split(10)]));
        assert!(!rejected.ok && rejected.text.contains("10000000"), "{}", rejected.text);
        assert!(changes.try_recv().is_err());
        assert_eq!(app.store.read(&id).unwrap(), saved);
        assert_eq!(app.sessions.snapshot(&id).unwrap().revision, before.revision);
        let corrected = edit(json!([split(10_000_000)]));
        assert!(corrected.ok, "{}", corrected.text);
        let event = changes.try_recv().unwrap();
        assert_eq!(event["by"], "ai");
        assert_eq!(event["revision"], before.revision + 1);
        assert!(changes.try_recv().is_err());
        let project = app.sessions.project(&id).unwrap();
        let ranges: Vec<_> = project.tracks[0].clips.iter().map(|c| (c.start, c.src_in, c.src_out)).collect();
        assert_eq!(ranges, [(0, 0, 10_000_000), (10_000_000, 10_000_000, 41_275_792)]);
        assert_eq!(app.sessions.snapshot(&other).unwrap().revision, other_before.revision);
        let undone = app.sessions.undo(&id, crate::editor::By::Undo).unwrap();
        assert_eq!(undone.project.tracks, before.project.tracks);
        assert!(edit(json!([{"op":"add_marker","at":10}])).ok);
        assert_eq!(app.sessions.project(&id).unwrap().markers[0].at, 10);
        app.sessions.undo(&id, crate::editor::By::Undo).unwrap();
        let fine = serde_json::from_value(split(10)).unwrap();
        let manual = app.sessions.apply(&id, std::slice::from_ref(&fine), crate::editor::By::Ui).unwrap();
        assert_eq!(manual.project.tracks[0].clips[0].src_out, 10);
        app.sessions.undo(&id, crate::editor::By::Undo).unwrap();
        let ops = [fine];
        yunxin_mcp::Editor::apply(&Host(app.clone()), &id, &ops, &[]).unwrap();
        assert_eq!(app.sessions.project(&id).unwrap().tracks[0].clips[0].src_out, 10);
        app.sessions.undo(&id, crate::editor::By::Undo).unwrap();
        yunxin_mcp::Editor::apply(&*chat("第10微秒切开"), &id, &ops, &[]).unwrap();
        assert_eq!(app.sessions.project(&id).unwrap().tracks[0].clips[0].src_out, 10);
        token.cancel();
        let stopped = yunxin_mcp::Editor::apply(&*host, &id, &ops, &[]).unwrap_err();
        assert!(stopped.0.contains("停止"), "{}", stopped.0);
    }

    #[test]
    fn same_value_in_chat_cannot_claim_a_manual_undo_step() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let (tx, changes) = std::sync::mpsc::channel();
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(move |name: &str, payload| {
            if name == "project:changed" { tx.send(payload).unwrap(); }
        })).unwrap());
        let id = app.store.create(Some("原草稿"), crate::new_project).unwrap().id;
        let set = |name: &str| json!([{"op":"set_project","path":"/name","value":name}]);
        let manual = app.sessions.apply(&id, &serde_json::from_value::<Vec<yunxin_core::Op>>(set("手动")).unwrap(), crate::editor::By::Ui).unwrap();
        assert_eq!(changes.try_recv().unwrap()["by"], "ui");
        let host = ChatHost { permit: None, host: Arc::new(Host(app.clone())), token: yunxin_ai::CancellationToken::new(), split_second: None };
        let mut ed = agent_tools(Arc::new(host), app.sessions.clone(), false, &id);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mut edit = |name: &str| rt.block_on(ed.call("jianji_timeline", json!({ "ops": set(name) })));
        let same = edit("手动");
        assert!(same.ok, "{}", same.text);
        assert!(changes.try_recv().is_err());
        assert_eq!(app.sessions.snapshot(&id).unwrap().revision, manual.revision);
        let real = edit("助手");
        assert!(real.ok, "{}", real.text);
        let event = changes.try_recv().unwrap();
        assert_eq!(event["by"], "ai");
        assert_eq!(event["undoStep"], true);
        assert_eq!(event["revision"], manual.revision + 1);
        let undo = app.sessions.undo_checked(&id, crate::editor::By::Undo, event["revision"].as_u64()).unwrap();
        assert_eq!(undo.project.name, "手动");
        assert_eq!(app.sessions.undo(&id, crate::editor::By::Undo).unwrap().project.name, "原草稿");
    }

    #[test]
    fn agent_stays_on_the_draft_it_was_asked_in() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let (tx, changes) = std::sync::mpsc::channel();
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(move |name: &str, payload| {
            if name == "project:changed" { tx.send(payload["by"].clone()).unwrap(); }
        })).unwrap());
        let a = app.store.create(Some("草稿甲"), crate::new_project).unwrap().id;
        let b = app.store.create(Some("草稿乙"), crate::new_project).unwrap().id;
        let bound = |id: &str| {
            let chat = ChatHost { permit: None, host: Arc::new(Host(app.clone())), token: yunxin_ai::CancellationToken::new(), split_second: None };
            agent_tools(Arc::new(chat), app.sessions.clone(), false, id)
        };
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let call = |ed: &mut yunxin_mcp::agent::AgentTools, tool: &str, args: Value| rt.block_on(ed.call(tool, args));
        let add = |track: &str| json!({ "ops": [{ "op": "add_track", "kind": "text", "id": track }] });
        let has = |id: &str, track: &str| app.sessions.project(id).is_ok_and(|p| p.tracks.iter().any(|t| t.id.as_str() == track));
        let owners = |track: &str| app.store.list().into_iter().filter(|p| has(&p.id, track)).map(|p| p.name).collect::<Vec<_>>();

        app.sessions.open(&a).unwrap();
        let mut in_a = bound(&a);
        app.sessions.open(&b).unwrap();
        let out = call(&mut in_a, "jianji_timeline", add("tAI"));
        assert!(out.ok, "{}", out.text);
        assert_eq!(changes.try_recv().unwrap(), "ai");
        assert_eq!(owners("tAI"), ["草稿甲"], "AI 的改动落到了用户后来切过去的草稿上");
        let about = |ed: &yunxin_mcp::agent::AgentTools| ed.tools().into_iter().map(|t| t.parameters.to_string()).collect::<String>();
        assert!(!about(&in_a).contains("上次用的") && about(&in_a).contains("发话的这个草稿"));
        assert!(!about(&in_a).contains("new_name"));
        let listed = call(&mut in_a, "jianji_projects", json!({}));
        assert!(listed.ok && listed.text.contains(&a) && !listed.text.contains(&b) && !listed.text.contains("草稿乙"));
        for tool in ["jianji_brief", "jianji_open", "jianji_look", "jianji_undo", "jianji_run", "jianji_export"] {
            for target in [json!(b), json!("草稿乙"), json!("乙"), Value::Null, json!(false)] {
                let out = call(&mut in_a, tool, json!({ "project": target }));
                assert!(!out.ok && out.text.contains("本次对话只可操作"), "{tool}: {}", out.text);
            }
        }
        assert!(call(&mut in_a, "jianji_open", json!({ "project": a })).ok);
        assert_eq!(app.sessions.current().as_deref(), Some(b.as_str()));
        let src = tempfile::Builder::new().prefix("yx").tempdir().unwrap();
        std::fs::write(src.path().join("坏.mp4"), b"not a video").unwrap();
        for args in [json!({"new_name":"草稿丙"}), json!({"new_name":"草稿丁","files":[src.path().join("坏.mp4")]})] {
            let out = call(&mut in_a, "jianji_open", args);
            assert!(!out.ok && out.text.contains("本次对话只可操作"), "{}", out.text);
        }
        assert_eq!(app.store.list().len(), 2);
        assert!(call(&mut in_a, "jianji_timeline", add("t2")).ok);
        assert_eq!(owners("t2"), ["草稿甲"]);

        let mut in_b = bound(&b);
        let mut named = add("t3");
        named["project"] = json!(b);
        let before = app.sessions.snapshot(&b).unwrap();
        let (blocked, allowed) = rt.block_on(async {
            tokio::join!(in_a.call("jianji_timeline", named), in_b.call("jianji_timeline", add("t4")))
        });
        assert!(!blocked.ok && allowed.ok);
        assert!(owners("t3").is_empty());
        assert_eq!(owners("t4"), ["草稿乙"]);
        assert_eq!(app.sessions.snapshot(&b).unwrap().revision, before.revision + 1);

        let same = app.store.create(Some("草稿甲"), crate::new_project).unwrap().id;
        app.sessions.open(&same).unwrap();
        for target in [json!("草稿甲"), json!(same)] {
            let mut op = add("t9");
            op["project"] = target;
            assert!(!call(&mut in_a, "jianji_timeline", op).ok);
        }
        assert!(owners("t9").is_empty());
        let mut named = add("t10");
        named["project"] = json!(a);
        assert!(call(&mut in_a, "jianji_timeline", named).ok);
        assert!(has(&a, "t10") && !has(&same, "t10"));
        assert_eq!(app.sessions.current().as_deref(), Some(same.as_str()));

        let fresh = app.store.begin().unwrap();
        app.sessions.open(&fresh.id).unwrap();
        let mut ed = bound(&fresh.id);
        app.sessions.open(&b).unwrap();
        assert!(app.store.list().iter().all(|p| p.id != fresh.id), "空白草稿不该提前出现在列表里");
        let external = yunxin_mcp::Editor::projects(&Host(app.clone())).unwrap();
        assert!(external.iter().all(|p| p.id != fresh.id), "外部 AI 不该看到空白草稿");
        let out = call(&mut ed, "jianji_timeline", add("t5"));
        assert!(out.ok, "{}", out.text);
        assert!(app.store.info(&fresh.id).is_ok(), "第一条改动要存盘");
        assert_eq!(owners("t5"), [fresh.name.clone()]);
        assert!(!app.sessions.finish_start(&fresh.id).unwrap());
        assert!(call(&mut ed, "jianji_timeline", add("t6")).ok);
        assert_eq!(owners("t6"), [fresh.name.clone()]);

        let gone = app.store.begin().unwrap().id;
        app.sessions.open(&gone).unwrap();
        let mut deleted = bound(&gone);
        assert!(call(&mut deleted, "jianji_timeline", add("t0")).ok);
        app.sessions.close_checked(&gone).unwrap();
        app.store.delete(&gone).unwrap();
        let dropped = app.store.begin().unwrap().id;
        app.sessions.open(&dropped).unwrap();
        let mut left = bound(&dropped);
        assert!(app.sessions.finish_start(&dropped).unwrap());
        for ed in [&mut deleted, &mut left, &mut bound("不在了的草稿")] {
            let out = call(ed, "jianji_timeline", add("t7"));
            assert!(!out.ok && out.text.contains("不在了"), "发话的草稿不在了，不能改别的：{}", out.text);
        }
        assert!(owners("t7").is_empty());

        let mut ext = yunxin_mcp::agent::AgentTools::new(Arc::new(Host(app.clone())), yunxin_mcp::Edition { customer: false });
        assert!(changes.try_iter().all(|by| by == "ai"));
        assert!(about(&ext).contains("上次用的"));
        app.sessions.open(&a).unwrap();
        assert!(call(&mut ext, "jianji_brief", json!({ "project": "草稿乙" })).ok);
        assert!(call(&mut ext, "jianji_timeline", add("t8")).ok);
        assert_eq!(changes.try_recv().unwrap(), "mcp");
        assert_eq!(owners("t8"), ["草稿乙"]);
        assert!(call(&mut ext, "jianji_open", json!({ "new_name": "草稿丙" })).ok);
        assert!(call(&mut ext, "jianji_timeline", add("t11")).ok);
        assert_eq!(owners("t11"), ["草稿丙"]);

        app.sessions.close_checked(&a).unwrap();
        app.store.delete(&a).unwrap();
        let out = call(&mut in_a, "jianji_timeline", add("t12"));
        assert!(!out.ok && out.text.contains("不在了"), "{}", out.text);
        assert!(owners("t12").is_empty());
    }

    #[test]
    fn agent_uses_mcp_tools_on_same_sessions() {
        let t = tempfile::tempdir().unwrap();
        let dirs =
            crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = Arc::new(
            App::new(
                dirs,
                t.path().join("exe"),
                false,
                None,
                Arc::new(|_: &str, _| {}),
            )
            .unwrap(),
        );
        let id = app
            .store
            .create(Some("对话"), crate::new_project)
            .unwrap()
            .id;
        app.sessions.open(&id).unwrap();
        let mut ed = yunxin_mcp::agent::AgentTools::new(
            Arc::new(Host(app.clone())),
            yunxin_mcp::Edition { customer: false },
        );
        let names: Vec<String> = ed.tools().into_iter().map(|t| t.name).collect();
        assert!(names.contains(&"jianji_brief".to_string()), "{names:?}");
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let out = rt.block_on(ed.call("jianji_brief", json!({})));
        assert!(out.ok, "{}", out.text);
        assert!(out.text.contains("对话"), "{}", out.text);

        assert_eq!(
            app.chats
                .send(&app, &id, "剪一下", &[])
                .unwrap_err()
                .code,
            "inactive"
        );
        let url = "https://example.invalid/v1";
        app.settings.set(&json!({ "ai": { "provider": "custom", "baseUrl": url, "model": "m", "keys": { "custom": "test-only" } } })).unwrap();
        let provider = app.chats.provider().unwrap();
        assert_eq!(provider.model, "m");
        assert!(!preview_allowed(&app.settings, &provider));
        app.settings.set(&json!({ "ai": { "vision": true, "baseUrl": url, "model": "m" } })).unwrap();
        assert!(preview_allowed(&app.settings, &provider));
        for other in [
            Provider::custom("https://other.invalid/v1", &provider.key, &provider.model),
            Provider::custom(url, &provider.key, "other"),
            Provider::custom(url, "changed", &provider.model),
        ] {
            assert!(!preview_allowed(&app.settings, &other));
        }
        app.settings.set(&json!({ "ai": { "vision": false } })).unwrap();
        assert!(!preview_allowed(&app.settings, &provider));
        assert!(app.chats.history(&id).unwrap().is_empty());
    }

    #[test]
    fn clip_refs_go_to_the_model_and_split_back() {
        let t = tempfile::tempdir().unwrap();
        let dirs =
            crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        let id = app.store.create(Some("带片段"), crate::new_project).unwrap().id;
        app.sessions.open(&id).unwrap();
        let ops: Vec<yunxin_core::Op> = serde_json::from_value(json!([
            { "op": "add_track", "kind": "text", "id": "tT" },
            { "op": "add_clip", "track": "tT", "clip": { "id": "x1", "name": "", "start": 500000, "src_in": 0, "src_out": 2500000, "source": { "type": "text", "text": "租车先看这里" } } },
        ]))
        .unwrap();
        app.sessions.apply(&id, &ops, crate::editor::By::Ui).unwrap();
        let said = format!("把它调大{}", refs_text(&app.sessions.project(&id).unwrap(), &["x1".into()]).unwrap());
        assert!(said.contains(r#"{"clip":"x1","track":"tT","start":500000,"end":3000000}"#), "{said}");
        assert_eq!(split_refs(&said), ("把它调大".into(), vec!["文字「租车先看这里」0.50s–3.00s".into()]));
        assert_eq!(split_refs("只说话"), ("只说话".into(), vec![]));
        let e = refs_text(&app.sessions.project(&id).unwrap(), &["没有".into()]).unwrap_err();
        assert!(e.message.contains("不在时间线上"), "{e:?}");
    }

    fn fake_ai() -> String {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut buf = vec![0u8; 16384];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                let reply = if req.contains("bearer sk-good") {
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"好\"},\"finish_reason\":\"length\"}]}\n\ndata: [DONE]\n\n".to_string()
                } else {
                    let b = r#"{"error":{"message":"bad key","type":"auth"}}"#;
                    format!("HTTP/1.1 401 Unauthorized\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{b}", b.len())
                };
                let _ = s.write_all(reply.as_bytes());
            }
        });
        format!("http://{addr}/v1")
    }

    #[test]
    fn key_test_says_plain_chinese() {
        let t = tempfile::tempdir().unwrap();
        let dirs =
            crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = App::new(
            dirs,
            t.path().join("exe"),
            false,
            None,
            Arc::new(|_: &str, _| {}),
        )
        .unwrap();
        assert_eq!(app.chats.test()["ok"], false);
        let url = fake_ai();
        app.settings.set(&json!({ "ai": { "provider": "custom", "baseUrl": url, "model": "m1", "keys": { "custom": "sk-good-123456" } } })).unwrap();
        let ok = app.chats.test();
        assert_eq!(ok["ok"], true, "{ok}");
        assert!(ok["message"].as_str().unwrap().contains("m1"));
        app.settings
            .set(&json!({ "ai": { "keys": { "custom": "sk-bad-1234567" } } }))
            .unwrap();
        let bad = app.chats.test();
        assert_eq!(bad["ok"], false);
        assert!(bad["message"].as_str().unwrap().contains("Key"), "{bad}");
    }

    #[test]
    fn voices_fall_back_to_computer() {
        let t = tempfile::tempdir().unwrap();
        let dirs =
            crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = App::new(
            dirs,
            t.path().join("exe"),
            false,
            None,
            Arc::new(|_: &str, _| {}),
        )
        .unwrap();
        let voices = app.sessions.speaker_now().unwrap().voices().unwrap();
        assert!(
            voices
                .iter()
                .any(|v| v["id"].as_str().is_some_and(|i| i.starts_with("say:"))),
            "{voices:?}"
        );
    }

    #[test]
    fn running_state_tracks_streaming_events_and_clears_after_done() {
        use std::io::{Read, Write};
        let (tx_seen, rx_seen) = std::sync::mpsc::channel();
        let (tx_go, rx_go) = std::sync::mpsc::channel();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Some(Ok(mut s)) = l.incoming().next() {
                let mut buf = vec![0u8; 16384];
                let _ = s.read(&mut buf);
                let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"前半\"}}]}\n\n";
                let _ = s.write_all(head.as_bytes());
                let _ = s.flush();
                let _ = tx_seen.send(());
                let _ = rx_go.recv();
                let tail = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"后半\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
                let _ = s.write_all(tail.as_bytes());
            }
        });

        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
        let id = app.store.create(Some("流式状态"), crate::new_project).unwrap().id;
        app.settings
            .set(&json!({
                "ai": {
                    "provider": "custom",
                    "baseUrl": format!("http://{addr}/v1"),
                    "model": "m1",
                    "keys": { "custom": "sk-good-123456" }
                }
            }))
            .unwrap();
        assert!(!app.chats.state(&id).unwrap().running);

        app.chats.send(&app, &id, "测试切草稿恢复", &[]).unwrap();
        rx_seen.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        let mut mid = app.chats.state(&id).unwrap();
        for _ in 0..50 {
            if !mid.events.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            mid = app.chats.state(&id).unwrap();
        }
        assert!(mid.running);
        assert_eq!(mid.user.as_ref().map(|u| u.text.as_str()), Some("测试切草稿恢复"));
        assert!(mid.events.iter().any(|e| matches!(e, AgentEvent::Text { text } if text.contains("前半"))));
        assert_eq!(app.chats.clear(&id).unwrap_err().code, "busy");

        tx_go.send(()).unwrap();
        let mut end = app.chats.state(&id).unwrap();
        for _ in 0..100 {
            if !end.running && end.user.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            end = app.chats.state(&id).unwrap();
        }
        assert!(!end.running && end.user.is_none() && end.events.is_empty());
        assert_eq!(end.history.len(), 2);
        assert_eq!(end.history[1].text, "前半后半");
    }

    fn read_request(s: &mut std::net::TcpStream) {
        use std::io::Read;
        let (mut req, mut buf) = (Vec::new(), [0u8; 8192]);
        while let Ok(n @ 1..) = s.read(&mut buf) {
            req.extend_from_slice(&buf[..n]);
            if let Some(end) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&req[..end]).to_lowercase();
                let len = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                if req.len() >= end + 4 + len {
                    return;
                }
            }
        }
    }

    #[test]
    fn new_draft_chat_holds_the_draft_until_done() {
        use std::io::Write;
        let (seen_tx, seen) = std::sync::mpsc::channel();
        let (reply, replies) = std::sync::mpsc::channel::<Value>();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                read_request(&mut s);
                let _ = seen_tx.send(());
                let Ok(r) = replies.recv() else { break };
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {r}\n\ndata: [DONE]\n\n").as_bytes());
            }
        });
        let said = |t: &str| json!({ "choices": [{ "index": 0, "delta": { "content": t }, "finish_reason": "stop" }] });
        let wait = std::time::Duration::from_secs(10);

        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
        app.settings
            .set(&json!({ "ai": { "provider": "custom", "baseUrl": format!("http://{addr}/v1"), "model": "m1", "keys": { "custom": "sk-good-123456" } } }))
            .unwrap();
        let b = app.store.create(Some("草稿乙"), crate::new_project).unwrap().id;
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let has = |id: &str, track: &str| app.sessions.project(id).is_ok_and(|p| p.tracks.iter().any(|t| t.id.as_str() == track));
        let send = |id: &str, text: &str| app.chats.send(&app, id, text, &[]).unwrap();

        let fresh = app.store.begin().unwrap().id;
        app.sessions.open(&fresh).unwrap();
        send(&fresh, "加一条文字轨");
        seen.recv_timeout(wait).unwrap();
        app.sessions.open(&b).unwrap();
        let (a2, id2) = (app.clone(), fresh.clone());
        let leave = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(a2.sessions.finish_when_idle(&id2))
        });
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(!leave.is_finished(), "AI 还没说完，新草稿不能先被收走");
        let args = json!({ "ops": [{ "op": "add_track", "kind": "text", "id": "tChat" }] }).to_string();
        reply.send(json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [{ "index": 0, "id": "c1", "type": "function", "function": { "name": "jianji_timeline", "arguments": args } }] }, "finish_reason": "tool_calls" }] })).unwrap();
        seen.recv_timeout(wait).unwrap();
        reply.send(said("加好了")).unwrap();
        assert!(!leave.join().unwrap().unwrap(), "说过、改过的新草稿要留下");
        assert!(has(&fresh, "tChat") && !has(&b, "tChat"), "第一条改动要落在发话的新草稿上");
        assert!(app.store.info(&fresh).is_ok());
        assert_eq!(app.chats.history(&fresh).unwrap().last().map(|l| l.text.as_str()), Some("加好了"));

        send(&b, "看看");
        seen.recv_timeout(wait).unwrap();
        app.sessions.close_checked(&b).unwrap();
        reply.send(said("好")).unwrap();

        let quit = app.store.begin().unwrap().id;
        app.sessions.open(&quit).unwrap();
        send(&quit, "算了");
        seen.recv_timeout(wait).unwrap();
        assert_eq!(app.sessions.finish_start(&quit).unwrap_err().code, "busy");
        let other = app.store.begin().unwrap().id;
        app.sessions.open(&other).unwrap();
        assert!(app.sessions.finish_start(&other).unwrap(), "别的空白草稿不受影响");
        app.chats.stop(&quit);
        let removed = rt.block_on(async { tokio::time::timeout(wait, app.sessions.finish_when_idle(&quit)).await }).expect("停下后要放开").unwrap();
        assert!(!removed && app.store.info(&quit).is_ok(), "说过话的新草稿留下");
        assert!(app.store.dir(&quit).unwrap().join("chat.json").is_file(), "对话存在它自己的草稿里");
        drop(reply);
    }

    fn counting_ai() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::Write;
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let h = hits.clone();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                read_request(&mut s);
                let n = h.fetch_add(1, Ordering::SeqCst);
                let args = json!({ "ops": [{ "op": "add_track", "kind": "text", "id": "tAI" }] }).to_string();
                let r = if n % 2 == 0 {
                    json!({ "choices": [{ "index": 0, "delta": { "tool_calls": [{ "index": 0, "id": "c1", "type": "function", "function": { "name": "jianji_timeline", "arguments": args } }] }, "finish_reason": "tool_calls" }] })
                } else {
                    json!({ "choices": [{ "index": 0, "delta": { "content": "好了" }, "finish_reason": "stop" }] })
                };
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {r}\n\ndata: [DONE]\n\n").as_bytes());
            }
        });
        (format!("http://{addr}/v1"), hits)
    }

    use crate::busy_tests::{until as wait_for, WATCHDOG};

    #[test]
    fn validation_failure_finishes_the_registered_turn_after_a_snapshot() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let (tx, events) = std::sync::mpsc::channel();
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(move |name: &str, payload| {
            if name == "ai:event" { tx.send(payload).unwrap(); }
        })).unwrap());
        app.settings.set(&json!({ "ai": { "provider": "custom", "baseUrl": "http://127.0.0.1:9/v1", "model": "m", "keys": { "custom": "test-only" } } })).unwrap();
        let id = app.store.create(Some("校验失败"), crate::new_project).unwrap().id;
        app.sessions.open(&id).unwrap();
        let (held_tx, held) = std::sync::mpsc::channel();
        let (go, go_rx) = std::sync::mpsc::channel::<()>();
        let (a, i) = (app.clone(), id.clone());
        let job = std::thread::spawn(move || a.sessions.with(&i, crate::editor::By::Ui, |_| {
            held_tx.send(()).unwrap();
            go_rx.recv().unwrap();
            Ok(())
        }).map(|_| ()));
        held.recv_timeout(WATCHDOG).unwrap();
        let (a, i) = (app.clone(), id.clone());
        let send = std::thread::spawn(move || a.chats.send(&a, &i, "看看", &["missing".into()]));
        wait_for("发话已登记", || app.chats.state(&id).unwrap().running);
        let snap = app.chats.state(&id).unwrap();
        assert_eq!(snap.user.unwrap().text, "看看");
        assert_eq!(app.chats.send(&app, &id, "重复", &[]).unwrap_err().code, "busy");
        assert!(events.try_recv().is_err());
        go.send(()).unwrap();
        job.join().unwrap().unwrap();
        assert_eq!(send.join().unwrap().unwrap_err().code, "invalid");
        let event = events.try_recv().unwrap();
        assert_eq!(event["id"], id);
        assert_eq!(event["seq"], snap.seq + 1);
        assert_eq!(event["event"]["type"], "error");
        assert_eq!(event["event"]["kind"], "send_rejected");
        let after = app.chats.state(&id).unwrap();
        assert_eq!(after.seq, snap.seq + 1);
        assert!(!after.running && after.user.is_none() && after.history.is_empty());
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn stop_works_while_the_draft_is_held_by_a_long_job() {
        let (url, hits) = counting_ai();
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
        app.settings.set(&json!({ "ai": { "provider": "custom", "baseUrl": url, "model": "m1", "keys": { "custom": "sk-good-123456" } } })).unwrap();
        let id = app.store.create(Some("长活"), crate::new_project).unwrap().id;
        app.sessions.open(&id).unwrap();

        let (held_tx, held) = std::sync::mpsc::channel();
        let (go, go_rx) = std::sync::mpsc::channel::<()>();
        let (a, i) = (app.clone(), id.clone());
        let job = std::thread::spawn(move || a.sessions.with(&i, crate::editor::By::Ui, |_| { held_tx.send(()).unwrap(); go_rx.recv().ok(); Ok(()) }).map(|_| ()));
        held.recv().unwrap();
        let (a, i) = (app.clone(), id.clone());
        let sender = std::thread::spawn(move || a.chats.send(&a, &i, "加一条文字轨", &[]));
        wait_for("这句话登记上（界面在想，停止键要管用）", || app.chats.state(&id).unwrap().running);
        app.chats.stop(&id);
        go.send(()).unwrap();
        job.join().unwrap().unwrap();
        sender.join().unwrap().unwrap();
        wait_for("这一轮收尾", || !app.chats.state(&id).unwrap().running && app.chats.state(&id).unwrap().user.is_none());
        assert_eq!(hits.load(Ordering::SeqCst), 0, "按了停止，长活结束后还是去问了 AI");
        assert!(app.sessions.project(&id).unwrap().tracks.iter().all(|t| t.id.as_str() != "tAI"), "按了停止，AI 还是动了手");
        assert_eq!(app.chats.history(&id).unwrap().last().map(|l| l.text.as_str()), Some("加一条文字轨"), "说的话要存下");
    }

    struct SlowJob(Arc<App>);
    impl yunxin_mcp::Editor for SlowJob {
        fn projects(&self) -> Result<Vec<yunxin_mcp::Project>, Say> { unimplemented!() }
        fn create(&self, _: &str) -> Result<yunxin_mcp::Project, Say> { unimplemented!() }
        fn open(&self, _: &str) -> Result<(), Say> { unimplemented!() }
        fn import(&self, _: &str, _: &[String]) -> Result<Vec<String>, Say> { unimplemented!() }
        fn brief(&self, _: &str) -> Result<Reply, Say> { unimplemented!() }
        fn apply(&self, _: &str, _: &[yunxin_core::Op], _: &[String]) -> Result<Reply, Say> { unimplemented!() }
        fn undo(&self, _: &str, _: bool) -> Result<Reply, Say> { unimplemented!() }
        fn export(&self, project: &str, spec: &yunxin_mcp::ExportSpec, note: &Note) -> Result<Reply, Say> {
            let concurrent = slow_export(&self.0, project);
            let result = yunxin_mcp::Editor::export(&Host(self.0.clone()), project, spec, note);
            assert!(self.0.exports.jobs().iter().any(|j| j.job == concurrent.job && j.state == "running"));
            self.0.exports.cancel(&concurrent.job).unwrap();
            result
        }
        fn frames(&self, _: &str, _: &[f64]) -> Result<Vec<Vec<u8>>, Say> { unimplemented!() }
        fn actions(&self) -> Result<Vec<yunxin_mcp::Action>, Say> { unimplemented!() }
        fn run(&self, project: &str, name: &str, _: &Value, _: bool, _: &Note) -> Result<Reply, Say> {
            let r = yunxin_core::Reporter::silent();
            let job = crate::Job { stop: r.clone(), name: name.into(), since: Instant::now(), by: crate::editor::By::Ai };
            self.0.running.lock().unwrap().insert(project.into(), job);
            let _ = track_job(&r);
            let t0 = Instant::now();
            while !r.is_cancelled() && t0.elapsed() < WATCHDOG {
                std::thread::sleep(Duration::from_millis(10));
            }
            self.0.running.lock().unwrap().remove(project);
            if r.is_cancelled() { Err(Say("停了".into())) } else { Ok(Reply::default()) }
        }
    }

    fn slow_export(app: &App, draft: &str) -> crate::export::ExportJob {
        app.exports.spawn(draft, "video", std::env::temp_dir().join("yx-假导出.mp4"), |_, r| {
            let t0 = Instant::now();
            while !r.is_cancelled() && t0.elapsed() < WATCHDOG {
                std::thread::sleep(Duration::from_millis(10));
            }
            if r.is_cancelled() { Err(CmdError::new("cancelled", "停了")) } else { Ok(Vec::new()) }
        })
    }

    #[test]
    fn stop_also_stops_the_export_the_ai_started() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
        let theirs = slow_export(&app, "别的草稿");
        let id = app.store.create(Some("排队导出"), crate::new_project).unwrap().id;
        let earlier = slow_export(&app, &id);
        let token = yunxin_ai::CancellationToken::new();
        let host = Arc::new(ChatHost { permit: None, host: Arc::new(SlowJob(app.clone())), token: token.clone(), split_second: None });
        let h = host.clone();
        let run = std::thread::spawn(move || yunxin_mcp::Editor::export(&*h, &id, &yunxin_mcp::ExportSpec::default(), &Note::default()));
        let state = |job: &str| app.exports.jobs().into_iter().find(|j| j.job == job).unwrap().state;
        wait_for("AI 的导出开了", || app.exports.jobs().len() == 4 || run.is_finished());
        let own = app.exports.jobs().into_iter().find(|j| j.output.ends_with("排队导出.mp4")).unwrap();
        assert!(own.queued);
        token.cancel();
        let got = run.join().unwrap();
        assert!(matches!(&got, Err(Say(m)) if m == "用户停止了导出"), "按了停止，AI 叫的导出没停：{got:?}");
        assert_eq!(state(&own.job), "cancelled");
        assert_eq!((state(&theirs.job), state(&earlier.job)), ("running", "running"), "别人的导出不该停");
        for j in [&theirs.job, &earlier.job] {
            app.exports.cancel(j).unwrap();
        }
    }

    #[test]
    fn stop_only_reaches_the_registered_job_even_if_the_same_name_is_reused() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
        let token = yunxin_ai::CancellationToken::new();
        let host = ChatHost { permit: None, host: Arc::new(Host(app.clone())), token: token.clone(), split_second: None };
        let name = "yunxin.talk-listen";
        let other = yunxin_core::Reporter::silent();
        host.stoppable(|| {
            let ours = yunxin_core::Reporter::silent();
            track_job(&ours).unwrap();
            let job = crate::Job { stop: other.clone(), name: name.into(), since: Instant::now(), by: crate::editor::By::Mcp };
            app.running.lock().unwrap().insert("p1".into(), job);
            token.cancel();
            wait_for("助手实际启动的任务被停下", || ours.is_cancelled());
            assert!(!other.is_cancelled());
            app.running.lock().unwrap().remove("p1");
            let error = app.run_job("p1", name, &json!({}), crate::editor::By::Ai, |_| {}).unwrap_err();
            assert_eq!(error.code, "cancelled");
            assert!(!app.running.lock().unwrap().contains_key("p1"));
            Ok(())
        }).unwrap();
    }

    #[test]
    fn stop_also_stops_the_job_the_ai_started() {
        let _zh = crate::lang::force(false);
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
        let other = yunxin_core::Reporter::silent();
        let job = crate::Job { stop: other.clone(), name: "yunxin.talk-listen".into(), since: Instant::now(), by: crate::editor::By::Mcp };
        app.running.lock().unwrap().insert("别的草稿".into(), job);
        let token = yunxin_ai::CancellationToken::new();
        let host = Arc::new(ChatHost { permit: None, host: Arc::new(SlowJob(app.clone())), token: token.clone(), split_second: None });
        let h = host.clone();
        let run = std::thread::spawn(move || yunxin_mcp::Editor::run(&*h, "p1", "yunxin.talk-listen", &json!({}), false, &Note::default()));
        wait_for("功能开跑", || app.running.lock().unwrap().contains_key("p1"));
        token.cancel();
        let got = run.join().unwrap();
        assert!(matches!(&got, Err(Say(m)) if m == "停了"), "按了停止，AI 叫的功能没停：{got:?}");
        assert!(!other.is_cancelled(), "别的草稿上外面 AI 起的功能不该停");
        let again = yunxin_mcp::Editor::run(&*host, "p1", "yunxin.talk-listen", &json!({}), false, &Note::default());
        assert!(matches!(&again, Err(Say(m)) if m.contains("停止")) && !app.running.lock().unwrap().contains_key("p1"), "停了以后不该再开新功能：{again:?}");
    }

    #[test]
    fn deleting_mid_answer_keeps_the_draft_restorable() {
        use std::io::{Read, Write};
        let (seen_tx, seen) = std::sync::mpsc::channel();
        let (_hold, hold_rx) = std::sync::mpsc::channel::<()>();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Some(Ok(mut s)) = l.incoming().next() {
                let _ = s.read(&mut [0u8; 16384]);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\xe5\x89\x8d\xe5\x8d\x8a\"}}]}\n\n");
                let _ = s.flush();
                let _ = seen_tx.send(());
                let _ = hold_rx.recv();
            }
        });
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let slow_end: crate::Emit = Arc::new(|name: &str, v: Value| {
            if name == "ai:event" && v["event"]["type"] == "done" {
                std::thread::sleep(Duration::from_millis(300));
            }
        });
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, slow_end).unwrap());
        app.settings.set(&json!({ "ai": { "provider": "custom", "baseUrl": format!("http://{addr}/v1"), "model": "m1", "keys": { "custom": "sk-good-123456" } } })).unwrap();
        let id = app.store.create(Some("说着就删"), crate::new_project).unwrap().id;
        let dir = app.store.dir(&id).unwrap();
        app.sessions.open(&id).unwrap();
        app.chats.send(&app, &id, "把口误剪掉", &[]).unwrap();
        seen.recv_timeout(WATCHDOG).unwrap();
        wait_for("回了一半", || !app.chats.state(&id).unwrap().events.is_empty());

        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(crate::projects::delete_with_chat(&app, &id)).unwrap();
        wait_for("AI 这一轮收完尾", || app.chats.state(&id).is_ok_and(|s| s.user.is_none()));
        assert!(!dir.exists(), "删掉后原处又冒出了草稿文件夹（里面只有对话）");
        assert!(app.store.trash_list().iter().any(|p| p.info.id == id));
        app.store.restore(&id).expect("最近删除里恢复不回来");
        let said: Vec<_> = app.chats.history(&id).unwrap().into_iter().map(|l| l.text).collect();
        assert_eq!(said, ["把口误剪掉", "前半"], "说过的话要跟着草稿进最近删除、恢复回来");
    }

    #[test]
    fn english_ui_gets_english_replies_and_errors() {
        use std::io::{Read, Write};
        let _en = crate::lang::force(true);
        let bodies = Arc::new(Mutex::new(Vec::<String>::new()));
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let seen = bodies.clone();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let (mut req, mut buf) = (Vec::new(), [0u8; 8192]);
                while let Ok(n @ 1..) = s.read(&mut buf) {
                    req.extend_from_slice(&buf[..n]);
                    let Some(end) = req.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    let head = String::from_utf8_lossy(&req[..end]).to_lowercase();
                    let len = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                    if req.len() >= end + 4 + len {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&req).to_string();
                let reply = if text.to_lowercase().contains("bearer sk-good") {
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Done.\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_string()
                } else {
                    let b = r#"{"error":{"message":"bad key","type":"auth"}}"#;
                    format!("HTTP/1.1 401 Unauthorized\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{b}", b.len())
                };
                seen.lock().unwrap().push(text);
                let _ = s.write_all(reply.as_bytes());
            }
        });
        let events = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
        let got = events.clone();
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(move |name: &str, v: Value| got.lock().unwrap().push((name.into(), v)))).unwrap());
        let id = app.store.create(Some("English"), crate::new_project).unwrap().id;

        let no_key = app.chats.send(&app, &id, "hi", &[]).unwrap_err().message;
        assert_eq!(no_key, Provider::INVALID_URL_EN);
        app.settings.set(&json!({ "ai": { "baseUrl": format!("http://{addr}/v1"), "model": "m1" } })).unwrap();
        assert_eq!(app.chats.send(&app, &id, "hi", &[]).unwrap_err().message, "Enter the key for this endpoint in Settings");
        assert_eq!(app.chats.send(&app, &id, "   ", &[]).unwrap_err().message, "Say something first");

        app.settings.set(&json!({ "ai": { "provider": "custom", "baseUrl": format!("http://{addr}/v1"), "model": "m1", "keys": { "custom": "sk-good-123456" } } })).unwrap();
        app.chats.send(&app, &id, "trim the pauses", &[]).unwrap();
        wait_for("说完", || !app.chats.state(&id).unwrap().running && app.chats.state(&id).unwrap().user.is_none());
        let body = bodies.lock().unwrap().last().cloned().unwrap();
        assert!(body.contains("talk to the user in plain English"), "系统提示里没让 AI 用英文说");

        app.settings.set(&json!({ "ai": { "keys": { "custom": "sk-bad-1234567" } } })).unwrap();
        app.chats.send(&app, &id, "again", &[]).unwrap();
        wait_for("报错", || events.lock().unwrap().iter().any(|(n, v)| n == "ai:event" && v["event"]["type"] == "error"));
        let all = events.lock().unwrap().clone();
        let err = all.iter().find(|(n, v)| n == "ai:event" && v["event"]["type"] == "error").unwrap();
        assert_eq!(err.1["event"]["message"], english_error(yunxin_ai::ErrorKind::Auth), "{all:?}");
        let open = all.iter().find(|(n, _)| n == "settings:open").unwrap();
        assert_eq!(open.1["reason"], english_error(yunxin_ai::ErrorKind::Auth));
    }
}

#[cfg(test)]
mod props_shell_jobs {
    use super::*;
    use crate::App;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
    }

    fn draft_with(names: &[String]) -> yunxin_core::Project {
        let mut ed = yunxin_core::Editor::new(yunxin_core::Project::new(1080, 1920, yunxin_core::Fps::new(30, 1)));
        let ops: Vec<yunxin_core::Op> = names
            .iter()
            .enumerate()
            .map(|(i, n)| serde_json::from_value(json!({"op": "add_clip", "track": "t1", "clip": {"id": format!("c{i}"), "name": n,
                "start": i as i64 * 1_000_000, "src_in": 0, "src_out": 1_000_000, "source": {"type": "video", "path": "a.mp4", "duration": 9_000_000}}})).unwrap())
            .collect();
        ed.apply(&ops, "放片段").unwrap();
        ed.project
    }

    fn shown(p: &yunxin_core::Project, id: &str) -> String {
        let (_, c) = yunxin_core::query::find_clip(p, &yunxin_core::Id(id.into())).unwrap();
        format!("{}「{}」{}–{}", c.source.label(), yunxin_core::query::display_name(c), yunxin_core::fmt_time(c.start), yunxin_core::fmt_time(c.end()))
    }

    fn roundtrip(case: u64, said: &str, names: &[String], pick: &[usize]) {
        let p = draft_with(names);
        let ids: Vec<String> = pick.iter().map(|i| format!("c{i}")).collect();
        let stored = format!("{said}{}", refs_text(&p, &ids).unwrap());
        let (text, refs) = split_refs(&stored);
        let want: Vec<String> = ids.iter().map(|i| shown(&p, i)).collect();
        assert_eq!((text.as_str(), refs), (said, want), "种子 {case}：片段名 {names:?}");
    }

    #[test]
    fn refs_split_back_exactly() {
        let mut r = Rng(0xC4A7_0001);
        let parts = ["把", "这几段", "剪短", "\n", " ", "a", "1", "。", "选中的", "「", "」", "-"];
        let names = ["开场", "口播", "空镜 2", "A-B", "", "（结尾）", "店门口"];
        for case in 0..400 {
            let said: String = (0..r.below(8)).map(|_| parts[r.below(parts.len() as u64) as usize]).collect();
            let n = 1 + r.below(8) as usize;
            let clip_names: Vec<String> = (0..n).map(|_| names[r.below(names.len() as u64) as usize].to_string()).collect();
            let pick: Vec<usize> = (0..r.below(n as u64 + 1)).map(|_| r.below(n as u64) as usize).collect();
            roundtrip(case, &said, &clip_names, &pick);
        }
    }

    #[test]
    fn refs_with_dots_or_newlines_in_names_split_back_exactly() {
        roundtrip(0, "看看", &["开场 · 第一段".to_string()], &[0]);
        roundtrip(1, "看看", &["上半\n- 下半".to_string()], &[0]);
        roundtrip(2, &format!("看看{REFS_HEAD}"), &["原文 · {\"clip\":42}\r\n- 继续".into(), " · 第二段".into()], &[1, 0, 1]);
        let old = format!("看看{REFS_HEAD}\n- 视频「上半 · 一\n- 下半」0.00s–1.00s · {{\"clip\":\"c1\",\"track\":\"t1\",\"start\":0,\"end\":1000000}}");
        assert_eq!(split_refs(&old), ("看看".into(), vec!["视频「上半 · 一\n- 下半」0.00s–1.00s".into()]));
    }

    fn app(t: &std::path::Path) -> Arc<App> {
        let dirs = crate::dirs::Dirs::new(t.join("d"), t.join("c"), &t.join("m"));
        let a = Arc::new(App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
        a.settings.set(&json!({ "ai": { "provider": "custom", "baseUrl": "http://127.0.0.1:9/v1", "model": "m", "keys": { "custom": "sk-test-123456" } } })).unwrap();
        a
    }

    #[test]
    fn failed_sends_never_leave_the_draft_busy() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let mut r = Rng(0xC4A7_0002);
        let saved = a.store.create(Some("对话"), crate::new_project).unwrap().id;
        a.sessions.apply(&saved, &serde_json::from_value::<Vec<yunxin_core::Op>>(json!([{"op": "add_clip", "track": "t1", "clip": {"id": "c1", "start": 0,
            "src_in": 0, "src_out": 1_000_000, "source": {"type": "video", "path": "a.mp4", "duration": 9_000_000}}}])).unwrap(), crate::editor::By::Ui).unwrap();
        for case in 0..60 {
            let blank = a.store.begin().unwrap().id;
            let id = match r.below(3) { 0 => saved.clone(), 1 => blank.clone(), _ => "p1".to_string() };
            let (text, clips, want): (&str, Vec<String>, &str) = match r.below(4) {
                0 => (" \n ", vec![], "invalid"),
                1 => ("看看", vec!["没有这段".into()], "invalid"),
                2 => ("看看", (0..51 + r.below(5)).map(|_| "c1".to_string()).collect(), "invalid"),
                _ if id == "p1" => ("看看", vec![], "not_found"),
                _ => ("看看", vec!["c1".into(), "不在了".into()], "invalid"),
            };
            let want = if id == "p1" && !text.trim().is_empty() { "not_found" } else { want };
            for round in 0..2 {
                let e = a.chats.send(&a, &id, text, &clips).unwrap_err();
                assert_eq!(e.code, want, "种子 {case} 第 {round} 次（{id}）：{}", e.message);
                if id != "p1" {
                    let st = a.chats.state(&id).unwrap();
                    assert!(!st.running && st.user.is_none(), "种子 {case}：出错了还挂着「正在说」");
                }
            }
            if id == blank {
                assert!(a.sessions.finish_start(&blank).is_ok(), "种子 {case}：出错的一句还占着新建草稿");
            }
        }
    }

    #[test]
    fn run_guard_releases_running_and_hold_on_panic() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("d"), t.path().join("c"), &t.path().join("m"));
        let events = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
        let evs = events.clone();
        let emit: Emit = Arc::new(move |name: &str, payload: Value| {
            evs.lock().unwrap().push((name.to_string(), payload));
        });
        let app = Arc::new(App::new(dirs, t.path().join("exe"), false, None, emit.clone()).unwrap());
        let id = app.store.begin().unwrap().id;
        let hold = app.sessions.hold_start(&id).unwrap();
        let running = app.chats.running.clone();
        running.lock().unwrap().running.insert(
            id.clone(),
            RunningChat {
                token: yunxin_ai::CancellationToken::new(),
                user: ChatLine { role: "user", text: "测试".into(), refs: vec![] },
                events: Vec::new(),
                done: false,
            },
        );
        assert_eq!(app.sessions.finish_start(&id).unwrap_err().code, "busy");
        let id2 = id.clone();
        let r2 = running.clone();
        let handle = std::thread::spawn(move || {
            let _guard = ChatRunGuard {
                running: r2,
                emit,
                id: id2,
                hold: Some(hold),
                english: false,
                finished: false,
            };
            panic!("boom");
        });
        assert!(handle.join().is_err());
        assert!(!running.lock().unwrap().running.contains_key(&id));
        assert!(app.sessions.finish_start(&id).unwrap());
        let captured = events.lock().unwrap();
        assert!(captured.iter().any(|(n, v)| n == "ai:event" && v["id"] == id && v["event"]["type"] == "error"));
    }
}
