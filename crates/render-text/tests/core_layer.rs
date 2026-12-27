mod common;
use yunxin_core as core;
use yunxin_core::query::{AnimPhase, AnimState};

fn layer(source: core::Source, caption: Option<core::CaptionStyle>, anims: Vec<AnimState>) -> core::Layer {
    core::Layer {
        track: "t1".into(),
        track_kind: core::TrackKind::Caption,
        clip: "c1".into(),
        source,
        source_time: 600_000,
        local: 600_000,
        len: 1_200_000,
        visual: core::Visual::default(),
        text_style: None,
        caption,
        anims,
        transition: None,
        children: vec![],
        ..Default::default()
    }
}

#[test]
fn draws_core_caption_and_text_layers() {
    let mut e = common::engine();
    let cue = core::CueContent {
        text: "你好世界".into(),
        words: vec![core::WordTime { text: "你好".into(), start: 0, end: 600_000 }, core::WordTime { text: "世界".into(), start: 600_000, end: 1_200_000 }],
        second: Some("Hello world".into()),
    };
    let cs = core::CaptionStyle { highlight: core::Color::parse("#ffd400"), ..core::CaptionStyle::default() };
    let l = layer(core::Source::Cue(cue), Some(cs), vec![]);
    let d1 = e.draw_layer(&l, (1080, 1920), 1.0).unwrap();
    let d2 = e.draw_layer(&l, (1080, 1920), 2.0).unwrap();
    assert_eq!(d2.scale, 2.0);
    let ratio = d2.image.width() as f32 / d1.image.width() as f32;
    assert!((ratio - 2.0).abs() < 0.1, "{ratio}");
    assert!((d1.anchor.0 - d1.image.width() as f32 / 2.0).abs() <= 0.5);
    assert!((d1.anchor.1 - d1.image.height() as f32 / 2.0).abs() <= 0.5);

    let tc = core::TextContent { text: "新店开业".into(), style: core::TextStyle::default(), word_art: Some("pop".into()), ..Default::default() };
    let anim = AnimState { phase: AnimPhase::In, name: "rise:char".into(), progress: 0.4 };
    let l = layer(core::Source::Text(Box::new(tc)), None, vec![anim]);
    let d = e.draw_layer(&l, (1080, 1920), 1.0).unwrap();
    assert!(d.image.width() > 200);
    let l = layer(core::Source::Solid { color: core::Color::WHITE }, None, vec![]);
    assert!(e.draw_layer(&l, (1080, 1920), 1.0).is_none());
}

#[test]
fn core_style_maps_units() {
    let s = core::TextStyle {
        font: "霞鹜文楷".into(),
        size: 50.0,
        weight: 700,
        strokes: vec![core::Stroke { color: core::Color::BLACK, width: 0.1 }],
        ..core::TextStyle::default()
    };
    let t = yunxin_render_text::core_style::text_style(&s, None, 2.0);
    assert_eq!(t.size, 100.0);
    assert_eq!(t.weight, 700);
    assert_eq!(t.families[0], "霞鹜文楷");
    assert!((t.strokes[0].width - 0.1).abs() < 1e-6, "em 原样带过来");
}

#[test]
fn text_wrap_uses_stage_fraction_at_preview_and_export_scale() {
    let mut e = common::engine();
    let render = |max_width| layer(core::Source::Text(Box::new(core::TextContent {
        text: "换行之后字不会被拉瘦".into(), max_width, ..Default::default()
    })), None, vec![]);
    for scale in [0.5, 1.0, 2.0] {
        let plain = e.draw_layer(&render(None), (1080, 1920), scale).unwrap();
        let wrapped = e.draw_layer(&render(Some(0.25)), (1080, 1920), scale).unwrap();
        assert!(wrapped.image.width() < plain.image.width());
        assert!(wrapped.image.height() > plain.image.height());
    }
}
