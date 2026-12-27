#![allow(dead_code)]

use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use yunxin_core::{Clip, Fps, Id, Op, Project as Draft, Source, SECOND};
use yunxin_mcp::{editor::say, Action, Editor, ExportSpec, Note, Project, Reply, Say};

pub const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];
pub const REAL_INPUTS: [&str; 10] = [
    "yunxin.docs-import",
    "yunxin.export-premiere",
    "yunxin.template-apply",
    "yunxin.make-film",
    "yunxin.talk-fix",
    "yunxin.duck",
    "yunxin.beats",
    "yunxin.pic-frame",
    "yunxin.caption-import",
    "yunxin.font-add",
];
pub const SECRET: &str = "sk-secret-0123456789";

pub struct Fake {
    pub dir: PathBuf,
    pub draft: Mutex<yunxin_core::Editor>,
    pub calls: Mutex<Vec<(String, Value)>>,
    pub slow: Duration,
    pub locked: bool,
}

impl Fake {
    pub fn new(dir: PathBuf) -> Self {
        let mut ed = yunxin_core::Editor::new(Draft::new(1080, 1920, Fps::new(30, 1)));
        let main = ed.project.tracks[yunxin_core::main_index(&ed.project).unwrap()].id.clone();
        let clip = Clip::new(Id::from("c1"), Source::Video { path: "assets/口播.mp4".into(), duration: Some(10 * SECOND) }, 0, 0, 10 * SECOND);
        ed.apply(&[Op::AddClip { track: main, clip }], "放素材").unwrap();
        Fake { dir, draft: Mutex::new(ed), calls: Mutex::new(vec![]), slow: Duration::ZERO, locked: false }
    }
    fn log(&self, m: &str, v: Value) {
        self.calls.lock().unwrap().push((m.into(), v));
    }
    pub fn called(&self, m: &str) -> Vec<Value> {
        self.calls.lock().unwrap().iter().filter(|(n, _)| n == m).map(|(_, v)| v.clone()).collect()
    }
    fn project(&self) -> Project {
        Project { id: "p1".into(), name: "测试工程".into(), path: self.dir.display().to_string(), opened_at: 2, duration: Some(10.0) }
    }
}

