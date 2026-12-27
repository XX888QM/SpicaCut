
use serde_json::json;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/ops.json");

#[test]
fn ops_json_is_current() {
    let now = serde_json::to_string_pretty(&yunxin_core::ops_manifest::manifest()).unwrap() + "\n";
    if std::env::var_os("YUNXIN_WRITE_OPS").is_some() {
        std::fs::write(FILE, &now).unwrap();
    }
    assert!(std::fs::read_to_string(FILE).unwrap_or_default() == now, "ops.json 过期了：cd crates/core && YUNXIN_WRITE_OPS=1 cargo test --test ops_manifest，再跑界面的 recheck.sh");
}

#[test]
fn every_op_has_a_sample() {
    let miss = yunxin_core::ops_manifest::missing_samples();
    assert!(miss.is_empty(), "这些操作在 ops_manifest.rs 的 samples 里没有样子：{miss:?}");
}

#[test]
fn known_ops_have_the_right_truth() {
    let m = yunxin_core::ops_manifest::manifest();
    let op = |n: &str| m["ops"][n].clone();
    assert_eq!(op("split")["required"], json!(["at", "clip"]));
    assert_eq!(op("split")["fields"]["at"]["type"], "integer");
    assert_eq!(op("trim")["fields"]["edge"]["values"], json!(["start", "end"]));
    assert_eq!(op("delete")["required"], json!(["clips"]), "ripple 不给是 false");
    assert_eq!(op("rotate")["fields"]["degrees"]["type"], "number");
    assert_eq!(op("set")["fields"]["value"]["type"], "any");
    assert_eq!(op("set_keyframe")["fields"]["value"]["type"], "number");
    assert_eq!(op("add_clip")["fields"]["clip"]["required"], json!(["source", "src_out", "start"]), "片段要有素材、起点、出点（入点不给是 0）");
    assert!(op("add_track")["fields"]["kind"]["values"].as_array().unwrap().contains(&json!("caption")));
    assert!(m["ops"].get("patch").is_none());
}
