
use yunxin_core::*;

const S: Us = SECOND;

fn project() -> Project {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    let v = Clip::new("v".into(), Source::Video { path: "a.mp4".into(), duration: Some(5 * S) }, 2 * S, S, 3 * S);
    let a = Clip::new("a".into(), Source::Audio { path: "a.mp4".into(), duration: Some(5 * S), stream: None }, 2 * S, S, 3 * S);
    let img = Clip::new("i".into(), Source::Image { path: "b.png".into() }, 0, 0, 2 * S);
    p = apply(&p, &[
        Op::AddClip { track: "t1".into(), clip: img },
        Op::AddClip { track: "t1".into(), clip: v },
        Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some("ta".into()) },
        Op::AddClip { track: "ta".into(), clip: a },
        Op::Link { clips: vec!["v".into(), "a".into()] },
    ])
    .unwrap()
    .project;
    p
}

fn clip<'a>(p: &'a Project, id: &str) -> &'a Clip {
    query::find_clip(p, &id.into()).unwrap().1
}

#[test]
fn slip_keeps_place_and_length_moves_the_window() {
    let p = project();
    let done = apply(&p, &[Op::Slip { clip: "v".into(), by: 1_500_000 }]).unwrap();
    let q = done.project;
    for id in ["v", "a"] {
        let c = clip(&q, id);
        assert_eq!((c.start, c.src_in, c.src_out, c.len()), (2 * S, 2_500_000, 4_500_000, 2 * S), "{id}");
    }
    assert_eq!(apply(&q, &done.inverse).unwrap().project, p);
    let q = apply(&p, &[Op::Slip { clip: "v".into(), by: -S }]).unwrap().project;
    assert_eq!((clip(&q, "v").src_in, clip(&q, "a").src_out), (0, 2 * S));
}

#[test]
fn slip_refuses_past_the_file_stills_and_locked() {
    let p = project();
    let e = apply(&p, &[Op::Slip { clip: "v".into(), by: -S - 1 }]).unwrap_err();
    assert!(e.message.contains("出了素材"), "{}", e.message);
    assert!(apply(&p, &[Op::Slip { clip: "v".into(), by: 2 * S + 1 }]).is_err());
    assert!(apply(&p, &[Op::Slip { clip: "i".into(), by: S }]).unwrap_err().message.contains("不是视频或音频"));
    let locked = apply(&p, &[Op::SetTrack { track: "t1".into(), path: "/locked".into(), value: true.into() }]).unwrap().project;
    assert!(apply(&locked, &[Op::Slip { clip: "v".into(), by: S }]).is_err());
}

#[test]
fn slip_keeps_picture_keyframes_in_place_and_only_moves_the_same_file() {
    let p = project();
    let other = Clip::new("o".into(), Source::Video { path: "other.mp4".into(), duration: Some(5 * S) }, 2 * S, S, 3 * S);
    let p = apply(&p, &[
        Op::AddTrack { kind: TrackKind::Video, at: None, name: String::new(), id: Some("t2".into()) },
        Op::AddClip { track: "t2".into(), clip: other },
        Op::Link { clips: vec!["v".into(), "o".into()] },
        Op::SetKeyframe { clip: "v".into(), prop: Prop::X, at: 2_500_000, value: 100.0, ease: Ease::Linear },
        Op::SetKeyframe { clip: "v".into(), prop: Prop::Opacity, at: 3_500_000, value: 0.5, ease: Ease::Linear },
        Op::SetKeyframe { clip: "v".into(), prop: Prop::Volume, at: 3 * S, value: 0.3, ease: Ease::Linear },
    ])
    .unwrap()
    .project;
    assert_eq!(clip(&p, "o").link, clip(&p, "v").link, "三段一组");
    let q = apply(&p, &[Op::Slip { clip: "v".into(), by: S }]).unwrap().project;
    let v = clip(&q, "v");
    assert_eq!((v.src_in, v.src_out), (2 * S, 4 * S));
    let at = |prop: Prop| v.keyframes[&prop].iter().map(|k| v.time_of_moment(k.at).unwrap()).collect::<Vec<_>>();
    assert_eq!(at(Prop::X), vec![2_500_000]);
    assert_eq!(at(Prop::Opacity), vec![3_500_000]);
    assert_eq!(v.keyframes[&Prop::Volume][0].at, 2 * S);
    assert_eq!(at(Prop::Volume), vec![2 * S]);
    assert_eq!((clip(&q, "a").src_in, clip(&q, "o").src_in), (2 * S, S));
    let r = apply(&p, &[Op::Reverse { clip: "v".into() }]).unwrap().project;
    let before = { let v = clip(&r, "v"); v.keyframes[&Prop::X].iter().map(|k| v.time_of_moment(k.at).unwrap()).collect::<Vec<_>>() };
    let r = apply(&r, &[Op::Slip { clip: "v".into(), by: S }]).unwrap().project;
    let v = clip(&r, "v");
    assert_eq!(v.keyframes[&Prop::X].iter().map(|k| v.time_of_moment(k.at).unwrap()).collect::<Vec<_>>(), before);
}
