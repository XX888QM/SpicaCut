
mod fake;

use fake::{tempdir, Fake, SECRET};
use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use yunxin_mcp::{server::Server, tools::Tools, Edition, Editor};

const ME: Edition = Edition { customer: false };

async fn connect(editor: Arc<dyn Editor>, wait: Duration) -> RunningService<RoleClient, ()> {
    let (s, c) = tokio::io::duplex(1 << 20);
    let tools = Tools::with_wait(editor, ME, wait);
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

fn setup() -> (tempfile::TempDir, Arc<Fake>) {
    let dir = tempdir();
    let fake = Arc::new(Fake::new(dir.path().to_path_buf()));
    (dir, fake)
}

#[tokio::test]
async fn handshake_lists_16_chinese_tools() {
    let (_d, fake) = setup();
    let c = connect(fake, Duration::from_secs(5)).await;
    let info = c.peer_info().unwrap();
    assert_eq!(info.server_info.as_ref().unwrap().name, "yunxin-jianji");
    assert!(info.instructions.as_ref().unwrap().contains("不懂技术的老板"));
    let tools = c.list_all_tools().await.unwrap();
    let names: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
    assert_eq!(names, ["jianji_projects", "jianji_open", "jianji_brief", "jianji_one_click", "jianji_timeline", "jianji_transcript", "jianji_cut_talk", "jianji_captions", "jianji_music", "jianji_voice", "jianji_look", "jianji_undo", "jianji_export", "jianji_job", "jianji_actions", "jianji_run"]);
    assert!(tools.iter().all(|t| t.title.is_some() && t.annotations.is_some()));
    let bad = c.call_tool(CallToolRequestParams::new("jianji_nope")).await;
    assert!(bad.is_err());
    c.cancel().await.unwrap();
}

#[tokio::test]
async fn projects_brief_timeline_undo_with_core_ops() {
    let (_d, fake) = setup();
    let c = connect(fake.clone(), Duration::from_secs(5)).await;
    let r = call(&c, "jianji_projects", json!({})).await;
    assert!(text(&r).starts_with("测试工程（最近打开的）"), "{}", text(&r));
    let r = call(&c, "jianji_brief", json!({ "project": "测试" })).await;
    assert!(text(&r).starts_with("【测试工程】"));
    assert!(text(&r).contains("c1"), "{}", text(&r));
    let r = call(&c, "jianji_timeline", json!({ "ops": [{ "op": "split", "clip": "c1", "at": 3_000_000 }] })).await;
    assert!(!failed(&r), "{}", text(&r));
    assert_eq!(fake.draft.lock().unwrap().project.tracks.iter().map(|t| t.clips.len()).sum::<usize>(), 2);
    assert_eq!(fake.called("apply").last().unwrap(), &json!([]));
    let r = call(&c, "jianji_timeline", json!({ "ops": [{ "op": "split", "clip": "c1", "at": 1_000_000 }], "notes": [" 重说 "] })).await;
    assert!(!failed(&r), "{}", text(&r));
    assert_eq!(fake.called("apply").last().unwrap(), &json!(["重说"]));
    let r = call(&c, "jianji_timeline", json!({ "ops": [{ "op": "split", "clip": "c1", "at": 500_000 }], "notes": ["口误", "多了"] })).await;
    assert!(failed(&r) && text(&r).contains("一样多"), "{}", text(&r));
    call(&c, "jianji_undo", json!({})).await;
    let r = call(&c, "jianji_timeline", json!({ "ops": [{ "op": "split", "clip": "c1" }] })).await;
    assert!(failed(&r) && text(&r).contains("第 1 步"), "{}", text(&r));
    let r = call(&c, "jianji_timeline", json!({ "ops": [{ "op": "patch" }] })).await;
    assert!(failed(&r) && text(&r).contains("patch"));
    let r = call(&c, "jianji_timeline", json!({ "ops": [{ "op": "replace_source", "clip": "c1", "source": { "type": "video", "path": "../../etc/passwd" } }] })).await;
    assert!(failed(&r) && text(&r).contains("出了草稿"), "{}", text(&r));
    let r = call(&c, "jianji_undo", json!({})).await;
    assert!(text(&r).contains("撤掉了"), "{}", text(&r));
    assert_eq!(fake.draft.lock().unwrap().project.tracks.iter().map(|t| t.clips.len()).sum::<usize>(), 1);
    let r = call(&c, "jianji_brief", json!({ "project": "没有的" })).await;
    assert!(failed(&r) && text(&r).contains("现有的：测试工程、旧工程"), "{}", text(&r));
    c.cancel().await.unwrap();
}

#[tokio::test]
async fn open_imports_only_named_media() {
    let (d, fake) = setup();
    let c = connect(fake.clone(), Duration::from_secs(5)).await;
    let video = d.path().join("口播.mp4");
    std::fs::write(&video, b"x").unwrap();
    let r = call(&c, "jianji_open", json!({ "new_name": "验收", "files": [video] })).await;
    assert!(text(&r).contains("新建好了") && text(&r).contains("assets/口播.mp4"), "{}", text(&r));
    assert_eq!(fake.called("open"), [json!("p2")]);
    let doc = d.path().join("密码.txt");
    std::fs::write(&doc, b"x").unwrap();
    let hidden = d.path().join(".secret");
    std::fs::create_dir(&hidden).unwrap();
    std::fs::write(hidden.join("a.mp4"), b"x").unwrap();
    for (f, why) in [(doc.display().to_string(), "只能放"), (hidden.join("a.mp4").display().to_string(), "隐藏"), ("口播.mp4".into(), "完整路径"), ("/no/such.mp4".into(), "找不到")] {
        let r = call(&c, "jianji_open", json!({ "files": [f] })).await;
        assert!(failed(&r) && text(&r).contains(why), "{f}: {}", text(&r));
    }
    assert_eq!(fake.called("import").len(), 1);
    c.cancel().await.unwrap();
}

#[tokio::test]
async fn look_returns_png() {
    let (_d, fake) = setup();
    let c = connect(fake.clone(), Duration::from_secs(5)).await;
    let r = call(&c, "jianji_look", json!({ "times": [1, 2.5] })).await;
    let images: Vec<_> = r.content.iter().filter_map(|c| c.as_image()).collect();
    assert_eq!(images.len(), 2);
    assert_eq!(images[0].mime_type, "image/png");
    assert_eq!(images[0].data, fake::base64_png());
    let r = call(&c, "jianji_look", json!({ "from": 2, "to": 7 })).await;
    assert!(!failed(&r));
    assert_eq!(fake.called("frames").last().unwrap(), &json!([2.0, 3.0, 4.0, 5.0, 6.0, 7.0]));
    assert_eq!(r.content.iter().filter_map(|c| c.as_image()).count(), 6);
    assert!(text(&r).contains("6 张") && text(&r).contains("2、3、4、5、6、7"));
    let r = call(&c, "jianji_look", json!({ "times": (0..20).map(|i| i as f64 / 3.).collect::<Vec<_>>() })).await;
    assert_eq!(r.content.iter().filter_map(|c| c.as_image()).count(), 20);
    assert!(text(&r).contains("20 张"));
    let r = call(&c, "jianji_look", json!({})).await;
    assert_eq!(r.content.iter().filter_map(|c| c.as_image()).count(), 1);
    assert!(text(&r).contains("4 列 3 行"));
    for args in [json!({ "times": [-1] }), json!({ "times": vec![0; 21] }), json!({ "times": "1" }), json!({ "from": -1 }), json!({ "to": 0 }), json!({ "from": 1, "times": [1] })] {
        assert!(failed(&call(&c, "jianji_look", args).await));
    }
    assert_eq!(fake.called("frames").len(), 4);
    c.cancel().await.unwrap();
}

#[tokio::test]
async fn missing_selected_draft_never_falls_back_to_another_project() {
    let (_d, fake) = setup();
    let c = connect(fake.clone(), Duration::from_secs(5)).await;
    assert!(!failed(&call(&c, "jianji_open", json!({ "new_name": "已移走" })).await));
    let r = call(&c, "jianji_timeline", json!({ "ops": [{ "op": "split", "clip": "c1", "at": 1_000_000 }] })).await;
    assert!(failed(&r) && text(&r).contains("上次选中的草稿不在了"));
    assert!(fake.called("apply").is_empty());
    assert!(failed(&call(&c, "jianji_look", json!({})).await));
    assert!(!failed(&call(&c, "jianji_brief", json!({ "project": "p1" })).await));
    assert!(!failed(&call(&c, "jianji_look", json!({})).await));
    c.cancel().await.unwrap();
}

#[tokio::test]
async fn spend_and_send_need_confirmation() {
    let (_d, fake) = setup();
    let c = connect(fake.clone(), Duration::from_secs(5)).await;
    let list = text(&call(&c, "jianji_actions", json!({})).await);
    assert!(list.contains("yunxin.pic-mask  打码（会改片子）") && list.contains("要花钱") && list.contains("往外发"), "{list}");
    assert!(!list.contains("auto-save") && !list.contains("talk-listen"), "{list}");
    for name in ["yunxin.share", "ai-image"] {
        let r = call(&c, "jianji_run", json!({ "name": name })).await;
        assert!(failed(&r) && text(&r).contains("_confirmed"), "{}", text(&r));
    }
    let duck = call(&c, "jianji_run", json!({ "name": "yunxin.duck", "input": {} })).await;
    assert!(failed(&duck) && text(&duck).contains("没找到人声"));
    assert_eq!(fake.called("yunxin.duck").len(), 1);
    assert!(fake.called("yunxin.share").is_empty());
    let r = call(&c, "jianji_run", json!({ "name": "yunxin.share", "_confirmed": true })).await;
    assert!(!failed(&r));
    assert_eq!(fake.called("yunxin.share")[0]["confirmed"], json!(true));
    assert!(failed(&call(&c, "jianji_run", json!({ "name": "yunxin.auto-save" })).await));
    let r = call(&c, "jianji_run", json!({ "name": "pic-mask", "input": { "note": "/a/b/c" } })).await;
    assert!(!failed(&r), "{}", text(&r));
    let r = call(&c, "jianji_run", json!({ "name": "pic-mask" })).await;
    assert_eq!(r.content.iter().filter(|c| c.as_image().is_some()).count(), 1);
    c.cancel().await.unwrap();
}

#[tokio::test]
async fn talk_captions_music_voice_one_click() {
    let (_d, fake) = setup();
    let c = connect(fake.clone(), Duration::from_secs(5)).await;
    assert!(text(&call(&c, "jianji_transcript", json!({})).await).contains("呃 今天说说租车"));
    let r = call(&c, "jianji_cut_talk", json!({ "cuts": [{ "line": 2, "kind": "filler", "quote": "呃" }], "pause_to": 0.7 })).await;
    assert!(text(&r).contains("只是标了"));
    assert_eq!(fake.called("yunxin.talk-mark")[0]["input"]["pauseTo"], json!(0.7));
    assert!(fake.called("yunxin.talk-cut").is_empty());
    call(&c, "jianji_cut_talk", json!({ "apply": true })).await;
    assert_eq!(fake.called("yunxin.talk-cut").len(), 1);
    let r = call(&c, "jianji_captions", json!({ "fix": [{ "wrong": "星合", "right": "星河" }] })).await;
    assert!(text(&r).contains("「星合」改成「星河」，2 处"), "{}", text(&r));
    assert_eq!(fake.called("yunxin.talk-fix")[1]["input"]["text"], json!("星河租车很便宜"));
    let r = call(&c, "jianji_music", json!({ "kind": "promo" })).await;
    assert!(text(&r).contains("没自动变小：没找到人声"), "{}", text(&r));
    call(&c, "jianji_voice", json!({ "text": "你好", "at": 3 })).await;
    assert_eq!(fake.called("yunxin.make-voice")[0]["input"], json!({ "text": "你好", "at": 3 }));
    let r = call(&c, "jianji_one_click", json!({ "kind": "koubo" })).await;
    assert!(text(&r).contains("这一步要你来想") && text(&r).contains("answer"), "{}", text(&r));
    let r = call(&c, "jianji_one_click", json!({ "answer": "{\"cuts\":[]}" })).await;
    assert!(text(&r).contains("一键成片做好了"));
    let r = call(&c, "jianji_one_click", json!({ "kind": "koubo", "files": ["../x.mp4"] })).await;
    assert!(failed(&r) && text(&r).contains("完整路径"));
    c.cancel().await.unwrap();
}

#[tokio::test]
async fn slow_work_answers_with_a_job_id_and_secrets_are_scrubbed() {
    let dir = tempdir();
    let mut fake = Fake::new(dir.path().to_path_buf());
    fake.slow = Duration::from_millis(600);
    let c = connect(Arc::new(fake), Duration::from_millis(150)).await;
    let r = call(&c, "jianji_export", json!({})).await;
    let t = text(&r);
    assert!(!failed(&r) && t.starts_with("还在做：导出成片（画到第 1 帧）") && t.contains("id 是 j1"), "{t}");
    let mut done = String::new();
    for _ in 0..20 {
        done = text(&call(&c, "jianji_job", json!({ "id": "j1" })).await);
        if !done.starts_with("还在做") {
            break;
        }
    }
    assert!(done.contains("导出好了：") && done.contains("成片.mp4（2.0 MB）"), "{done}");
    assert!(!done.contains(SECRET) && done.contains("✗ 用了 *** 的配音"), "{done}");
    assert!(failed(&call(&c, "jianji_job", json!({ "id": "j99" })).await));
    let r = call(&c, "jianji_export", json!({ "from": 5, "to": 2 })).await;
    assert!(failed(&r) && text(&r).contains("to 比 from 大"));
    c.cancel().await.unwrap();
}

#[tokio::test]
async fn editor_gate_rejects_requests() {
    let dir = tempdir();
    let mut fake = Fake::new(dir.path().to_path_buf());
    fake.locked = true;
    let c = connect(Arc::new(fake), Duration::from_secs(5)).await;
    let r = call(&c, "jianji_projects", json!({})).await;
    assert!(failed(&r) && text(&r).contains("编辑器已拒绝访问"));
    c.cancel().await.unwrap();
}

#[test]
fn clean_hides_keys() {
    use yunxin_mcp::tools::clean;
    assert_eq!(clean("https://a.cn/x?key=abc&b=1 和 &key=zz", &[]), "https://a.cn/x?key=***&b=1 和 &key=***");
    assert_eq!(clean("monkey=1 钥匙 abcdefgh", &["abcdefgh".into(), "short".into()]), "monkey=1 钥匙 ***");
}

#[test]
fn check_file_by_declared_use() {
    use yunxin_mcp::tools::{check_file, FileUse::*};
    let d = tempdir();
    let png = d.path().join("图.png");
    std::fs::write(&png, b"x").unwrap();
    for ok in ["assets/a.mp4", "look.cube", "", "子/目录/a.png"] {
        assert!(check_file(ok, Read).is_ok(), "{ok}");
    }
    assert!(check_file(png.to_str().unwrap(), Read).is_ok());
    for bad in ["/etc/hosts", "~/a.mp4", "file:///a.mp4", "C:\\a.mp4", "\\\\srv\\a.mp4", "assets/../../a.mp4", "/no/such.mp4"] {
        assert!(check_file(bad, Read).is_err(), "{bad}");
    }
    assert!(check_file("导出/a.xml", Write).is_err() && check_file(png.to_str().unwrap(), Write).is_err());
}

#[cfg(feature = "agent")]
#[tokio::test]
async fn built_in_agent_gets_the_same_tools() {
    use yunxin_ai::Editor as _;
    let (_d, fake) = setup();
    let mut agent = yunxin_mcp::agent::AgentTools::new(fake.clone(), ME);
    let names: Vec<_> = agent.tools().into_iter().map(|t| t.name).collect();
    assert_eq!(names, yunxin_mcp::tools::tool_list().into_iter().map(|t| t.name.to_string()).collect::<Vec<_>>());
    let out = agent.call("jianji_timeline", json!({ "ops": [{ "op": "split", "clip": "c1", "at": 1_000_000 }] })).await;
    assert!(out.ok, "{}", out.text);
    let out = agent.call("jianji_run", json!({ "name": "yunxin.share" })).await;
    assert!(!out.ok && out.text.contains("_confirmed"));
    let out = agent.call("jianji_look", json!({ "from": 0.0, "to": 1.0 })).await;
    assert_eq!(out.previews, vec![fake::base64_png(); 6]);
    assert_eq!(out.data["images"], 6);
    assert!(!serde_json::to_string(&out).unwrap().contains(&fake::base64_png()));
    let out = agent.call("jianji_run", json!({ "name": "pic-frame", "input": { "at": 3.0 } })).await;
    assert!(out.previews.is_empty());
    let mut bound = yunxin_mcp::agent::AgentTools::bound(fake, ME, "p1", || None);
    let out = bound.call("jianji_look", json!({ "project": "p0", "_confirmed": true })).await;
    assert!(!out.ok && out.previews.is_empty());
}

#[cfg(feature = "agent")]
#[tokio::test]
async fn bound_tools_never_open_or_mutate_a_different_draft() {
    use yunxin_ai::Editor as _;
    let (_d, fake) = setup();
    let mut bound = yunxin_mcp::agent::AgentTools::bound(fake.clone(), ME, "p1", || None);
    let listed = bound.call("jianji_projects", json!({})).await;
    assert!(listed.ok && listed.text.contains("p1") && !listed.text.contains("p0") && !listed.text.contains("旧工程"));
    assert!(!bound.tools().iter().any(|spec| spec.parameters.to_string().contains("new_name")));
    for tool in bound.tools().iter().filter(|spec| spec.parameters["properties"].get("project").is_some()) {
        for target in [json!("p0"), json!("旧工程"), json!("测试工程"), json!(null)] {
            let out = bound.call(&tool.name, json!({ "project":target, "_confirmed":true })).await;
            assert!(!out.ok && out.text.contains("本次对话只可操作"), "{}: {}", tool.name, out.text);
            assert!(!out.text.contains("旧工程"));
        }
    }
    assert!(!bound.call("jianji_open", json!({"new_name":"新工程"})).await.ok);
    assert!(bound.call("jianji_open", json!({"project":"p1"})).await.ok);
    assert!(fake.called("open").is_empty() && fake.called("create").is_empty() && fake.called("apply").is_empty());
    let mut missing = yunxin_mcp::agent::AgentTools::bound(fake.clone(), ME, "p9", move || fake.projects().ok()?.pop());
    assert!(!missing.call("jianji_projects", json!({})).await.ok);
    assert!(!missing.call("jianji_brief", json!({})).await.ok);
}

#[test]
fn timeline_tool_covers_every_core_op() {
    let ops = yunxin_mcp::tools::op_names();
    assert!(ops.len() > 20 && ops.contains(&"cut_range".to_string()) && ops.contains(&"split".to_string()), "{ops:?}");
    assert!(!ops.contains(&"patch".to_string()));
    let tool = yunxin_mcp::tools::tool_list().into_iter().find(|t| t.name == "jianji_timeline").unwrap();
    let schema = serde_json::to_value(&*tool.input_schema).unwrap();
    assert_eq!(schema["properties"]["ops"]["items"]["properties"]["op"]["enum"], json!(ops));
    let desc = tool.description.unwrap();
    for op in &ops {
        assert!(desc.contains(&format!("{op} {{")), "jianji_timeline 的说明里没写 {op}，照 core 的 ops.rs 补上");
    }
}

#[tokio::test]
async fn cut_range_trims_the_whole_film() {
    let (_d, fake) = setup();
    let c = connect(fake.clone(), Duration::from_secs(5)).await;
    let r = call(&c, "jianji_timeline", json!({ "ops": [{ "op": "cut_range", "start": 2_000_000, "end": 4_000_000 }], "notes": ["口误"] })).await;
    assert!(!failed(&r), "{}", text(&r));
    assert_eq!(yunxin_core::duration(&fake.draft.lock().unwrap().project), 8_000_000);
    c.cancel().await.unwrap();
}

#[test]
fn actions_tool_names_only_real_features() {
    let (_d, fake) = setup();
    let tools = yunxin_mcp::tools::Tools::new(fake, ME);
    let desc = tools.list().into_iter().find(|t| t.name == "jianji_actions").unwrap().description.unwrap();
    for t in ["打码", "发抖音", "AI 生图", "听口播"] {
        assert!(desc.contains(t), "{desc}");
    }
    for t in ["内部", "分屏", "调色风格", "氛围特效", "卡点"] {
        assert!(!desc.contains(t), "{desc}");
    }
    let plain = yunxin_mcp::tools::tool_list().into_iter().find(|t| t.name == "jianji_actions").unwrap().description.unwrap();
    assert!(!plain.contains("分屏") && !plain.contains("打码"), "{plain}");
}

#[test]
fn every_op_named_in_descriptions_exists() {
    let ops = yunxin_mcp::tools::op_names();
    let word = |s: &str| s.chars().take_while(|c| c.is_ascii_lowercase() || *c == '_').collect::<String>();
    let mut seen = 0;
    for t in yunxin_mcp::tools::tool_list() {
        let desc = t.description.unwrap_or_default().to_string();
        for (i, _) in desc.match_indices("jianji_timeline 的 ") {
            let w = word(&desc[i + "jianji_timeline 的 ".len()..]);
            assert!(ops.contains(&w), "{} 的说明里提到的操作 {w} core 里没有", t.name);
            seen += 1;
        }
        for (i, _) in desc.match_indices(" {") {
            let before = &desc[..i];
            let start = before.rfind(|c: char| !(c.is_ascii_lowercase() || c == '_')).map_or(0, |k| k + before[k..].chars().next().unwrap().len_utf8());
            let w = &before[start..];
            if !w.is_empty() && w.contains('_') || ops.iter().any(|o| o == w) {
                assert!(ops.iter().any(|o| o == w), "{} 的说明里提到的操作 {w} core 里没有", t.name);
                seen += 1;
            }
        }
    }
    assert!(seen > 20, "一个都没查到，查法坏了");
}

#[tokio::test]
async fn actions_list_duck_and_pic_frame_returns_a_picture() {
    let (_d, fake) = setup();
    let c = connect(fake.clone(), Duration::from_secs(5)).await;
    let list = text(&call(&c, "jianji_actions", json!({})).await);
    for id in ["yunxin.duck", "yunxin.pic-frame", "yunxin.beats"] {
        assert!(list.lines().any(|l| l.starts_with(&format!("{id}  "))), "jianji_actions 没列 {id}：{list}");
    }
    let r = call(&c, "jianji_run", json!({ "name": "pic-frame", "input": { "at": 3.0 } })).await;
    assert!(!failed(&r), "{}", text(&r));
    let images: Vec<_> = r.content.iter().filter_map(|c| c.as_image()).collect();
    assert_eq!((images.len(), images[0].mime_type.as_str()), (1, "image/jpeg"));
    assert!(text(&r).contains("素材第 2.5 秒"), "{}", text(&r));
    assert_eq!(fake.called("yunxin.pic-frame")[0]["input"], json!({ "at": 3.0 }));
    let one = |id: &str| yunxin_mcp::Editor::actions(&*fake).unwrap().into_iter().find(|a| a.id == id).unwrap().input;
    assert_eq!(one("yunxin.pic-frame")["required"], json!(["at"]));
    let beats = one("yunxin.beats");
    assert_eq!((beats["properties"]["file"]["x-file"].as_str(), beats["properties"]["whole"]["type"].as_str()), (Some("read"), Some("boolean")), "{beats}");
    let desc = text(&call(&c, "jianji_actions", json!({ "name": "beats" })).await);
    assert!(desc.contains("whole") && desc.contains("file"), "{desc}");
    for input in [json!({ "clips": ["c1"], "whole": true }), json!({ "file": "assets/bgm.wav" })] {
        let read = call(&c, "jianji_run", json!({ "name": "beats", "input": input })).await;
        let answer = text(&read);
        assert!(!failed(&read), "{answer}");
        let data: Value = serde_json::from_str(answer.lines().last().unwrap()).unwrap();
        assert_eq!(data["beats"], json!([0.25, 0.75, 1.25]));
        assert_eq!(data["bpm"], 120);
    }
    c.cancel().await.unwrap();
}

#[test]
fn timeline_tool_lists_every_op_in_ops_json() {
    let manifest: Value = serde_json::from_str(include_str!("../../core/ops.json")).unwrap();
    let internal: Vec<&str> = manifest["internal"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    let ops: Vec<(&String, &Value)> = manifest["ops"].as_object().unwrap().iter().filter(|(k, _)| !internal.contains(&k.as_str())).collect();
    assert!(ops.len() >= 40, "ops.json 只读到 {} 个操作", ops.len());
    let tool = yunxin_mcp::tools::tool_list().into_iter().find(|t| t.name == "jianji_timeline").unwrap();
    let mut names: Vec<String> = ops.iter().map(|(k, _)| k.to_string()).collect();
    let mut schema: Vec<String> = serde_json::from_value(serde_json::to_value(&*tool.input_schema).unwrap()["properties"]["ops"]["items"]["properties"]["op"]["enum"].clone()).unwrap();
    names.sort();
    schema.sort();
    assert_eq!(schema, names, "jianji_timeline 的 op 枚举跟 core/ops.json 不一样");
    let desc = tool.description.unwrap().to_string();
    let mut bad = Vec::new();
    for (op, spec) in ops {
        let at = desc.match_indices(&format!("{op} {{")).map(|(i, _)| i).find(|&i| !desc[..i].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_'));
        let Some(i) = at else {
            bad.push(format!("{op}：说明里没写"));
            continue;
        };
        let inside = &desc[i + op.len() + 2..];
        let inside = &inside[..inside.find('}').unwrap_or(inside.len())];
        let listed: Vec<&str> = inside.split(|c: char| !(c.is_ascii_lowercase() || c == '_')).filter(|w| !w.is_empty()).collect();
        for f in spec["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !listed.contains(&f) {
                bad.push(format!("{op}：必填的 {f} 没写在 {{{inside}}} 里"));
            }
        }
        for w in listed.iter().filter(|w| spec["fields"].get(**w).is_none() && !["true", "false", "start", "end"].contains(w)) {
            if !spec["fields"].as_object().unwrap().values().any(|v| v["of"].is_string()) {
                bad.push(format!("{op}：写的 {w} 在 ops.json 里没有"));
            }
        }
    }
    assert!(bad.is_empty(), "jianji_timeline 的说明（crates/mcp/src/tools.rs）跟 core/ops.json 对不上：\n{}", bad.join("\n"));
}
