
use yunxin_render_fx::anims;

fn num(v: &serde_json::Value) -> f32 {
    match v {
        serde_json::Value::String(s) => s.trim_end_matches('%').parse::<f32>().unwrap() / 100.0,
        v => v.as_f64().unwrap() as f32,
    }
}

fn css(anim: &serde_json::Value, key: &str, pick: impl Fn(&serde_json::Value) -> f32, base: f32, u: f32) -> f32 {
    let e: Vec<f32> = anim["ease"].as_array().unwrap().iter().map(num).collect();
    let ease = yunxin_render_fx::ease::Ease::Bezier(e[0], e[1], e[2], e[3]);
    let mut pts: Vec<(f32, f32)> = anim["keys"].as_array().unwrap().iter().filter(|k| k.get(key).is_some()).map(|k| (num(&k["at"]), pick(&k[key]))).collect();
    if pts.first().is_none_or(|p| p.0 > 0.0) {
        pts.insert(0, (0.0, base));
    }
    if pts.last().is_none_or(|p| p.0 < 1.0) {
        pts.push((1.0, base));
    }
    for w in pts.windows(2) {
        if u <= w[1].0 {
            return w[0].1 + (w[1].1 - w[0].1) * ease.at((u - w[0].0) / (w[1].0 - w[0].0));
        }
    }
    base
}

#[test]
fn every_sticker_animation_plays_through_our_catalog() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../templates/assets/stickers.json");
    let Ok(text) = std::fs::read_to_string(path) else { return eprintln!("没有 {path}，跳过") };
    let list: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
    assert_eq!(list.len(), 20);
    for s in &list {
        let id = s["id"].as_str().unwrap();
        let mut all = vec![&s["enter"]];
        if !s["idle_anim"].is_null() {
            all.push(&s["idle_anim"]);
        }
        for a in all {
            let name = a["name"].as_str().unwrap();
            let ours = anims::find(name).unwrap_or_else(|| panic!("贴纸 {id} 的动画 {name} 我们不认得"));
            assert!(ours.sticker, "{name}");
            assert!((ours.ms as f32 / 1000.0 - num(&a["dur"]["secs"])).abs() < 1e-3, "{name} 时长不一样");
            if name == "draw" {
                continue;
            }
            for i in 0..=20 {
                let u = i as f32 / 20.0;
                let st = ours.motion.at(u);
                let pairs = [
                    (st.opacity, css(a, "opacity", num, 1.0, u)),
                    (st.scale, css(a, "scale", |v| num(&v[0]), 1.0, u)),
                    (st.rotate, css(a, "rotate", num, 0.0, u)),
                    (st.ty, css(a, "translate", |v| num(&v[1]), 0.0, u)),
                ];
                for (mine, theirs) in pairs {
                    assert!((mine - theirs).abs() < 1e-3, "贴纸 {id} 的 {name} 在 {u}：我们 {mine}，数据 {theirs}");
                }
            }
        }
    }
}
