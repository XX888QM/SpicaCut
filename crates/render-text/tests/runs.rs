
mod common;
use yunxin_core as core;

fn draw(runs: &str) -> yunxin_render_text::Drawn {
    let pj = format!(
        r#"{{"version":1,"stage":{{"width":1080,"height":1920}},"tracks":[{{"id":"t1","kind":"text","clips":[{{"id":"c1","start":0,"src_in":0,"src_out":2000000,
        "source":{{"type":"text","text":"新店开业大酬宾","style":{{"size":80}},"runs":{runs}}}}}]}}]}}"#
    );
    let p = core::Project::from_json(&pj).expect("core 读得进带 runs 的草稿");
    let l = core::layers_at(&p, 500_000).into_iter().find(|l| l.clip.0 == "c1").expect("文字层");
    let mut e = common::engine();
    if !common::test_fonts::reference() {
        e.fonts.load_file(common::test_fonts::alternate()).unwrap();
    }
    e.draw_layer(&l, (1080, 1920), 1.0).expect("画得出")
}

fn columns(d: &yunxin_render_text::Drawn) -> Vec<(usize, usize)> {
    let img = d.image.as_ref();
    let (w, h) = (img.width(), img.height());
    let left = d.anchor.0 - d.size.0 / 2.0;
    let cw = d.size.0 / 7.0;
    let mut out = vec![(0, 0); 7];
    for y in 0..h {
        for x in 0..w {
            let p = img.pixel(x, y).unwrap().demultiply();
            if p.alpha() < 128 {
                continue;
            }
            let col = (((x as f32 - left) / cw).floor() as i32).clamp(0, 6) as usize;
            out[col].1 += 1;
            if p.red() > 200 && p.green() < 60 && p.blue() < 60 {
                out[col].0 += 1;
            }
        }
    }
    out
}

#[test]
fn some_characters_take_their_own_color() {
    let d = draw(r##"[{"from":4,"to":7,"color":"#ff0000"}]"##);
    let c = columns(&d);
    for (i, (red, ink)) in c.iter().enumerate() {
        if i < 4 {
            assert_eq!(*red, 0, "第 {i} 个字没单独改，不该是红的：{c:?}");
        } else {
            assert!(*red * 2 > *ink, "第 {i} 个字（大酬宾）要是红的：{c:?}");
        }
    }
}

#[test]
fn a_bigger_run_widens_the_line_and_plain_drafts_are_unchanged() {
    let plain = draw("[]");
    let big = draw(r#"[{"from":4,"to":7,"size":1.6}]"#);
    assert!(big.size.0 > plain.size.0 + 0.5 * 3.0 * 80.0 * 0.9, "大一号的三个字把整段撑宽：{} → {}", plain.size.0, big.size.0);
    assert!(big.size.1 > plain.size.1, "也更高");
    let none = draw("[]");
    assert_eq!(none.image.data(), plain.image.data());
}

#[test]
fn weight_and_font_change_only_those_characters() {
    let plain = draw("[]");
    let family = if common::test_fonts::reference() {
        "霞鹜文楷".to_owned()
    } else {
        yunxin_render_text::FontLib::new().load_file(common::test_fonts::alternate()).unwrap().remove(0)
    };
    let changed = serde_json::json!([{"from":0,"to":2,"font":family}]).to_string();
    for runs in [r#"[{"from":0,"to":2,"weight":900}]"#, changed.as_str()] {
        let d = draw(runs);
        assert!((d.size.0 - plain.size.0).abs() < 0.05 * plain.size.0, "{runs}：同字号、整段差不多宽：{} → {}", plain.size.0, d.size.0);
        let (a, b) = (columns(&plain), columns(&d));
        assert!(a[0].1.abs_diff(b[0].1) > 30 || a[1].1.abs_diff(b[1].1) > 30, "{runs}：前两个字样子变了：{a:?} → {b:?}");
        let tail = |c: &[(usize, usize)]| c[3..].iter().map(|x| x.1).sum::<usize>();
        let (ta, tb) = (tail(&a), tail(&b));
        assert!(ta.abs_diff(tb) * 50 < ta, "{runs}：后面的字不变：{ta} → {tb}");
    }
}

#[test]
fn bad_runs_are_refused_by_core() {
    for runs in [r#"[{"from":3,"to":3}]"#, r#"[{"from":0,"to":2,"weight":50}]"#, r#"[{"from":0,"to":2,"size":0}]"#] {
        let pj = format!(
            r#"{{"version":1,"stage":{{"width":1080,"height":1920}},"tracks":[{{"id":"t1","kind":"text","clips":[{{"id":"c1","start":0,"src_in":0,"src_out":2000000,
            "source":{{"type":"text","text":"新店开业","runs":{runs}}}}}]}}]}}"#
        );
        assert!(core::Project::from_json(&pj).is_err(), "{runs} 应该被 core 挡回");
    }
}
