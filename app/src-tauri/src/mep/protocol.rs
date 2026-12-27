use crate::dirs::now_ms;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use yunxin_core::{duration, secs, to_secs, Id, Op, Project};

pub(super) const MAX_BYTES: u64 = 2 << 20;
pub(super) const IDLE: u64 = 30 * 60 * 1000;
pub(super) const HEARTBEAT: u64 = 2000;
pub(super) const KEPT: usize = 200;
pub(super) const ENTRY: &str = "先确认用户要做的编辑。读 mep.json 和 docs/timeline.md。仅在 status.json 为 open 且心跳不超过 20 秒时操作。每次读最新 project.json，将 revision 用作 base。只向 requests 写入，先写 <id>.tmp 再改名为 <id>.json。每次使用新编号，等 results 下同名回执。口令仅写入请求，不转发或显示。冲突时重读并确认用户意图。";
pub(super) const GUIDE: &str = "每单带 mep（整数 1）、key、who、base，只选 ops 或 look。时间用成片秒数。project.json 的 clips 按轨道列出，锁定的轨道不可编辑。ops 为 1 至 100 项，整批生效，一步撤销。切开片段用 {\"op\":\"cut\",\"clip\":\"片段编号\",\"at\":1.5}，切点在片段内部。移动用 {\"op\":\"move\",\"clip\":\"片段编号\",\"at\":2}，新起点从 0 到片尾，沿用编组、主轨磁吸和联动规则。新片段编号见 changes.created。预览用 {\"look\":{\"times\":[0,1.5],\"width\":540}}，1 至 12 个时间点，须在片尾前，默认宽 540，可选 160 至 960，按导出效果含字幕。图片相对路径依次见 result.files。";

const ERRORS: &[(&str, &str, &str)] = &[
    ("bad_request", "fix", "请核对字段、时间和轨道占用，按说明修改后换新编号"),
    ("unsupported_version", "fix", "请使用 mep 版本 1"),
    ("unauthorized", "user", "请用户重新复制协作指令"),
    ("order_closed", "user", "协作已关闭，请用户重新开启"),
    ("id_used", "fix", "已处理过此编号，请换新编号"),
    ("conflict", "reread", "工程已有更新，请重读 project.json"),
    ("clip_unavailable", "reread", "片段不存在或轨道已锁，请重新选择可编辑片段"),
    ("not_ready", "fix", "无法安全生成完整画面，请检查素材和打码范围"),
    ("needs_user", "user", "请用户在软件中核对草稿保存情况"),
    ("busy", "later", "草稿正忙，请稍后换新编号重试"),
    ("interrupted", "reread", "操作可能已生效，请先核对最新工程"),
    ("failed", "no", "本次处理失败，请告知用户检查草稿"),
];

pub(super) fn manifest() -> Value {
    let mut errors = json!({});
    for (code, retry, meaning) in ERRORS {
        errors[*code] = json!({"retry":retry,"meaning":meaning});
    }
    json!({
        "protocol":"mep/1", "name":"Motion Edit Protocol",
        "app":{"name":crate::lang::product_name(),"version":env!("CARGO_PKG_VERSION")},
        "entry":"README.md", "docs":{"timeline":"docs/timeline.md"},
        "state":{"status":"status.json","project":"project.json"},
        "request":{"file":"requests/<id>.json","id":"^[A-Za-z0-9_-]{1,100}$","maxBytes":MAX_BYTES,
            "fields":{"mep":1,"key":"本单口令","who":"署名 1 至 24 字，首字为字母或数字，允许空格、点、下划线和短横线","base":"最新 revision","id":"可省略，否则须与文件名一致"}},
        "result":{"file":"results/<id>.json","kept":KEPT,"fields":["mep","id","ok","at","revision","result","changes","error"]},
        "kinds":{"ops":{"base":true,"doc":"docs/timeline.md"},"look":{"base":true,"doc":"docs/timeline.md"}},
        "ops":["cut","move"], "limits":{"opsPerRequest":100,"lookTimes":12,"lookWidth":[160,960]},
        "errors":errors,
        "retry":{"fix":"更正后换编号","user":"请用户处理","reread":"重读工程","later":"稍后再试","no":"停止重试"},
        "heartbeat":{"file":"status.json","field":"alive","everyMs":HEARTBEAT,"staleMs":20000,"states":["open","expired","stopped","offline"]},
        "order":{"idleMs":IDLE}
    })
}

pub(super) fn issue(code: &str) -> Value {
    let (code, retry, message) = ERRORS.iter().find(|v| v.0 == code).unwrap_or_else(|| ERRORS.last().unwrap());
    json!({"code":code,"retry":retry,"message":message})
}

