
use serde_json::json;
use yunxin_core::*;

fn op(v: serde_json::Value) -> Op {
    serde_json::from_value(v).unwrap()
}

#[test]
fn legacy_filter_checked_and_carried() {
    let mut ed = Editor::new(Project::new(1080, 1920, Fps::new(30, 1)));
    ed.apply(&[op(json!({"op": "add_clip", "track": "t1", "clip": {"id": "c1", "start": 0, "src_in": 0, "src_out": 2_000_000, "source": {"type": "image", "path": "a.png"}}}))], "放图").unwrap();
    let set = |v: serde_json::Value| op(json!({"op": "set", "clip": "c1", "path": "/visual/legacy_filter", "value": v}));
    assert!(ed.apply(&[set(json!([["blur", 2.0]]))], "坏").unwrap_err().message.contains("不认得「blur」"));
    assert!(ed.apply(&[set(json!([["contrast", -1.0]]))], "坏").is_err());
    let chain = json!([["brightness", 1.2], ["contrast", 1.5], ["hue-rotate", -30.0], ["sepia", 0.4]]);
    ed.apply(&[set(chain.clone())], "旧版滤镜").unwrap();
    let want: Vec<(String, f64)> = serde_json::from_value(chain).unwrap();
    ed.apply(&[op(json!({"op": "split", "clip": "c1", "at": 1_000_000}))], "切").unwrap();
    assert!(ed.project.tracks[0].clips.len() == 2 && ed.project.tracks[0].clips.iter().all(|c| c.visual.legacy_filter == want));
    ed.apply(&[op(json!({"op": "duplicate", "clips": ["c1"]}))], "复制").unwrap();
    let copy = ed.project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id.0 != "c1" && c.start >= 2_000_000).cloned().expect("复制出来的");
    assert_eq!(copy.visual.legacy_filter, want);
    ed.apply(&[op(json!({"op": "paste", "track": "t1", "at": 9_000_000, "clips": [copy]}))], "粘贴").unwrap();
    assert!(ed.project.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.visual.legacy_filter == want).count() >= 4);
    assert!(ed.apply(&[set(json!(null))], "去掉").is_err());
    ed.apply(&[set(json!([]))], "去掉").unwrap();
    let c1 = ed.project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id.0 == "c1").unwrap();
    assert!(c1.visual.legacy_filter.is_empty() && !serde_json::to_string(c1).unwrap().contains("legacy_filter"));
}
