use serde_json::json;
use yunxin_core::*;

#[test]
fn cue_style_survives_reopen_and_can_follow_the_track_again() {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    let mut t = Track::new("tc".into(), TrackKind::Caption);
    t.caption_style.as_mut().unwrap().text.size = 48.0;
    for (i, id) in ["a", "b"].iter().enumerate() {
        let cue = CueContent { text: "字幕".into(), ..Default::default() };
        t.clips.push(Clip::new((*id).into(), Source::Cue(cue), i as i64 * 1_000_000, 0, 1_000_000));
    }
    p.tracks.push(t);
    let set = |value| Op::Set { clip: "a".into(), path: "/caption_style".into(), value };
    let a = apply(&p, &[set(json!(p.tracks[1].caption_style)), Op::Set { clip: "a".into(), path: "/caption_style/text/size".into(), value: json!(70.0) }]).unwrap();
    let saved: Project = serde_json::from_str(&serde_json::to_string(&a.project).unwrap()).unwrap();
    let size = |p, at| query::layers_at(p, at)[0].text_style.as_ref().unwrap().size;
    assert_eq!(size(&saved, 1), 70.0);
    assert_eq!(size(&saved, 1_000_001), 48.0);
    assert_eq!(apply(&saved, &a.inverse).unwrap().project, p);
    let inherited = apply(&saved, &[set(serde_json::Value::Null)]).unwrap().project;
    assert_eq!(size(&inherited, 1), 48.0);
    assert_eq!(inherited, p);
}
