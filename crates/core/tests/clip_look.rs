use serde_json::{json, Value};
use yunxin_core::*;

fn set(key: &str, value: Value) -> Op {
    Op::Set { clip: "c".into(), path: format!("/visual/{key}"), value }
}

#[test]
fn look_edits_are_atomic_and_survive_reload_and_split() {
    let mut p = Project::new(1280, 720, Fps::new(30, 1));
    p.tracks[0].clips.push(Clip::new("c".into(), Source::Image { path: "test.png".into() }, 0, 0, 2_000_000));
    let mut e = Editor::new(p.clone());
    for bad in [
        set("stroke", json!({"color":"#fff","width":-1})),
        set("mask_stroke", json!({"color":"#fff","width":1,"position":"wrong"})),
        set("fade", json!({"size":55})),
        set("inner_shadow", json!({"color":"#000","blur":-1})),
        set("shadow", json!({"color":"bad"})),
        set("fill", json!({"type":"image","path":"other.png"})),
        set("backdrop_blur", json!(-1)),
    ] {
        assert!(e.apply(&[set("fill", json!({"type":"cover"})), bad], "试改").is_err());
        assert_eq!(e.project, p);
    }
    let ops = [
        set("stroke", json!({"color":"#ffffff","width":2,"style":"dashed","position":"center"})),
        set("mask_stroke", json!({"color":"#ff0000","width":5})),
        set("shadow", json!({"color":"#00000073","x":5,"y":8,"blur":24})),
        set("inner_shadow", json!({"color":"#00000066","spread":-1,"blur":12})),
        set("fade", json!({"size":15,"left":true})),
        set("backdrop_blur", json!(12)),
        set("fill", json!({"type":"blur"})),
    ];
    e.apply(&ops, "片段外观").unwrap();
    let saved = Project::from_json(&e.project.to_json()).unwrap();
    assert_eq!(saved, e.project);
    e.undo().unwrap();
    assert_eq!(e.project, p);
    let split: Op = serde_json::from_value(json!({"op":"split","clip":"c","at":1_000_000})).unwrap();
    let halves = apply(&saved, &[split]).unwrap().project;
    assert_eq!(halves.tracks[0].clips.len(), 2);
    assert!(halves.tracks[0].clips.iter().all(|c| c.visual == saved.tracks[0].clips[0].visual));
    let clear: Vec<_> = ["stroke", "mask_stroke", "shadow", "inner_shadow", "fade", "fill"].map(|k| set(k, Value::Null)).into_iter().chain([set("backdrop_blur", json!(0))]).collect();
    assert_eq!(apply(&saved, &clear).unwrap().project, p);
}
