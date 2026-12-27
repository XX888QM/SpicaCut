
use serde_json::{json, Value};
use yunxin_templates::source::resolve;
use yunxin_templates::{PlacedBody, Instance};

fn texts(inst: &Instance) -> String {
    serde_json::to_string(&inst.clips).unwrap()
}

#[test]
fn 几套模板_填素材改字_都套得上() {
    for (id, edits) in [("road", vec![("p1.1", "周末去秦岭"), ("p2.2", "终南山")]), ("card", vec![("p1.1", "海边日出"), ("p1.3", "走")]), ("burn", vec![("p1.1", "动起来"), ("p3.1", "跑步")])] {
        let spec = yunxin_templates::template_specs().into_iter().find(|s| s.id == id).unwrap_or_else(|| panic!("没有模板 {id}"));
        let media: Vec<Value> = (0..spec.slots.len()).map(|i| json!({ "path": format!("media/{i}.jpg"), "video": false })).collect();
        let fill = json!({ "media": media, "texts": edits.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>(), "theme": 0 });
        let (_, inst) = resolve(id, &json!({ "fill": fill })).unwrap_or_else(|e| panic!("{id}：{e}"));
        let all = texts(&inst);
        for (_, v) in &edits {
            assert!(all.contains(v), "{id}：改的字「{v}」没进模板");
        }
        assert_eq!(inst.slot_media.len(), spec.slots.len());
        for (i, m) in inst.slot_media.iter().enumerate() {
            assert_eq!(m.as_ref().map(|m| m.path.as_str()), Some(format!("media/{i}.jpg").as_str()), "{id} 第 {i} 段素材");
        }
        let placed = inst.clips.iter().filter(|c| matches!(c.body, PlacedBody::Media { path: Some(_), .. })).count();
        assert!(placed > 0, "{id}：素材一段都没放进去");
    }
}

#[test]
fn 写错的一律报错_不悄悄忽略() {
    let bad: [(&str, Value, &str); 8] = [
        ("road", json!({ "fill": { "text": { "p1.1": "字" } } }), "text"),
        ("road", json!({ "fill": { "medias": [] } }), "medias"),
        ("road", json!({ "fill": { "media": [{ "file": "a.jpg" }] } }), "file"),
        ("road", json!({ "fill": { "texts": { "p9.9": "字" } } }), "p9.9"),
        ("road", json!({ "fill": { "theme": 7 } }), "配色"),
        ("road", json!({ "fill": { "vars": { "accnet": "#ff0000" } } }), "accnet"),
        ("road", json!({ "fil": { "texts": {} } }), "fil"),
        ("text:rail", json!({ "secs": 3.0, "sec": 2 }), "sec"),
    ];
    for (id, params, word) in bad {
        let e = resolve(id, &params).err().unwrap_or_else(|| panic!("{id} {params} 该报错"));
        assert!(e.contains(word), "{id} {params}：报错没点名 {word}：{e}");
    }
    assert!(resolve("text:rail", &json!({ "secs": 3.0 })).is_ok());
    assert!(resolve("road", &json!({})).is_ok());
    assert!(resolve("road", &Value::Null).is_ok());
}

#[test]
fn 取景和藏层_套得上_存进草稿原样回来() {
    let t = yunxin_templates::templates().into_iter().find(|t| t.id == "burn").unwrap();
    let bg = t.clips.iter().position(|c| c.name == "背景").unwrap();
    let cut = t.clips.iter().position(|c| c.name == "转场").unwrap();
    let params = json!({ "fill": { "media": [{ "path": "a.jpg", "video": false }], "frames": { "1": { "fit": "cover", "x": 0.0, "y": 1.0, "zoom": 2.5 }, "4": { "fit": "contain", "x": 0.5, "y": 0.5, "zoom": 1.0 } }, "hide": [bg, cut] } });
    let (_, inst) = resolve("burn", &params).unwrap();
    assert_eq!(inst.clips.len(), t.clips.len() - 2, "藏了两层");
    assert!(inst.clips.iter().all(|c| c.name != "背景" && c.name != "转场"), "藏的层还在");
    assert_eq!(inst.frames.len(), 2);
    assert_eq!(inst.frames[&1], yunxin_templates::Framing { fit: yunxin_templates::Fit::Cover, x: 0.0, y: 1.0, zoom: 2.5 });
    assert_eq!(inst.frames[&4].fit, yunxin_templates::Fit::Contain);
    let p: yunxin_templates::source::TemplateParams = serde_json::from_value(params.clone()).unwrap();
    let again: yunxin_templates::source::TemplateParams = serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
    assert_eq!(again, p);
    assert_eq!((again.fill.frames.len(), again.fill.hide.clone()), (2, vec![bg, cut]));
    let plain: yunxin_templates::source::TemplateParams = serde_json::from_value(json!({ "fill": { "theme": 0 } })).unwrap();
    let back = serde_json::to_string(&plain).unwrap();
    assert!(!back.contains("frames") && !back.contains("hide"), "{back}");
    let (_, inst) = resolve("burn", &json!({ "fill": { "frames": { "0": { "x": 0.2 } } } })).unwrap();
    assert_eq!(inst.frames[&0], yunxin_templates::Framing { x: 0.2, ..Default::default() });
}

