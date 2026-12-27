
use std::collections::BTreeMap;
use yunxin_templates::frame::{frame, Content, Env, Layer};
use yunxin_templates::layout::{Approx, Ctx};
use yunxin_templates::model::{Body, Kind, Node, Template};
use yunxin_templates::*;

fn walk<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
    out.push(n);
    for c in &n.children {
        walk(c, out);
    }
}

fn nodes(t: &Template) -> Vec<&Node> {
    let mut out = vec![];
    for c in &t.clips {
        if let Body::Layer { root } = &c.body {
            walk(root, &mut out);
        }
    }
    out
}

#[test]
fn 数量对得上现版() {
    let ts = templates();
    assert_eq!(ts.len(), 30);
    let mut ids: Vec<&str> = ts.iter().map(|t| t.id.as_str()).collect();
    ids.dedup();
    assert_eq!(ids.len(), 30, "模板编号重了");
    assert_eq!(text_templates().len(), 16);
    assert_eq!(word_arts().len(), 18);
    assert_eq!(stickers().len(), 20);
    assert_eq!(clip_motions().len(), 31);
    for t in &ts {
        assert!(GROUPS.iter().any(|g| g.0 == t.group), "{} 的分组 {} 不认识", t.id, t.group);
    }
    let road = ts.iter().find(|t| t.id == "road").unwrap();
    assert_eq!((road.slots.len(), road.fields.len()), (6, 18));
    assert_eq!(ts.iter().find(|t| t.id == "burn").unwrap().slots.len(), 9);
}

#[test]
fn 存成_json_再读回来一样() {
    for t in templates() {
        let j = serde_json::to_string(&t).unwrap();
        let back: Template = serde_json::from_str(&j).unwrap();
        assert_eq!(back, t, "{} 读回来不一样", t.id);
    }
}

#[test]
fn 字段空位配乐自洽() {
    for t in templates() {
        let ns = nodes(&t);
        let used: Vec<&str> = ns.iter().filter_map(|n| if let Kind::Text { field: Some(f), .. } = &n.kind { Some(f.as_str()) } else { None }).collect();
        for f in &t.fields {
            assert!(used.contains(&f.id.as_str()), "{}：字段 {} 没有图层用", t.id, f.id);
            assert!(!f.default.is_empty() && f.default.chars().count() <= f.max_len, "{}：{} 默认字不对", t.id, f.id);
        }
        for u in &used {
            assert!(t.fields.iter().any(|f| f.id == *u), "{}：图层用了没有的字段 {u}", t.id);
        }
        let media: Vec<usize> = ns.iter().filter_map(|n| if let Kind::Media { slot, .. } = n.kind { Some(slot) } else { None }).collect();
        assert_eq!(media.len(), t.slots.len(), "{}：空位数不对", t.id);
        for i in 0..t.slots.len() {
            assert!(media.contains(&i), "{}：空位 {i} 没有图层", t.id);
        }
        assert_eq!(t.music.license, "CC0-1.0", "{}", t.id);
        assert!(t.cover >= 0.0 && t.cover <= t.beats);
        for s in &t.slots {
            assert!((s.start * 2.0 - (s.start * 2.0).round()).abs() < 1e-3, "{}：{} 没卡在拍子上（第 {} 拍）", t.id, s.label, s.start);
        }
        for c in &t.clips {
            assert!(c.start + c.beats <= t.beats + 1e-3, "{}：{} 超出结尾", t.id, c.name);
        }
    }
}

fn env<'a>(t: &Template, vars: &'a BTreeMap<String, String>) -> Env<'a> {
    Env { ctx: Ctx { stage: (t.stage.w, t.stage.h), measure: &Approx, font: vars["font"].clone() }, vars }
}

fn has_text(l: &Layer) -> bool {
    matches!(&l.content, Content::Text(t) if !t.runs.is_empty()) || l.kids.iter().any(has_text)
}

#[test]
fn 每套每半秒都取得出画面() {
    for t in templates() {
        let inst = t.instantiate(&FillIn::default()).unwrap();
        let env = env(&t, &inst.vars);
        let mut secs = 0.0;
        let mut texts = 0;
        while secs < inst.duration as f64 / 1e6 {
            let at = (secs * 1e6) as i64;
            for c in inst.clips.iter().filter(|c| c.start <= at && at < c.start + c.dur) {
                if let PlacedBody::Layer { root } | PlacedBody::Media { root, .. } = &c.body {
                    let f = frame(root, (at - c.start) as f64 / 1e6, c.dur as f64 / 1e6, &env);
                    assert!(f.w > 0.0 && f.h > 0.0);
                    texts += has_text(&f) as usize;
                }
            }
            secs += 0.5;
        }
        assert!(texts > 0, "{} 一个字都没画出来", t.id);
    }
}

#[test]
fn 套模板换字换图换色() {
    let t = templates().into_iter().find(|t| t.id == "road").unwrap();
    let mut fill = FillIn::default();
    fill.texts.insert("p1.1".into(), "周末去秦岭".into());
    fill.media = vec![MediaIn { path: "a.jpg".into(), video: false, secs: None }, MediaIn { path: "b.mp4".into(), video: true, secs: Some(5.0) }];
    fill.vars.insert("a".into(), "#123456".into());
    let inst = t.instantiate(&fill).unwrap();
    assert_eq!(inst.duration, (t.beats * t.music.beat * 1e6).round() as i64);
    assert_eq!(inst.vars["a"], "#123456");
    assert_eq!(inst.music.as_ref().unwrap().0, "community-music-flying.m4a");
    let mut paths: Vec<(i64, String)> = inst.clips.iter().filter_map(|c| if let PlacedBody::Media { path, .. } = &c.body { Some((c.start, path.clone().unwrap())) } else { None }).collect();
    paths.sort();
    assert_eq!(paths.iter().map(|p| p.1.as_str()).collect::<Vec<_>>(), ["a.jpg", "b.mp4", "a.jpg", "b.mp4", "a.jpg", "b.mp4"]);
    let mut all = vec![];
    for c in &inst.clips {
        if let PlacedBody::Layer { root } = &c.body {
            walk(root, &mut all);
        }
    }
    assert!(all.iter().any(|n| matches!(&n.kind, Kind::Text { text, .. } if text == "周末去秦岭")));
    let mut bad = FillIn::default();
    bad.texts.insert("p9.9".into(), "x".into());
    assert!(t.instantiate(&bad).is_err());
    let mut long = FillIn::default();
    long.texts.insert("p1.1".into(), "字".repeat(60));
    assert!(t.instantiate(&long).unwrap_err().contains("最多"));
}

