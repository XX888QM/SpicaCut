
use serde_json::json;
use yunxin_core::*;

const S: Us = SECOND;

fn project() -> Project {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    let mut c = Clip::new("c1".into(), Source::Video { path: "a.mp4".into(), duration: Some(60 * S) }, 0, 10 * S, 20 * S);
    c.matte = vec![MattePart { from: 9 * S, to: 15 * S, file: ".yunxin/matte/k/9-15.mp4".into() }, MattePart { from: 15 * S, to: 21 * S, file: ".yunxin/matte/k/15-21.mp4".into() }];
    p.tracks[0].clips.push(c);
    p
}

#[test]
fn matte_only_when_switched_on_and_by_source_time() {
    let p = project();
    assert_eq!(layers_at(&p, 2 * S)[0].matte, None, "没开抠像不给遮罩");
    let on = json!([{ "name": "cutout", "params": { "softness": 0.3 } }]);
    let p = apply(&p, &[Op::Set { clip: "c1".into(), path: "/visual/effects".into(), value: on }]).unwrap().project;
    assert_eq!(layers_at(&p, 2 * S)[0].matte, Some((".yunxin/matte/k/9-15.mp4".into(), 3 * S)));
    assert_eq!(layers_at(&p, 6 * S)[0].matte, Some((".yunxin/matte/k/15-21.mp4".into(), S)));
    let p = apply(&p, &[Op::Split { clip: "c1".into(), at: 4 * S }]).unwrap().project;
    assert!(p.tracks[0].clips.iter().all(|c| c.matte.len() == 2));
    assert_eq!(layers_at(&p, 5 * S)[0].matte.as_ref().map(|m| m.1), Some(0));
    let p = apply(&p, &[Op::ReplaceSource { clip: "c1".into(), source: Source::Video { path: "b.mp4".into(), duration: Some(60 * S) } }]).unwrap().project;
    assert!(query::find_clip(&p, &"c1".into()).unwrap().1.matte.is_empty());
    let back = Project::from_json(&p.to_json()).unwrap();
    assert_eq!(back, p);
    assert_eq!(matte_at(&[], 0), None);
}
