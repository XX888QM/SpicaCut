#![cfg(unix)]

mod fake;

use fake::{tempdir, Fake};
use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use yunxin_mcp::{server::Server, tools::Tools, Edition};

const ME: Edition = Edition { customer: false };

async fn connect(fake: Arc<Fake>) -> RunningService<RoleClient, ()> {
    let (s, c) = tokio::io::duplex(1 << 20);
    let tools = Tools::with_wait(fake, ME, Duration::from_secs(10));
    tokio::spawn(async move {
        let running = Server::new(tools).serve(s).await.unwrap();
        let _ = running.waiting().await;
    });
    ().serve(c).await.unwrap()
}

async fn call(c: &RunningService<RoleClient, ()>, name: &'static str, args: Value) -> CallToolResult {
    c.call_tool(CallToolRequestParams::new(name).with_arguments(args.as_object().unwrap().clone())).await.unwrap()
}
fn text(r: &CallToolResult) -> String {
    r.content.iter().filter_map(|c| c.as_text().map(|t| t.text.clone())).collect::<Vec<_>>().join("\n")
}
fn failed(r: &CallToolResult) -> bool {
    r.is_error == Some(true)
}

fn value_for(e: &Value, path: &str) -> Option<Value> {
    if path.contains('*') || e.get("under").is_some() || e["optional"] == json!(true) && matches!(e["type"].as_str(), Some("object" | "array")) {
        return None;
    }
    let d = &e["default"];
    Some(match e["type"].as_str()? {
        "bool" => json!(!d.as_bool().unwrap_or(false)),
        "color" => json!("#123456"),
        "enum" => e["values"].as_array()?.iter().find(|v| *v != d)?.clone(),
        "string" if path == "/visual/lut" => json!("luts/look.cube"),
        "number" if path.starts_with("/visual/crop/") => json!(0.2),
        "string" => json!("测试"),
        t @ ("number" | "integer") => {
            let (lo, hi) = (e["min"].as_f64().or(e["min_exclusive"].as_f64()), e["max"].as_f64().or(e["max_exclusive"].as_f64()));
            let fits = |x: f64| lo.is_none_or(|l| x > l || (x == l && e["min"].is_number())) && hi.is_none_or(|h| x < h || (x == h && e["max"].is_number()));
            let base = d.as_f64().unwrap_or(0.0);
            let mid = match (lo, hi) {
                (Some(l), Some(h)) => (l + h) / 2.0,
                (Some(l), None) => l + 1.0,
                (None, Some(h)) => h - 1.0,
                _ => base + 1.0,
            };
            let pick = [mid, base + 1.0, base / 2.0, lo.unwrap_or(1.0) + 0.25, 1.0, 2.0].into_iter().map(|x| if t == "integer" { x.round() } else { x }).find(|x| fits(*x) && *x != base)?;
            if t == "integer" { json!(pick as i64) } else { json!(pick) }
        }
        _ => return None,
    })
}

fn applies(e: &Value, kind: &str) -> bool {
    match &e["on"] {
        Value::Null => true,
        Value::String(s) => s == kind,
        Value::Array(a) => a.iter().any(|x| x == kind),
        _ => false,
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() < 1e-9,
        _ => a == b,
    }
}