impl Editor for Fake {
    fn projects(&self) -> Result<Vec<Project>, Say> {
        let old = Project { id: "p0".into(), name: "旧工程".into(), path: "/nowhere".into(), opened_at: 1, duration: None };
        Ok(vec![old, self.project()])
    }
    fn create(&self, name: &str) -> Result<Project, Say> {
        self.log("create", json!(name));
        Ok(Project { id: "p2".into(), name: name.into(), ..self.project() })
    }
    fn open(&self, project: &str) -> Result<(), Say> {
        self.log("open", json!(project));
        Ok(())
    }
    fn import(&self, project: &str, files: &[String]) -> Result<Vec<String>, Say> {
        self.log("import", json!({ "project": project, "files": files }));
        Ok(files.iter().map(|f| format!("assets/{}", f.rsplit('/').next().unwrap())).collect())
    }
    fn brief(&self, _: &str) -> Result<Reply, Say> {
        Ok(Reply::lines(yunxin_core::brief(&self.draft.lock().unwrap().project).lines()))
    }
    fn apply(&self, _: &str, ops: &[Op], notes: &[String]) -> Result<Reply, Say> {
        self.log("apply", json!(notes));
        let mut ed = self.draft.lock().unwrap();
        let made = ed.apply(ops, "AI 改的").map_err(|e| Say(e.message))?;
        Ok(Reply { lines: vec![format!("改好了，{} 步", ops.len())], data: json!({ "created": made.iter().map(|i| i.0.clone()).collect::<Vec<_>>() }) })
    }
    fn undo(&self, _: &str, one_click: bool) -> Result<Reply, Say> {
        self.log("undo", json!(one_click));
        let what = self.draft.lock().unwrap().undo().map_err(|e| Say(e.message))?;
        Ok(Reply::lines([what.map_or("没有能撤的".into(), |w| format!("撤掉了：{w}"))]))
    }
    fn export(&self, _: &str, spec: &ExportSpec, note: &Note) -> Result<Reply, Say> {
        note.set("画到第 1 帧");
        std::thread::sleep(self.slow);
        let file = self.dir.join("成片.mp4");
        std::fs::write(&file, vec![0u8; 2_000_000]).unwrap();
        Ok(Reply { lines: vec![format!("→ {}", file.display()), format!("✗ 用了 {SECRET} 的配音")], data: json!({ "file": file, "spec": spec }) })
    }
    fn frames(&self, _: &str, times: &[f64]) -> Result<Vec<Vec<u8>>, Say> {
        self.log("frames", json!(times));
        Ok(vec![PNG.to_vec(); times.len().max(1)])
    }
    fn actions(&self) -> Result<Vec<Action>, Say> {
        let a = |id: &str, title: &str, effects: &str| Action { id: id.into(), title: title.into(), description: format!("{title}的说明"), input: json!({ "type": "object" }), effects: effects.into() };
        let mut all = vec![a("yunxin.pic-mask", "打码", "write"), a("yunxin.share", "发抖音", "send"), a("yunxin.ai-image", "AI 生图", "spend"), a("yunxin.auto-save", "内部", "write"), a("yunxin.talk-listen", "听口播", "read")];
        let real: Value = serde_json::from_str(include_str!("../../../engine/inputs.json")).unwrap();
        for id in REAL_INPUTS {
            all.push(Action { id: id.into(), title: id.into(), description: String::new(), input: real[id].clone(), effects: "write".into() });
        }
        Ok(all)
    }
    fn run(&self, _: &str, name: &str, input: &Value, confirmed: bool, note: &Note) -> Result<Reply, Say> {
        self.log(name, json!({ "input": input, "confirmed": confirmed }));
        note.set(format!("在做 {name}"));
        match name {
            "yunxin.talk-listen" => Ok(Reply::lines(["1 [0.0] 大家好", "2 [1.2] 呃 今天说说租车"])),
            "yunxin.talk-read" => Ok(Reply { lines: vec![], data: json!({ "lines": [{ "line": 1, "text": "欢迎来到星合租车" }, { "line": 2, "text": "星合租车很便宜" }] }) }),
            "yunxin.one-click" if input.get("answer").is_none() => Ok(Reply { lines: vec![], data: json!({ "ask": { "prompt": "回 {\"cuts\":[]}", "inputs": ["1 大家好"] } }) }),
            "yunxin.auto-music" => Ok(Reply { lines: vec!["配上了".into()], data: json!({ "clips": ["c9"] }) }),
            "yunxin.duck" => say("没找到人声"),
            "yunxin.beats" if input["whole"] == true || input["file"].is_string() => Ok(Reply { lines: vec!["每分钟 120 拍".into()], data: json!({ "bpm": 120, "beats": [0.25, 0.75, 1.25], "strong": 0 }) }),
            "yunxin.pic-mask" => Ok(Reply { lines: vec!["打好了".into()], data: json!({ "image": format!("data:image/png;base64,{}", base64_png()) }) }),
            "yunxin.pic-frame" => Ok(Reply { lines: vec!["c1 素材第 2.5 秒".into()], data: json!({ "clip": "c1", "at": 2.5, "image": format!("data:image/jpeg;base64,{}", base64_png()), "masks": null }) }),
            _ => Ok(Reply::lines(["好了"])),
        }
    }
    fn gate(&self) -> Result<(), Say> {
        if self.locked { say("编辑器已拒绝访问") } else { Ok(()) }
    }
    fn secrets(&self) -> Vec<String> {
        vec![SECRET.into()]
    }
}

pub fn base64_png() -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(PNG)
}

pub fn tempdir() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("yx").tempdir().unwrap()
}