#[test]
fn 取景和藏层_写错的报错() {
    let bad: [(&str, Value, &str); 7] = [
        ("road", json!({ "fill": { "frames": { "6": { "zoom": 2.0 } } } }), "第 6 格"),
        ("road", json!({ "fill": { "frames": { "0": { "zoom": 4.0 } } } }), "1–3"),
        ("road", json!({ "fill": { "frames": { "0": { "zoom": 0.5 } } } }), "1–3"),
        ("road", json!({ "fill": { "frames": { "0": { "x": 1.5 } } } }), "0–1"),
        ("road", json!({ "fill": { "frames": { "0": { "scale": 2.0 } } } }), "scale"),
        ("road", json!({ "fill": { "hide": [12] } }), "第 12 层"),
        ("text:rail", json!({ "fill": { "frames": { "0": {} } } }), "第 0 格"),
    ];
    for (id, params, word) in bad {
        let e = resolve(id, &params).err().unwrap_or_else(|| panic!("{id} {params} 该报错"));
        assert!(e.contains(word), "{id} {params}：报错没点名 {word}：{e}");
    }
    assert!(resolve("road", &json!({ "fill": { "hide": [11] } })).is_ok(), "最后一层能藏");
}

#[test]
fn 取景的位置和大小() {
    use yunxin_templates::{Fit, Framing};
    let b = [10.0, 20.0, 100.0, 100.0];
    assert_eq!(Framing::default().place(b, 50.0, 100.0), [10.0, -30.0, 100.0, 200.0]);
    assert_eq!(Framing { y: 0.0, ..Default::default() }.place(b, 50.0, 100.0), [10.0, 20.0, 100.0, 200.0]);
    assert_eq!(Framing { x: 1.0, y: 1.0, zoom: 2.0, ..Default::default() }.place(b, 50.0, 100.0), [-90.0, -280.0, 200.0, 400.0]);
    assert_eq!(Framing { fit: Fit::Contain, x: 0.0, ..Default::default() }.place(b, 50.0, 100.0), [10.0, 20.0, 50.0, 100.0]);
}

#[test]
fn 视频起点_套得上_存进草稿原样回来() {
    let media = json!([{ "path": "v.mp4", "video": true, "secs": 30.0 }, { "path": "a.jpg", "video": false }]);
    let params = json!({ "fill": { "media": media, "starts": { "0": 12.5, "2": 0.25 } } });
    let (_, inst) = resolve("burn", &params).unwrap();
    assert_eq!(inst.starts.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>(), vec![(0, 12_500_000), (2, 250_000)]);
    let p: yunxin_templates::source::TemplateParams = serde_json::from_value(params).unwrap();
    let again: yunxin_templates::source::TemplateParams = serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
    assert_eq!(again, p);
    let (_, plain) = resolve("burn", &json!({ "fill": { "media": media } })).unwrap();
    let (_, empty) = resolve("burn", &json!({ "fill": { "media": media, "starts": {} } })).unwrap();
    assert_eq!(serde_json::to_string(&plain).unwrap(), serde_json::to_string(&empty).unwrap());
    assert!(!serde_json::to_string(&plain).unwrap().contains("starts"));
}