#[test]
fn 口播包装跟着视频伸缩() {
    let t = templates().into_iter().find(|t| t.id == "talk").unwrap();
    assert!(t.talk);
    let fill = FillIn { media: vec![MediaIn { path: "me.mp4".into(), video: true, secs: Some(60.0) }], ..Default::default() };
    let inst = t.instantiate(&fill).unwrap();
    assert_eq!(inst.duration, 60_000_000);
    let end = inst.clips.iter().map(|c| c.start + c.dur).max().unwrap();
    assert!((end - 60_000_000).abs() < 1000);
}

#[test]
fn 文字模板花字贴纸动画能用() {
    let vars = BTreeMap::new();
    for x in text_templates() {
        let l = x.frame(1.6, 4.0, &BTreeMap::new(), &vars, &Approx);
        assert!(has_text(&l), "文字模板 {} 没画出字", x.id);
        assert!(!x.fields.is_empty());
    }
    let looks = word_arts();
    let gold = looks.iter().find(|l| l.id == "gold").unwrap();
    assert!(gold.style.gradient.is_some(), "鎏金要渐变字");
    let tag = looks.iter().find(|l| l.id == "tag-red").unwrap();
    let n = tag.node("特价", 80.0);
    let root = Node { children: vec![n], ..Default::default() };
    let v = BTreeMap::from([("font".to_string(), "hei".to_string())]);
    let f = frame(&root, 0.0, 1.0, &Env { ctx: Ctx { stage: (1080.0, 1920.0), measure: &Approx, font: "hei".into() }, vars: &v });
    assert_eq!(f.kids[0].fills.len(), 1, "红底白字要有底框");
    for s in stickers() {
        assert!(s.svg.starts_with("<svg") && s.svg.ends_with("</svg>"));
        assert_eq!(s.draw, s.enter.name == "draw");
    }
    let ms = clip_motions();
    for slot in ["in", "out", "loop"] {
        assert!(ms.iter().any(|m| m.slot == slot));
    }
    let fade = ms.iter().find(|m| m.id == "in-fade").unwrap();
    let base = yunxin_templates::anim::Base { opacity: 1.0, translate: Default::default(), scale: [1.0, 1.0], rotate: 0.0, clip: None, fill_pos: Default::default(), fill_color: None };
    assert_eq!(yunxin_templates::anim::sample(std::slice::from_ref(&fade.anim), &base, 0.0, 3.0).opacity, Some(0.0));
    let up = ms.iter().find(|m| m.id == "in-up").unwrap();
    assert_eq!(up.anim.keys[0].props.translate.unwrap()[1].vh, 100.0);
}

#[test]
fn 贴纸按编号找和一笔画出() {
    use yunxin_templates::shelf::sticker;
    let a = sticker("stickers/yx-arrow").unwrap();
    assert_eq!(a.id, "arrow");
    assert_eq!(sticker("yx-arrow").unwrap().id, "arrow");
    assert!(sticker("没有").is_none());
    let half = a.svg_drawn(0.5);
    assert!(half.contains("stroke-dasharray") && !half.contains("pathLength"));
    assert_eq!(a.svg_drawn(1.0), a.svg);
    let heart = sticker("heart").unwrap();
    assert_eq!(heart.svg_drawn(0.3), heart.svg, "不是一笔画的原样");
}

#[test]
fn 给界面的模板信息() {
    let all = yunxin_templates::template_specs();
    assert_eq!(all.len(), 34);
    assert_eq!(all.iter().filter(|s| s.make.is_some()).count(), 4);
    let v = serde_json::to_value(&all).unwrap();
    for s in v.as_array().unwrap() {
        assert!(s["slots"].is_array() && s["fields"].is_array() && !s["themes"].as_array().unwrap().is_empty(), "{s}");
    }
    let road = all.iter().find(|s| s.id == "road").unwrap();
    let t = yunxin_templates::templates().into_iter().find(|t| t.id == "road").unwrap();
    assert_eq!(road.slots.len(), t.slots.len());
    assert!(road.slots.iter().all(|s| s.secs > 0.0 && s.kind == "any"));
    assert_eq!(road.fields[0].max_len, Some(t.fields[0].max_len));
    assert_eq!(road.themes[0].color.as_deref(), t.themes[0].vars.get("a").map(String::as_str));
    assert_eq!(all.iter().find(|s| s.id == "talk").unwrap().slots[0].kind, "video");
    let car = &v[1];
    assert_eq!(car["id"], "make:car");
    assert!(car["fields"].as_array().unwrap().iter().any(|f| f["id"] == "photos" && f["kind"] == "photos"));
    assert_eq!(car["themes"][1]["id"], "blue");
    assert_eq!(car["themes"][1]["color"], "#0f5fe0");
    assert!(v[5]["fields"][0]["maxLen"].is_number());
}