#[tokio::test]
async fn every_patchable_path_sets_through_the_tool() {
    let dir = tempdir();
    let fake = Arc::new(Fake::new(dir.path().to_path_buf()));
    let c = connect(fake.clone()).await;
    let fields: Value = serde_json::from_str(include_str!("../../core/fields.json")).unwrap();
    let main = {
        let p = &fake.draft.lock().unwrap().project;
        p.tracks[yunxin_core::main_index(p).unwrap()].id.0.clone()
    };
    let (mut tried, mut bad) = (0, Vec::new());
    for (scope, op, kind) in [("clip", "set", "video"), ("track", "set_track", "video"), ("project", "set_project", "")] {
        let mut n = 0;
        let mut list: Vec<&Value> = fields[scope].as_array().unwrap().iter().collect();
        list.sort_by_key(|e| e["path"] == "/locked");
        for e in list {
            let path = e["path"].as_str().unwrap();
            if !applies(e, kind) && scope != "project" {
                continue;
            }
            let Some(value) = value_for(e, path) else { continue };
            let mut o = json!({ "op": op, "path": path, "value": value });
            match scope {
                "clip" => o["clip"] = json!("c1"),
                "track" => o["track"] = json!(main),
                _ => {}
            }
            let r = call(&c, "jianji_timeline", json!({ "ops": [o] })).await;
            let now = serde_json::to_value(&fake.draft.lock().unwrap().project).unwrap();
            let target = match scope {
                "clip" => now["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap()).find(|x| x["id"] == "c1").cloned().unwrap(),
                "track" => now["tracks"].as_array().unwrap().iter().find(|t| t["id"] == json!(main)).cloned().unwrap(),
                _ => now,
            };
            if failed(&r) || !target.pointer(path).is_some_and(|v| same(v, &value)) {
                bad.push(format!("{op} {path} = {value}：{}", text(&r)));
            }
            n += 1;
        }
        assert!(n >= 5, "{scope} 只试了 {n} 条");
        tried += n;
    }
    assert!(bad.is_empty(), "试了 {tried} 条，{} 条没改上：\n{}", bad.len(), bad.join("\n"));
    assert!(tried > 60, "只试了 {tried} 条");
    c.cancel().await.unwrap();
}

#[tokio::test]
async fn files_outside_the_project_are_still_blocked() {
    let dir = tempdir();
    let fake = Arc::new(Fake::new(dir.path().to_path_buf()));
    let c = connect(fake.clone()).await;
    let video = |path: &str| json!({ "id": "c9", "start": 20_000_000, "src_in": 0, "src_out": 1_000_000, "source": { "type": "video", "path": path } });
    let compound = json!({ "id": "c8", "start": 30_000_000, "src_in": 0, "src_out": 1_000_000, "source": { "type": "compound", "tracks": [{ "id": "t9", "kind": "video", "clips": [video("/etc/hosts")] }] } });
    let main = {
        let p = &fake.draft.lock().unwrap().project;
        p.tracks[yunxin_core::main_index(p).unwrap()].id.0.clone()
    };
    let timeline = [
        json!({ "op": "add_clip", "track": main, "clip": video("/etc/hosts") }),
        json!({ "op": "add_clip", "track": main, "clip": compound }),
        json!({ "op": "insert_clip", "track": main, "at": 0, "clip": video("../../a.mp4") }),
        json!({ "op": "overwrite_clip", "track": main, "at": 0, "clip": video("../../a.mp4") }),
        json!({ "op": "paste", "track": main, "at": 0, "clips": [video("~/a.mp4")] }),
        json!({ "op": "replace_source", "clip": "c1", "source": { "type": "video", "path": "/etc/passwd" } }),
        json!({ "op": "set", "clip": "c1", "path": "/source/path", "value": "../../../etc/hosts" }),
        json!({ "op": "set", "clip": "c1", "path": "/source", "value": { "type": "image", "path": "file:///etc/hosts" } }),
        json!({ "op": "set", "clip": "c1", "path": "/visual/lut", "value": "/etc/hosts" }),
        json!({ "op": "set_project", "path": "/cover/image", "value": "/etc/hosts" }),
        json!({ "op": "set_project", "path": "/cover", "value": { "image": "../a.png" } }),
        json!({ "op": "set_project", "path": "/stage/background", "value": { "type": "image", "path": "/etc/hosts" } }),
    ];
    for op in timeline {
        let r = call(&c, "jianji_timeline", json!({ "ops": [op] })).await;
        assert!(failed(&r), "该拦没拦：{op}");
    }
    assert!(fake.called("apply").is_empty(), "拦下的不该交给软件");

    let runs = [
        json!({ "name": "yunxin.docs-import", "input": { "path": "/etc/hosts" } }),
        json!({ "name": "yunxin.template-apply", "input": { "template": "x", "fill": { "media": ["../../a.png"] } } }),
        json!({ "name": "yunxin.make-film", "input": { "template": "product", "photos": "a.png\n/etc/hosts" } }),
        json!({ "name": "yunxin.make-film", "input": { "template": "product", "photos": [{ "path": "/etc/hosts" }] } }),
        json!({ "name": "yunxin.make-film", "input": { "template": "product", "logo": "~/logo.png" } }),
        json!({ "name": "yunxin.export-premiere", "input": { "path": "/Users/someone/Desktop/a.xml" } }),
        json!({ "name": "yunxin.beats", "input": { "file": "/etc/hosts" } }),
        json!({ "name": "yunxin.beats", "input": { "file": "../../别人的/歌.mp3" } }),
    ];
    for r in runs {
        let got = call(&c, "jianji_run", r.clone()).await;
        assert!(failed(&got), "该拦没拦：{r}");
    }
    for name in fake::REAL_INPUTS {
        assert!(fake.called(name).is_empty(), "{name} 拦下的不该交给软件");
    }
    for files in [json!(["/etc/hosts"]), json!(["../a.mp4"])] {
        assert!(failed(&call(&c, "jianji_one_click", json!({ "kind": "koubo", "files": files })).await));
        assert!(failed(&call(&c, "jianji_open", json!({ "files": files })).await));
    }
    assert!(fake.called("import").is_empty() && fake.called("yunxin.one-click").is_empty());
    c.cancel().await.unwrap();
}

#[tokio::test]
async fn real_files_and_non_files_pass() {
    let dir = tempdir();
    let fake = Arc::new(Fake::new(dir.path().to_path_buf()));
    let c = connect(fake.clone()).await;
    let png = dir.path().join("照片.png");
    std::fs::write(&png, fake::PNG).unwrap();
    let png = png.display().to_string();
    let main = {
        let p = &fake.draft.lock().unwrap().project;
        p.tracks[yunxin_core::main_index(p).unwrap()].id.0.clone()
    };
    let ops = json!([
        { "op": "set", "clip": "c1", "path": "/visual/adjust/exposure", "value": 0.3 },
        { "op": "set", "clip": "c1", "path": "/visual/lut", "value": "luts/a.cube" },
        { "op": "add_clip", "track": main, "clip": { "id": "c7", "start": 10_000_000, "src_in": 0, "src_out": 2_000_000, "source": { "type": "image", "path": png } } },
        { "op": "set_project", "path": "/cover/image", "value": "cover.png" },
    ]);
    let r = call(&c, "jianji_timeline", json!({ "ops": ops })).await;
    assert!(!failed(&r), "{}", text(&r));
    for r in [
        json!({ "name": "yunxin.template-apply", "input": { "template": "x", "fill": { "media": [png, "assets/b.mp4"], "texts": { "title": "/visual/opacity" } } } }),
        json!({ "name": "yunxin.docs-import", "input": { "path": "资料/介绍.pdf" } }),
        json!({ "name": "yunxin.make-film", "input": { "template": "product", "photos": format!("assets/a.png\n{png}"), "name": "/新品/春季" } }),
        json!({ "name": "yunxin.talk-fix", "input": { "line": 1, "text": "/a/b/c 不是路径" } }),
        json!({ "name": "yunxin.export-premiere", "input": {} }),
        json!({ "name": "yunxin.beats", "input": { "file": "assets/配乐.m4a", "bpm": 120 } }),
        json!({ "name": "yunxin.beats", "input": { "clip": "c1", "whole": true } }),
    ] {
        let got = call(&c, "jianji_run", r.clone()).await;
        assert!(!failed(&got), "{r}: {}", text(&got));
    }
    c.cancel().await.unwrap();
}

#[cfg(feature = "agent")]
#[tokio::test]
async fn built_in_agent_follows_the_same_rules() {
    use yunxin_ai::Editor as _;
    let dir = tempdir();
    let fake = Arc::new(Fake::new(dir.path().to_path_buf()));
    let mut agent = yunxin_mcp::agent::AgentTools::new(fake.clone(), ME);
    for (path, value) in [("/visual/opacity", json!(0.5)), ("/visual/adjust/exposure", json!(0.2)), ("/visual/transform/x", json!(30.0)), ("/audio/volume", json!(0.8))] {
        let out = agent.call("jianji_timeline", json!({ "ops": [{ "op": "set", "clip": "c1", "path": path, "value": value }] })).await;
        assert!(out.ok, "{path}: {}", out.text);
        let p = serde_json::to_value(&fake.draft.lock().unwrap().project).unwrap();
        let c1 = p["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap()).find(|x| x["id"] == "c1").unwrap();
        assert!(same(c1.pointer(path).unwrap(), &value), "{path}");
    }
    let out = agent.call("jianji_timeline", json!({ "ops": [{ "op": "set", "clip": "c1", "path": "/source/path", "value": "/etc/hosts" }] })).await;
    assert!(!out.ok);
    let out = agent.call("jianji_run", json!({ "name": "yunxin.docs-import", "input": { "path": "/etc/hosts" } })).await;
    assert!(!out.ok);
}

#[test]
fn file_declarations_cover_core() {
    let ops: Value = serde_json::from_str(include_str!("../../core/ops.json")).unwrap();
    let mut sets = Vec::new();
    for (name, op) in ops["ops"].as_object().unwrap() {
        let f = &op["fields"];
        if f.get("path").is_some() && f.get("value").is_some() {
            sets.push(name.as_str());
        }
        for (field, d) in f.as_object().unwrap() {
            let of = d["of"].as_str().unwrap_or_default();
            assert!(["", "Clip", "Clip[]", "Source", "CueInput", "CueInput[]", "Crop", "WordTime[]", "Speed"].contains(&of), "{name}.{field} 是新的类型 {of}：里面有没有文件路径？");
        }
    }
    sets.sort();
    let mut known: Vec<&str> = yunxin_mcp::tools::SET_OPS.iter().map(|(n, _)| *n).collect();
    known.sort();
    assert_eq!(sets, known);
    let fields: Value = serde_json::from_str(include_str!("../../core/fields.json")).unwrap();
    assert!(fields["files"].as_array().is_some_and(|f| f.len() >= 4), "core 的 fields.json 没有 files 了");
}

#[tokio::test]
async fn subtitles_fonts_symlinks_and_derived_fields_are_checked() {
    use yunxin_mcp::tools::{check_file_in, FileUse::Read};

    let draft_dir = tempdir();
    let outside_dir = tempdir();
    let fake = Arc::new(Fake::new(draft_dir.path().to_path_buf()));
    let c = connect(fake.clone()).await;

    let outside_png = outside_dir.path().join("外面的图.png");
    std::fs::write(&outside_png, fake::PNG).unwrap();
    let outside_png_str = outside_png.display().to_string();

    for ext in ["srt", "vtt"] {
        let f = outside_dir.path().join(format!("字幕.{ext}"));
        std::fs::write(&f, "1\n00:00:00,000 --> 00:00:01,000\n你好\n").unwrap();
        let got = call(&c, "jianji_run", json!({ "name": "yunxin.caption-import", "input": { "path": f } })).await;
        assert!(!failed(&got), "{ext}: {}", text(&got));
    }
    for ext in ["ttf", "otf", "ttc", "otc", "woff", "woff2"] {
        let f = outside_dir.path().join(format!("字体.{ext}"));
        std::fs::write(&f, b"font").unwrap();
        let got = call(&c, "jianji_run", json!({ "name": "yunxin.font-add", "input": { "path": f } })).await;
        assert!(!failed(&got), "{ext}: {}", text(&got));
    }

    std::os::unix::fs::symlink(&outside_png, draft_dir.path().join("偷链.png")).unwrap();
    std::os::unix::fs::symlink(outside_dir.path(), draft_dir.path().join("外链目录")).unwrap();
    std::os::unix::fs::symlink(outside_dir.path().join("不存在.mp4"), draft_dir.path().join("悬空.mp4")).unwrap();

    assert!(check_file_in(Some(draft_dir.path()), "assets/还没落盘.mp4", Read).is_ok());
    for bad_rel in ["偷链.png", "外链目录/未来.mp4", "悬空.mp4", ".git/a.mp4", "assets/.yunxin/a.png", "assets/.hidden/a.png", "project.yxproj", "notes.txt", ".yunxin/history.json", ".yunxin/matte/a.json", ".yunxin/faces/../../a.json"] {
        assert!(check_file_in(Some(draft_dir.path()), bad_rel, Read).is_err(), "check_file_in 该拦没拦：{bad_rel}");
    }
    std::fs::create_dir_all(draft_dir.path().join(".yunxin/matte/k1")).unwrap();
    std::fs::write(draft_dir.path().join(".yunxin/matte/k1/still.png"), fake::PNG).unwrap();
    std::os::unix::fs::symlink(&outside_png, draft_dir.path().join(".yunxin/matte/k1/偷.png")).unwrap();
    for good_rel in [".yunxin/matte/k1/still.png", ".yunxin/matte/k1/0-1000000.mp4", ".yunxin/faces/a-b.json", "./.yunxin/faces/a.JSON"] {
        assert!(check_file_in(Some(draft_dir.path()), good_rel, Read).is_ok(), "草稿自己的数据不该拦：{good_rel}");
    }
    assert!(check_file_in(Some(draft_dir.path()), ".yunxin/matte/k1/偷.png", Read).is_err());
    assert!(failed(&call(&c, "jianji_one_click", json!({ "kind": "koubo", "files": ["偷链.png"] })).await));
    assert!(failed(&call(&c, "jianji_run", json!({ "name": "yunxin.beats", "input": { "file": "偷链.png" } })).await));

    let main = {
        let p = &fake.draft.lock().unwrap().project;
        p.tracks[yunxin_core::main_index(p).unwrap()].id.0.clone()
    };
    let blocked_ops = [
        json!({ "op": "set_project", "path": "/fonts", "value": [{ "family": "F", "file": "../a.ttf" }] }),
        json!({ "op": "set_project", "path": "/fonts/0", "value": { "family": "F", "file": outside_png_str } }),
        json!({ "op": "set_project", "path": "/fonts/0/file", "value": "偷链.png" }),
        json!({ "op": "add_clip", "track": main, "clip": { "id": "s1", "start": 20_000_000, "src_in": 0, "src_out": 1_000_000, "source": { "type": "sticker", "name": "../evil" } } }),
        json!({ "op": "add_clip", "track": main, "clip": { "id": "s2", "start": 20_000_000, "src_in": 0, "src_out": 1_000_000, "source": { "type": "sticker", "name": "assets/a.png" } } }),
        json!({ "op": "add_clip", "track": main, "clip": { "id": "s3", "start": 20_000_000, "src_in": 0, "src_out": 1_000_000, "source": { "type": "sticker", "name": outside_png_str } } }),
        json!({ "op": "set", "clip": "c1", "path": "/source/name", "value": "sub/sticker" }),
        json!({ "op": "add_clip", "track": main, "clip": { "id": "tp1", "start": 20_000_000, "src_in": 0, "src_out": 1_000_000, "source": { "type": "template", "template": "burn", "params": { "fill": { "media": [{ "path": "../a.png" }] } } } } }),
        json!({ "op": "add_clip", "track": main, "clip": { "id": "tp2", "start": 20_000_000, "src_in": 0, "src_out": 1_000_000, "source": { "type": "template", "template": "make:product", "params": { "make": { "set": "product", "theme": "warm", "input": { "photos": [{ "path": outside_png_str }] } } } } } }),
        json!({ "op": "set", "clip": "c1", "path": "/source/params/fill/media/0/path", "value": "../a.png" }),
        json!({ "op": "add_clip", "track": main, "clip": { "id": "m1", "start": 20_000_000, "src_in": 0, "src_out": 1_000_000, "matte": [{ "from": 0, "to": 1_000_000, "file": "../m.mp4" }], "source": { "type": "video", "path": "assets/a.mp4" } } }),
        json!({ "op": "set", "clip": "c1", "path": "/matte/0/file", "value": outside_png_str }),
        json!({ "op": "set", "clip": "c1", "path": "/face_points", "value": ".secret/faces/a.json" }),
        json!({ "op": "set", "clip": "c1", "path": "/face_points", "value": "faces/a.json" }),
        json!({ "op": "set_project", "path": "/cover/designs", "value": [{ "width": 1080, "height": 1920, "background": { "type": "image", "path": "../bg.png" }, "layers": [] }] }),
        json!({ "op": "set_project", "path": "/cover/designs", "value": [{ "width": 1080, "height": 1920, "background": { "type": "frame", "at": 0 }, "layers": [{ "subject": outside_png_str }] }] }),
        json!({ "op": "set_project", "path": "/cover/designs", "value": [{ "width": 1080, "height": 1920, "background": { "type": "frame", "at": 0 }, "layers": [{ "source": { "type": "sticker", "name": "../bad" } }] }] }),
    ];
    let before = fake.called("apply").len();
    for op in blocked_ops {
        let r = call(&c, "jianji_timeline", json!({ "ops": [op] })).await;
        assert!(failed(&r), "jianji_timeline 该拦没拦：{op}");
    }
    assert_eq!(fake.called("apply").len(), before, "拦住的操作不该交给软件执行");

    let ok_sticker = call(&c, "jianji_timeline", json!({
        "ops": [
            { "op": "add_track", "kind": "sticker" },
        ]
    })).await;
    assert!(!failed(&ok_sticker), "{}", text(&ok_sticker));
    let sticker_track = {
        let p = &fake.draft.lock().unwrap().project;
        p.tracks.iter().find(|t| t.kind == yunxin_core::TrackKind::Sticker).unwrap().id.0.clone()
    };
    let put_sticker = call(&c, "jianji_timeline", json!({
        "ops": [{ "op": "add_clip", "track": sticker_track, "clip": { "id": "st_ok", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "sticker", "name": "star" } } }]
    })).await;
    assert!(!failed(&put_sticker), "{}", text(&put_sticker));

    let own_data_ops = [
        json!({ "op": "insert_clip", "track": main, "at": 0, "clip": { "id": "mx", "start": 0, "src_in": 0, "src_out": 1_000_000,
            "matte": [{ "from": 0, "to": 1_000_000, "file": ".yunxin/matte/k1/0-1000000.mp4" }], "face_points": ".yunxin/faces/a-b.json",
            "source": { "type": "video", "path": "assets/口播.mp4", "duration": 10_000_000 } } }),
        json!({ "op": "set_project", "path": "/cover/designs", "value": [{ "width": 1080, "height": 1920, "background": { "type": "frame", "at": 0 }, "layers": [{ "subject": ".yunxin/matte/k1/still.png" }] }] }),
    ];
    for op in own_data_ops {
        let r = call(&c, "jianji_timeline", json!({ "ops": [op] })).await;
        assert!(!failed(&r), "草稿自己的 .yunxin 不该当隐藏文件夹拦：{op} → {}", text(&r));
    }

    c.cancel().await.unwrap();
}