pub(super) fn failure(id: &str, revision: &str, error: Value) -> Value {
    json!({"mep":1,"id":id,"ok":false,"at":now_ms(),"revision":revision,"error":error})
}

pub(super) fn valid_id(id: &str) -> bool {
    (1..=100).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

pub(super) fn valid_revision(s: &str) -> bool {
    (16..=64).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

pub(super) fn alias(id: &Id) -> String {
    format!("{:x}", Sha256::digest(id.as_str()))[..24].to_owned()
}

pub(super) fn mirror(p: &Project, rev: &str) -> Value {
    let mut clips = Vec::new();
    for (index, track) in p.tracks.iter().enumerate() {
        for c in &track.clips {
            clips.push(
                json!({"id":alias(&c.id),"track":index,"kind":c.source.label(),"locked":track.locked,
                "start":to_secs(c.start),"end":to_secs(c.end())}),
            );
        }
    }
    json!({"revision":rev,"duration":to_secs(duration(p)),"clips":clips})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    who: String,
    base: String,
    #[serde(default)]
    id: Value,
    #[serde(default)]
    ops: Value,
    #[serde(default)]
    look: Value,
    mep: Value,
    key: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    op: String,
    clip: String,
    at: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Look {
    pub times: Vec<f64>,
    pub width: Option<u32>,
    captions: Option<bool>,
}

pub(super) enum Job {
    Apply(Vec<Op>),
    Frames(Look),
}

fn step_error(code: &str, step: usize) -> Value {
    let mut error = issue(code);
    error["message"] = json!(format!("第 {step} 项，{}", error["message"].as_str().unwrap()));
    error
}

pub(super) fn ops_error(e: yunxin_core::Error) -> Value {
    let step = e
        .message
        .strip_prefix("第 ")
        .and_then(|s| s.split_once(" 步"))
        .and_then(|v| v.0.parse().ok())
        .unwrap_or(1);
    let code = match e.code {
        yunxin_core::ErrorCode::NotFound | yunxin_core::ErrorCode::Locked => "clip_unavailable",
        _ => "bad_request",
    };
    step_error(code, step)
}

pub(super) fn parse(bytes: &[u8], id: &str, key: &str, rev: &str, p: &Project) -> Result<Job, Value> {
    let bad = || issue("bad_request");
    let raw: Value = serde_json::from_slice(bytes).map_err(|_| bad())?;
    if raw["mep"] != 1 {
        return Err(issue("unsupported_version"));
    }
    if !yunxin_mcp::bridge::same(key, raw["key"].as_str().unwrap_or_default()) {
        return Err(issue("unauthorized"));
    }
    let req: Envelope = serde_json::from_slice(bytes).map_err(|_| bad())?;
    if req.mep != 1
        || req.key != key
        || raw.get("id").is_some() && req.id != id
        || raw.get("ops").is_some() == raw.get("look").is_some()
        || !valid_revision(&req.base)
        || !(1..=24).contains(&req.who.chars().count())
        || !req.who.starts_with(char::is_alphanumeric)
        || req.who.ends_with(' ')
        || !req.who.chars().all(|c| c.is_alphanumeric() || " ._-".contains(c))
    {
        return Err(bad());
    }
    if req.base != rev {
        return Err(issue("conflict"));
    }
    let end = duration(p);
    if let Some(ops) = req.ops.as_array() {
        if !(1..=100).contains(&ops.len()) {
            return Err(bad());
        }
        let mut edits = Vec::new();
        for (i, v) in ops.iter().enumerate() {
            let invalid = || step_error("bad_request", i + 1);
            let e: Edit = serde_json::from_value(v.clone()).map_err(|_| invalid())?;
            if e.at < 0.0 || e.at > to_secs(end) || !matches!(e.op.as_str(), "cut" | "move") {
                return Err(invalid());
            }
            let clip = p
                .tracks
                .iter()
                .filter(|t| !t.locked)
                .flat_map(|t| &t.clips)
                .find(|c| alias(&c.id) == e.clip)
                .ok_or_else(|| step_error("clip_unavailable", i + 1))?
                .id
                .clone();
            let at = secs(e.at);
            edits.push(if e.op == "cut" {
                Op::Split { clip, at }
            } else {
                Op::Move {
                    clip,
                    start: at,
                    track: None,
                }
            });
        }
        Ok(Job::Apply(edits))
    } else {
        let look: Look = serde_json::from_value(req.look).map_err(|_| bad())?;
        if !(1..=12).contains(&look.times.len())
            || look.captions == Some(false)
            || !(160..=960).contains(&look.width.unwrap_or(540))
            || look.times.iter().any(|&s| s < 0.0 || secs(s) >= end)
        {
            return Err(bad());
        }
        Ok(Job::Frames(look))
    }
}