#[test]
fn 视频起点_越界被拦_说人话() {
    let v = |secs: Option<f64>| match secs { Some(s) => json!([{ "path": "v.mp4", "video": true, "secs": s }]), None => json!([{ "path": "v.mp4", "video": true }]) };
    let bad: [(Value, &str); 8] = [
        (json!({ "media": v(Some(10.0)), "starts": { "0": 10.0 } }), "视频只有 10.0 秒，不能从第 10.0 秒开始放"),
        (json!({ "media": v(Some(10.0)), "starts": { "0": 30.0 } }), "视频只有 10.0 秒"),
        (json!({ "media": v(Some(10.0)), "starts": { "0": 8.0 } }), "要放 2.5 秒，视频从第 8.0 秒开始只剩 2.0 秒，最多从第 7.5 秒开始"),
        (json!({ "media": v(Some(10.0)), "starts": { "0": -1.0 } }), "0 或正数"),
        (json!({ "media": v(None), "starts": { "0": 1.0 } }), "不知道这段视频多长"),
        (json!({ "media": [{ "path": "a.jpg", "video": false }], "starts": { "0": 1.0 } }), "放的不是视频"),
        (json!({ "starts": { "0": 1.0 } }), "放的不是视频"),
        (json!({ "media": v(Some(10.0)), "starts": { "9": 1.0 } }), "没有第 9 格"),
    ];
    for (fill, word) in bad {
        let e = resolve("burn", &json!({ "fill": fill })).err().unwrap_or_else(|| panic!("{fill} 该报错"));
        assert!(e.contains(word), "{fill}：报错没说清楚「{word}」：{e}");
    }
    assert!(resolve("burn", &json!({ "fill": { "media": v(Some(10.0)), "starts": { "0": 7.5 } } })).is_ok());
    assert!(resolve("text:rail", &json!({ "fill": { "starts": { "0": 1.0 } } })).unwrap_err().contains("没有第 0 格"));
}

#[test]
fn 视频起点_一键成片也认() {
    let input = |secs: f64| json!({ "texts": { "title": "开业大酬宾", "was": "498", "now": "398", "deadline": "12月31日", "button": "马上预订", "brand": "星河租车", "phone": "029-8888 8888" },
        "photos": [{ "path": "assets/car_side.jpg", "width": 723, "height": 1085 }, { "path": "assets/talker.mp4", "video": true, "secs": secs }], "offers": ["新客首租八折", "满三天送一天"] });
    let make = |secs: f64, starts: Value| json!({ "make": { "set": "promo", "theme": "", "input": input(secs) }, "fill": { "starts": starts } });
    let (t, inst) = resolve("make:promo", &make(60.0, json!({}))).unwrap();
    let k = inst.slot_media.iter().position(|m| m.as_ref().is_some_and(|m| m.video)).expect("促销模板里有视频那一格");
    let need = t.slots[k].beats * inst.beat * t.slots[k].speed;
    let (_, inst) = resolve("make:promo", &make(60.0, json!({ k.to_string(): 20.0 }))).unwrap();
    assert_eq!(inst.starts.get(&k), Some(&20_000_000));
    let e = resolve("make:promo", &make(60.0, json!({ k.to_string(): 60.0 - need + 0.5 }))).unwrap_err();
    assert!(e.contains("最多从第"), "{e}");
    let (t, inst) = resolve("make:promo", &make(1.0, json!({}))).unwrap();
    assert!(t.slots[k].speed < 1.0 && inst.starts.is_empty());
    assert!(resolve("make:promo", &make(1.0, json!({ k.to_string(): 0.2 }))).unwrap_err().contains("只剩"));
}

#[test]
fn 视频起点_对话框和属性面板写的套出来一样() {
    let media = json!([{ "path": "media/走一圈.mp4", "video": true, "secs": 6.0 }, { "path": "media/照片1.png", "video": false }]);
    let dialog = json!({ "fill": { "media": media, "texts": {}, "theme": 0, "starts": { "0": 3.5 } } });
    let panel = json!({ "fill": { "media": media, "starts": { "0": 3.5 } } });
    let (_, a) = resolve("burn", &dialog).unwrap();
    let (_, b) = resolve("burn", &panel).unwrap();
    assert_eq!(serde_json::to_string(&a).unwrap(), serde_json::to_string(&b).unwrap());
    let over = json!({ "fill": { "media": media, "texts": {}, "theme": 0, "starts": { "0": 3.6 } } });
    assert!(resolve("burn", &over).unwrap_err().contains("最多从第 3.5 秒开始"));
}
