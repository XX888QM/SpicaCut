
use yunxin_core::query::{snap_points, volume_at};
use yunxin_core::*;

const S: Us = SECOND;

fn video(path: &str) -> Source {
    Source::Video { path: path.into(), duration: Some(60 * S) }
}
fn vclip(id: &str, start: Us, src_in: Us, len: Us) -> Clip {
    Clip::new(id.into(), video("a.mp4"), start, src_in, src_in + len)
}
fn text(id: &str, start: Us, len: Us, s: &str) -> Clip {
    Clip::new(id.into(), Source::Text(Box::new(TextContent { text: s.into(), ..Default::default() })), start, 0, len)
}
fn audio(id: &str, start: Us, len: Us) -> Clip {
    Clip::new(id.into(), Source::Audio { path: "bgm.mp3".into(), duration: Some(120 * S), stream: None }, start, 0, len)
}

fn ok(p: &Project, ops: &[Op]) -> Project {
    let done = apply(p, ops).unwrap_or_else(|e| panic!("操作失败：{e}\n{}", brief(p)));
    let back = apply(&done.project, &done.inverse).expect("撤销失败");
    assert_eq!(&back.project, p, "撤销后跟原来不一样");
    let again = apply(&back.project, &back.inverse).expect("重做失败");
    assert_eq!(again.project, done.project, "重做后不一样");
    done.project
}
fn err(p: &Project, ops: &[Op]) -> Error {
    match apply(p, ops) {
        Ok(_) => panic!("应该失败：{ops:?}"),
        Err(e) => e,
    }
}
fn c<'a>(p: &'a Project, id: &str) -> &'a Clip {
    query::find_clip(p, &id.into()).unwrap_or_else(|| panic!("没有 {id}")).1
}
fn has(p: &Project, id: &str) -> bool {
    query::find_clip(p, &id.into()).is_some()
}
fn track_of(p: &Project, id: &str) -> Id {
    query::find_clip(p, &id.into()).unwrap().0.id.clone()
}

fn base() -> Project {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    p.tracks[0].clips = vec![vclip("c1", 0, 0, 5 * S), vclip("c2", 5 * S, 10 * S, 5 * S), vclip("c3", 10 * S, 20 * S, 5 * S)];
    p.tracks.push(Track::new("t2".into(), TrackKind::Text));
    p.tracks.push(Track::new("t3".into(), TrackKind::Audio));
    p.next_id = 100;
    p
}
fn add(p: &Project, track: &str, clip: Clip) -> Project {
    ok(p, &[Op::AddClip { track: track.into(), clip }])
}


#[test]
fn serde_round_trip_and_versions() {
    let mut p = base();
    p = add(&p, "t2", text("x1", S, 2 * S, "标题"));
    p = ok(&p, &[Op::SetKeyframe { clip: "c2".into(), prop: Prop::Opacity, at: 6 * S, value: 0.5, ease: Ease::EaseIn }]);
    p = ok(&p, &[Op::SetSpeed { clip: "c3".into(), speed: Speed::Curve(vec![[0.0, 1.0], [0.5, 3.0], [1.0, 1.0]]), ripple: false }]);
    let json = p.to_json();
    assert!(json.contains("\"version\": 1"));
    assert_eq!(Project::from_json(&json).unwrap(), p);
    let future = json.replacen("\"version\": 1", "\"version\": 99", 1);
    assert_eq!(Project::from_json(&future).unwrap_err().code, ErrorCode::Version);
    assert_eq!(Project::from_json("{}").unwrap_err().code, ErrorCode::Parse);
    assert_eq!(Project::from_json("不是json").unwrap_err().code, ErrorCode::Parse);
    let dir = std::env::temp_dir().join(format!("yx-core-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.yxproj");
    p.save(&f).unwrap();
    assert_eq!(Project::load(&f).unwrap(), p);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn ops_are_json() {
    let op: Op = serde_json::from_str(r#"{"op":"split","clip":"c2","at":7000000}"#).unwrap();
    let p = ok(&base(), &[op]);
    assert_eq!(c(&p, "c2").end(), 7 * S);
    let op: Op = serde_json::from_str(
        r#"{"op":"add_clip","track":"t2","clip":{"source":{"type":"text","text":"你好"},"start":1000000,"src_out":2000000}}"#,
    )
    .unwrap();
    let done = apply(&p, &[op]).unwrap();
    assert_eq!(done.created.len(), 1);
    assert_eq!(c(&done.project, done.created[0].as_str()).end(), 3 * S);
}


#[test]
fn add_clip_place_overlap_and_magnet_insert() {
    let p = base();
    let p2 = add(&p, "t2", text("x1", S, 2 * S, "a"));
    let e = err(&p2, &[Op::AddClip { track: "t2".into(), clip: text("x2", 2 * S, 2 * S, "b") }]);
    assert_eq!(e.code, ErrorCode::Overlap);
    assert!(e.message.contains("x1"), "{}", e.message);
    assert_eq!(err(&p, &[Op::AddClip { track: "t3".into(), clip: text("x3", 0, S, "b") }]).code, ErrorCode::Invalid);
    let p3 = add(&p, "t1", vclip("n", 6 * S, 30 * S, 2 * S));
    let order: Vec<_> = p3.tracks[0].clips.iter().map(|c| (c.id.0.as_str(), c.start)).collect();
    assert_eq!(order, [("c1", 0), ("n", 5 * S), ("c2", 7 * S), ("c3", 12 * S)]);
    let p4 = add(&p, "t1", vclip("n", 40 * S, 30 * S, 2 * S));
    assert_eq!(c(&p4, "n").start, 15 * S);
}

#[test]
fn insert_clip_splits_and_pushes() {
    let mut p = base();
    p.settings.magnet = false;
    let p = ok(&p, &[Op::InsertClip { track: "t1".into(), at: 7 * S, clip: vclip("n", 0, 30 * S, 3 * S) }]);
    let t = &p.tracks[0].clips;
    assert_eq!(t.len(), 5);
    assert_eq!(c(&p, "c2").end(), 7 * S);
    assert_eq!(c(&p, "n").start, 7 * S);
    assert_eq!(t[3].start, 10 * S);
    assert_eq!(t[3].src_in, 12 * S);
    assert_eq!(c(&p, "c3").start, 13 * S);
}


#[test]
fn split_keeps_source_and_linked_clips() {
    let p = base();
    let p = add(&p, "t3", audio("s1", 5 * S, 5 * S));
    let p = ok(&p, &[Op::Link { clips: vec!["c2".into(), "s1".into()] }]);
    let done = apply(&p, &[Op::Split { clip: "c2".into(), at: 8 * S }]).unwrap();
    let q = done.project.clone();
    ok(&p, &[Op::Split { clip: "c2".into(), at: 8 * S }]);
    assert_eq!(done.created.len(), 3);
    let r = c(&q, done.created[0].as_str());
    assert_eq!((r.start, r.src_in, r.src_out), (8 * S, 13 * S, 15 * S));
    assert_eq!((c(&q, "c2").src_out, c(&q, "c2").end()), (13 * S, 8 * S));
    let r2 = c(&q, done.created[1].as_str());
    assert_eq!(r.link, r2.link);
    assert_eq!(r.link.as_ref(), Some(&done.created[2]));
    assert!(r.link.is_some() && r.link != c(&q, "c2").link);
    assert!(err(&p, &[Op::Split { clip: "c2".into(), at: 5 * S }]).message.contains("不在"));
}

#[test]
fn split_with_speed_and_reverse() {
    let mut p = base();
    p.settings.magnet = false;
    let p = ok(&p, &[Op::SetSpeed { clip: "c3".into(), speed: Speed::Constant(2.0), ripple: false }]);
    assert_eq!(c(&p, "c3").end(), 12500 * 1000);
    let p = ok(&p, &[Op::Reverse { clip: "c3".into() }]);
    let done = apply(&p, &[Op::Split { clip: "c3".into(), at: 11 * S }]).unwrap();
    let q = done.project;
    assert_eq!((c(&q, "c3").src_in, c(&q, "c3").src_out), (23 * S, 25 * S));
    let r = c(&q, done.created[0].as_str());
    assert_eq!((r.src_in, r.src_out, r.start, r.end()), (20 * S, 23 * S, 11 * S, 12500 * 1000));
}


#[test]
fn delete_on_main_with_magnet_and_linkage() {
    let p = base();
    let p = add(&p, "t2", text("x1", 6 * S, 2 * S, "骑在 c2 上"));
    let p = add(&p, "t2", text("x2", 11 * S, S, "骑在 c3 上"));
    let p = add(&p, "t3", audio("s1", 6 * S, S));
    let p = ok(&p, &[Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some("t4".into()) }]);
    let p = add(&p, "t4", audio("bgm", 0, 15 * S));
    let q = ok(&p, &[Op::Delete { clips: vec!["c2".into()], ripple: false }]);
    assert_eq!(c(&q, "c3").start, 5 * S, "磁吸补齐");
    assert!(!has(&q, "x1"), "画面跟着被删的片段一起删");
    assert!(has(&q, "s1"), "声音留下");
    assert_eq!(c(&q, "x2").start, 6 * S, "跟着 c3 往前");
    assert_eq!(c(&q, "bgm").start, 0);
    assert_eq!(c(&q, "s1").start, 6 * S);
}

#[test]
fn linkage_off_and_magnet_off() {
    let mut p = base();
    p.settings.linkage = false;
    let p = add(&p, "t2", text("x2", 11 * S, S, "a"));
    let q = ok(&p, &[Op::Delete { clips: vec!["c2".into()], ripple: false }]);
    assert_eq!(c(&q, "x2").start, 11 * S, "联动关了不跟");
    let mut p = base();
    p.settings.magnet = false;
    let q = ok(&p, &[Op::Delete { clips: vec!["c2".into()], ripple: false }]);
    assert_eq!(c(&q, "c3").start, 10 * S, "磁吸关了留空");
    let q = ok(&p, &[Op::Delete { clips: vec!["c2".into()], ripple: true }]);
    assert_eq!(c(&q, "c3").start, 5 * S, "ripple 补上");
}

#[test]
fn ripple_delete_on_other_track_moves_only_that_track() {
    let p = base();
    let p = add(&p, "t2", text("a", 0, 2 * S, "a"));
    let p = add(&p, "t2", text("b", 3 * S, S, "b"));
    let p = add(&p, "t2", text("d", 20 * S, S, "d"));
    let q = ok(&p, &[Op::Delete { clips: vec!["a".into()], ripple: true }]);
    assert_eq!(c(&q, "b").start, S);
    assert_eq!(c(&q, "d").start, 18 * S);
    assert_eq!(c(&q, "c1").start, 0);
}

#[test]
fn carried_clip_moves_to_free_track_when_it_hits_another() {
    let p = base();
    let p = add(&p, "t3", audio("s1", 6 * S, S));
    let p = add(&p, "t3", audio("s2", 2 * S, S));
    let p = add(&p, "t3", audio("s3", 11 * S, S));
    let q = ok(&p, &[Op::Delete { clips: vec!["c2".into()], ripple: false }]);
    assert_eq!(c(&q, "s3").start, 6 * S);
    assert_eq!(c(&q, "s1").start, 6 * S);
    assert_ne!(track_of(&q, "s3"), track_of(&q, "s1"));
    assert_eq!(q.tracks.len(), 4);
}

#[test]
fn end_card_rides_main_end() {
    let p = base();
    let p = add(&p, "t2", text("end", 15 * S, 2 * S, "完"));
    let q = ok(&p, &[Op::Delete { clips: vec!["c1".into()], ripple: false }]);
    assert_eq!(c(&q, "end").start, 10 * S);
}

#[test]
fn locked_tracks_never_change() {
    let p = base();
    let p = add(&p, "t2", text("x2", 11 * S, S, "a"));
    let p = ok(&p, &[Op::SetTrack { track: "t2".into(), path: "/locked".into(), value: true.into() }]);
    let q = ok(&p, &[Op::Delete { clips: vec!["c2".into()], ripple: false }]);
    assert_eq!(c(&q, "x2").start, 11 * S, "锁着的轨道不跟");
    for op in [
        Op::Delete { clips: vec!["x2".into()], ripple: false },
        Op::Trim { clip: "x2".into(), edge: Edge::End, to: 11500 * 1000, ripple: false },
        Op::Move { clip: "x2".into(), start: 0, track: None },
        Op::Set { clip: "x2".into(), path: "/visual/opacity".into(), value: 0.5.into() },
        Op::SetTrack { track: "t2".into(), path: "/hidden".into(), value: true.into() },
        Op::AddClip { track: "t2".into(), clip: text("n", 0, S, "n") },
    ] {
        assert_eq!(err(&p, &[op]).code, ErrorCode::Locked);
    }
    let p = ok(&base(), &[Op::SetTrack { track: "t1".into(), path: "/locked".into(), value: true.into() }]);
    assert_eq!(err(&p, &[Op::Split { clip: "c1".into(), at: S }]).code, ErrorCode::Locked);
    assert!(err(&p, &[Op::Split { clip: "c1".into(), at: S }]).message.contains("锁"));
}


#[test]
fn trim_q_w_on_main() {
    let p = base();
    let p = add(&p, "t2", text("x3", 11 * S, S, "骑 c3"));
    let q = ok(&p, &[Op::Trim { clip: "c2".into(), edge: Edge::Start, to: 7 * S, ripple: true }]);
    assert_eq!((c(&q, "c2").start, c(&q, "c2").src_in, c(&q, "c2").end()), (5 * S, 12 * S, 8 * S));
    assert_eq!(c(&q, "c3").start, 8 * S);
    assert_eq!(c(&q, "x3").start, 9 * S, "联动跟着 c3");
    let q = ok(&p, &[Op::Trim { clip: "c2".into(), edge: Edge::End, to: 7 * S, ripple: true }]);
    assert_eq!((c(&q, "c2").src_out, c(&q, "c3").start), (12 * S, 7 * S));
    let q = ok(&p, &[Op::Trim { clip: "c2".into(), edge: Edge::End, to: 7 * S, ripple: false }]);
    assert_eq!(c(&q, "c3").start, 7 * S);
    let q = ok(&p, &[Op::Trim { clip: "c2".into(), edge: Edge::End, to: 12 * S, ripple: false }]);
    assert_eq!(c(&q, "c3").start, 12 * S);
}

#[test]
fn trim_off_main_and_limits() {
    let p = base();
    let p = add(&p, "t2", text("a", 0, 2 * S, "a"));
    let p = add(&p, "t2", text("b", 3 * S, S, "b"));
    assert_eq!(err(&p, &[Op::Trim { clip: "a".into(), edge: Edge::End, to: 4 * S, ripple: false }]).code, ErrorCode::Overlap);
    let q = ok(&p, &[Op::Trim { clip: "a".into(), edge: Edge::End, to: 4 * S, ripple: true }]);
    assert_eq!(c(&q, "b").start, 5 * S);
    let q = ok(&p, &[Op::Trim { clip: "b".into(), edge: Edge::Start, to: 2500 * 1000, ripple: false }]);
    assert_eq!((c(&q, "b").start, c(&q, "b").src_in), (2500 * 1000, -500 * 1000));
    let mut m = base();
    m.settings.magnet = false;
    assert!(err(&m, &[Op::Trim { clip: "c2".into(), edge: Edge::Start, to: -S, ripple: false }]).message.contains("0 秒"));
    let e = err(&m, &[Op::Trim { clip: "c3".into(), edge: Edge::End, to: 60 * S, ripple: false }]);
    assert!(e.message.contains("素材不够"), "{}", e.message);
    assert!(err(&m, &[Op::Trim { clip: "c1".into(), edge: Edge::End, to: 1, ripple: false }]).message.contains("一帧"));
}


#[test]
fn move_reorders_main_and_respects_overlap() {
    let p = base();
    let p = add(&p, "t2", text("x1", S, S, "骑 c1"));
    let q = ok(&p, &[Op::Move { clip: "c1".into(), start: 12 * S, track: None }]);
    let order: Vec<_> = q.tracks[0].clips.iter().map(|c| (c.id.0.as_str(), c.start)).collect();
    assert_eq!(order, [("c2", 0), ("c1", 5 * S), ("c3", 10 * S)]);
    assert_eq!(c(&q, "x1").start, 6 * S, "骑着的跟着 c1 走");
    let p2 = ok(&p, &[Op::AddTrack { kind: TrackKind::Video, at: Some(1), name: String::new(), id: Some("v2".into()) }]);
    let q = ok(&p2, &[Op::Move { clip: "c2".into(), start: 20 * S, track: Some("v2".into()) }]);
    assert_eq!(track_of(&q, "c2"), Id::from("v2"));
    assert_eq!(c(&q, "c3").start, 5 * S, "主轨补齐");
    assert_eq!(err(&p, &[Op::Move { clip: "x1".into(), start: 0, track: Some("t3".into()) }]).code, ErrorCode::Invalid);
    let p3 = add(&p, "t2", text("x9", 8 * S, S, "b"));
    assert_eq!(err(&p3, &[Op::Move { clip: "x1".into(), start: 8500 * 1000, track: None }]).code, ErrorCode::Overlap);
}

#[test]
fn linked_group_moves_together() {
    let mut p = base();
    p.settings.magnet = false;
    let p = add(&p, "t2", text("a", 0, S, "a"));
    let p = add(&p, "t3", audio("s", 0, S));
    let p = ok(&p, &[Op::Link { clips: vec!["a".into(), "s".into()] }]);
    let q = ok(&p, &[Op::Move { clip: "a".into(), start: 20 * S, track: None }]);
    assert_eq!((c(&q, "a").start, c(&q, "s").start), (20 * S, 20 * S));
    let q = ok(&p, &[Op::Delete { clips: vec!["a".into()], ripple: false }]);
    assert!(!has(&q, "s"));
    let q = ok(&p, &[Op::Unlink { clips: vec!["a".into()] }]);
    assert!(c(&q, "s").link.is_none(), "只剩一个的编组也解掉");
}


#[test]
fn speed_changes_length_and_ripples() {
    let p = base();
    let p = add(&p, "t2", text("x3", 11 * S, S, "骑 c3"));
    let q = ok(&p, &[Op::SetSpeed { clip: "c2".into(), speed: Speed::Constant(0.5), ripple: false }]);
    assert_eq!((c(&q, "c2").end(), c(&q, "c3").start), (15 * S, 15 * S));
    assert_eq!(c(&q, "x3").start, 16 * S);
    let mut m = base();
    m.settings.magnet = false;
    let e = err(&m, &[Op::SetSpeed { clip: "c2".into(), speed: Speed::Constant(0.5), ripple: false }]);
    assert!(e.message.contains("最慢 1.00 倍"), "{}", e.message);
    assert!(err(&m, &[Op::SetSpeed { clip: "c2".into(), speed: Speed::Constant(500.0), ripple: false }]).message.contains("0.1–100"));
    let q = ok(&m, &[Op::SetSpeed { clip: "c3".into(), speed: Speed::Constant(4.0), ripple: false }]);
    assert_eq!(c(&q, "c3").len(), 1250 * 1000);
    let t = add(&m, "t2", text("x", 0, S, "x"));
    assert!(err(&t, &[Op::SetSpeed { clip: "x".into(), speed: Speed::Constant(2.0), ripple: false }]).message.contains("没有倍速"));
}

#[test]
fn speed_curve_time_mapping_in_layers() {
    let mut p = base();
    p.settings.magnet = false;
    let p = ok(&p, &[Op::SetSpeed { clip: "c3".into(), speed: Speed::Curve(vec![[0.0, 1.0], [1.0, 4.0]]), ripple: false }]);
    let c3 = c(&p, "c3");
    assert!(c3.len() < 5 * S && c3.len() > 5 * S / 4);
    let l = layers_at(&p, 10 * S + 100_000);
    let lay = l.iter().find(|l| l.clip.as_str() == "c3").unwrap();
    assert!((lay.source_time - (20 * S + 100_000)).abs() < 5_000, "{}", lay.source_time);
    let lay = layers_at(&p, c3.end() - 1).into_iter().find(|l| l.clip.as_str() == "c3").unwrap();
    assert!((lay.source_time - 25 * S).abs() < 10_000);
    for i in 0..=20 {
        let t = c3.start + c3.len() * i / 20;
        let m = c3.moment_at(t);
        assert!((c3.time_of_moment(m).unwrap() - t).abs() <= 2);
    }
}


#[test]
fn set_any_property() {
    let p = base();
    let q = ok(&p, &[Op::Set { clip: "c1".into(), path: "/visual/opacity".into(), value: 0.5.into() }]);
    assert_eq!(c(&q, "c1").visual.opacity, 0.5);
    let q = ok(&q, &[Op::Set { clip: "c1".into(), path: "/visual/mask".into(), value: serde_json::json!({"shape":"ellipse","feather":0.1}) }]);
    assert!(c(&q, "c1").visual.mask.is_some());
    let q = ok(&q, &[Op::Set { clip: "c1".into(), path: "/visual/opacity".into(), value: 1.into() }]);
    assert_eq!(c(&q, "c1").visual.opacity, 1.0);
    assert!(err(&p, &[Op::Set { clip: "c1".into(), path: "/visual/opacty".into(), value: 1.into() }]).message.contains("没有"));
    assert!(err(&p, &[Op::Set { clip: "c1".into(), path: "/visual/opacity".into(), value: "半透明".into() }]).message.contains("不能设成"));
    assert!(err(&p, &[Op::Set { clip: "c1".into(), path: "/visual/opacity".into(), value: 2.into() }]).message.contains("0–1"));
    assert!(err(&p, &[Op::Set { clip: "c1".into(), path: "/start".into(), value: 2.into() }]).message.contains("trim"));
    assert_eq!(err(&p, &[Op::Set { clip: "nope".into(), path: "/name".into(), value: "a".into() }]).code, ErrorCode::NotFound);
    let q = ok(&p, &[Op::SetProject { path: "/meta/作者".into(), value: "小林".into() }]);
    assert_eq!(q.meta["作者"], "小林");
}

#[test]
fn keyframes_follow_footage() {
    let mut p = base();
    p.settings.magnet = false;
    let p = ok(
        &p,
        &[
            Op::SetKeyframe { clip: "c2".into(), prop: Prop::X, at: 6 * S, value: 0.0, ease: Ease::Linear },
            Op::SetKeyframe { clip: "c2".into(), prop: Prop::X, at: 8 * S, value: 100.0, ease: Ease::Linear },
        ],
    );
    assert_eq!(c(&p, "c2").keyframes[&Prop::X].iter().map(|k| k.at).collect::<Vec<_>>(), [11 * S, 13 * S]);
    let x_at = |p: &Project, t: Us| layers_at(p, t).into_iter().find(|l| l.clip.as_str() == "c2").unwrap().visual.transform.x;
    assert_eq!(x_at(&p, 7 * S), 50.0);
    assert_eq!(x_at(&p, 9 * S), 100.0);
    let q = ok(&p, &[Op::Trim { clip: "c2".into(), edge: Edge::Start, to: 6 * S, ripple: false }]);
    assert_eq!(x_at(&q, 7 * S), 50.0);
    let q = ok(&q, &[Op::SetKeyframe { clip: "c2".into(), prop: Prop::X, at: 8 * S, value: 10.0, ease: Ease::Hold }]);
    assert_eq!(c(&q, "c2").keyframes[&Prop::X].len(), 2);
    let q = ok(&q, &[Op::RemoveKeyframe { clip: "c2".into(), prop: Prop::X, at: 6 * S }]);
    assert_eq!(c(&q, "c2").keyframes[&Prop::X].len(), 1);
    assert_eq!(err(&q, &[Op::RemoveKeyframe { clip: "c2".into(), prop: Prop::X, at: 7 * S }]).code, ErrorCode::NotFound);
    assert!(err(&p, &[Op::SetKeyframe { clip: "c2".into(), prop: Prop::MaskX, at: 6 * S, value: 0.0, ease: Ease::Linear }]).message.contains("蒙版"));
    assert!(err(&p, &[Op::SetKeyframe { clip: "c2".into(), prop: Prop::X, at: 20 * S, value: 0.0, ease: Ease::Linear }]).message.contains("不在"));
}

#[test]
fn volume_keyframes_and_fades() {
    let p = base();
    let p = add(&p, "t3", audio("s", 0, 10 * S));
    let p = ok(
        &p,
        &[
            Op::Set { clip: "s".into(), path: "/audio/fade_in".into(), value: S.into() },
            Op::SetKeyframe { clip: "s".into(), prop: Prop::Volume, at: 5 * S, value: 1.0, ease: Ease::Linear },
            Op::SetKeyframe { clip: "s".into(), prop: Prop::Volume, at: 7 * S, value: 0.0, ease: Ease::Linear },
        ],
    );
    let s = c(&p, "s");
    assert_eq!(volume_at(s, 500_000), 0.5);
    assert!((volume_at(s, 6 * S) - 0.125).abs() < 1e-9);
    assert_eq!(volume_at(s, 11 * S), 0.0);
    let p = ok(&p, &[Op::Set { clip: "s".into(), path: "/audio/volume".into(), value: 0.5.into() }]);
    assert!((volume_at(c(&p, "s"), 6 * S) - 0.0625).abs() < 1e-9);
    let q = ok(&p, &[Op::Set { clip: "s".into(), path: "/audio/muted".into(), value: true.into() }]);
    assert!(c(&q, "s").audio.muted && volume_at(c(&q, "s"), 6 * S) == 0.0);
    assert_eq!((c(&q, "s").audio.volume, c(&q, "s").keyframes.len()), (0.5, 1));
    assert_eq!(serde_json::to_value(c(&q, "s")).unwrap()["audio"]["muted"], true, "存进文件");
    let q = ok(&q, &[Op::Set { clip: "s".into(), path: "/audio/muted".into(), value: false.into() }]);
    assert!((volume_at(c(&q, "s"), 6 * S) - 0.0625).abs() < 1e-9 && serde_json::to_value(c(&q, "s")).unwrap()["audio"].get("muted").is_none(), "没静音不写");
    use yunxin_core::query::fade_gain;
    assert_eq!(fade_gain(500_000.0, 10e6, S, 2 * S), 0.5);
    assert_eq!(fade_gain(9e6, 10e6, S, 2 * S), 0.5);
    assert_eq!(fade_gain(1e6, 4e6, 4 * S, 4 * S), 0.5);
    let p = ok(&p, &[Op::Set { clip: "s".into(), path: "/audio/fade_out".into(), value: (10 * S).into() }]);
    assert_eq!(c(&p, "s").audio.fade_out, 10 * S, "不在存盘时砍掉");
}


#[test]
fn transitions() {
    let p = base();
    let q = ok(&p, &[Op::AddTransition { clip: "c2".into(), kind: "dissolve".into(), duration: S }]);
    let ls: Vec<_> = layers_at(&q, 5 * S - 250_000).into_iter().filter(|l| l.track.as_str() == "t1").collect();
    assert_eq!(ls.len(), 2, "转场里前后两段都在");
    assert_eq!(ls[0].clip.as_str(), "c1");
    let tr = ls[1].transition.as_ref().unwrap();
    assert_eq!(tr.side, query::TransitionSide::Incoming);
    assert!((tr.progress - 0.25).abs() < 1e-9);
    assert_eq!(ls[1].source_time, 10 * S - 250_000);
    assert!(err(&p, &[Op::AddTransition { clip: "c2".into(), kind: "x".into(), duration: 9 * S }]).message.contains("转场时长"));
    assert!(err(&p, &[Op::AddTransition { clip: "c1".into(), kind: "x".into(), duration: S }]).message.contains("接缝"));
    let mut m = q.clone();
    m.settings.magnet = false;
    let m = ok(&m, &[Op::Move { clip: "c3".into(), start: 30 * S, track: None }, Op::Move { clip: "c2".into(), start: 20 * S, track: None }]);
    assert!(c(&m, "c2").transition.is_none());
    let q = ok(&q, &[Op::RemoveTransition { clip: "c2".into() }]);
    assert!(c(&q, "c2").transition.is_none());
}


#[test]
fn captions_add_edit_replace_and_ride() {
    let p = base();
    let p = ok(&p, &[Op::AddTrack { kind: TrackKind::Caption, at: None, name: String::new(), id: Some("cap".into()) }]);
    let cue = |s: Us, e: Us, t: &str| CueInput { start: s, end: e, text: t.into(), words: vec![WordTime { text: t.into(), start: s, end: e }], second: None };
    let done = apply(&p, &[Op::SetCues { track: "cap".into(), cues: vec![cue(S, 2 * S, "一"), cue(6 * S, 7 * S, "二"), cue(11 * S, 12 * S, "三")] }]).unwrap();
    ok(&p, &[Op::SetCues { track: "cap".into(), cues: vec![cue(S, 2 * S, "一")] }]);
    let q = done.project;
    let two = done.created[1].clone();
    match &c(&q, two.as_str()).source {
        Source::Cue(x) => assert_eq!((x.words[0].start, x.words[0].end), (0, S), "逐字时间存成字幕自己的时间"),
        _ => panic!(),
    }
    assert_eq!(query::duration(&q), 15 * S, "字幕不算长度");
    let r = ok(&q, &[Op::Delete { clips: vec!["c2".into()], ripple: false }]);
    assert!(!has(&r, two.as_str()));
    assert_eq!(c(&r, done.created[2].as_str()).start, 6 * S);
    let r = ok(&q, &[Op::EditCue { clip: two.clone(), text: Some("贰".into()), words: None, second: Some("two".into()) }]);
    assert!(brief(&r).contains("贰") && brief(&r).contains("two"));
    let r = ok(&r, &[Op::EditCue { clip: two.clone(), text: None, words: None, second: Some(String::new()) }]);
    assert!(matches!(&c(&r, two.as_str()).source, Source::Cue(x) if x.second.is_none()));
    assert_eq!(err(&p, &[Op::SetCues { track: "cap".into(), cues: vec![cue(0, 2 * S, "a"), cue(S, 3 * S, "b")] }]).code, ErrorCode::Overlap);
    let r = ok(&q, &[Op::AddCue { track: "cap".into(), cue: cue(3 * S, 4 * S, "加"), id: Some("q1".into()) }]);
    let l = layers_at(&r, 3500 * 1000).into_iter().find(|l| l.clip.as_str() == "q1").unwrap();
    assert!(l.text_style.is_some() && l.caption.is_some());
    assert!(l.visual.transform.y > 0.0);
}


#[test]
fn compound_make_and_break() {
    let mut p = base();
    p.settings.magnet = false;
    let p = add(&p, "t2", text("x", 6 * S, S, "x"));
    let done = apply(&p, &[Op::MakeCompound { clips: vec!["c2".into(), "x".into()], id: Some("k".into()) }]).unwrap();
    ok(&p, &[Op::MakeCompound { clips: vec!["c2".into(), "x".into()], id: Some("k".into()) }]);
    let q = done.project;
    assert!(!has(&q, "c2") && !has(&q, "x"));
    let k = c(&q, "k");
    assert_eq!((k.start, k.end(), track_of(&q, "k")), (5 * S, 10 * S, Id::from("t1")));
    let l = layers_at(&q, 6500 * 1000).into_iter().find(|l| l.clip.as_str() == "k").unwrap();
    assert_eq!(l.children.len(), 2);
    let r = ok(&q, &[Op::BreakCompound { clip: "k".into() }]);
    assert_eq!((c(&r, "c2").start, c(&r, "x").start), (5 * S, 6 * S));
    assert_eq!(track_of(&r, "x"), Id::from("t2"));
    assert!(err(&p, &[Op::MakeCompound { clips: vec!["x".into()], id: None }]).message.contains("视频轨"));
}

#[test]
fn freeze_frame_inserts_and_pushes() {
    let p = base();
    let p = add(&p, "t2", text("x3", 11 * S, S, "骑 c3"));
    let done = apply(&p, &[Op::Freeze { clip: "c2".into(), at: 7 * S, duration: 2 * S, id: Some("fz".into()) }]).unwrap();
    ok(&p, &[Op::Freeze { clip: "c2".into(), at: 7 * S, duration: 2 * S, id: Some("fz".into()) }]);
    let q = done.project;
    let fz = c(&q, "fz");
    assert_eq!((fz.start, fz.end()), (7 * S, 9 * S));
    assert!(matches!(fz.source, Source::Freeze { at, .. } if at == 12 * S));
    assert_eq!(c(&q, "c3").start, 12 * S);
    assert_eq!(c(&q, "x3").start, 13 * S);
    assert!(err(&add(&p, "t2", text("t", 0, S, "t")), &[Op::Freeze { clip: "t".into(), at: 500_000, duration: S, id: None }]).message.contains("视频"));
}

#[test]
fn reverse_mirror_rotate_crop_replace() {
    let p = base();
    let q = ok(
        &p,
        &[
            Op::Reverse { clip: "c1".into() },
            Op::Mirror { clip: "c1".into(), vertical: false },
            Op::Rotate { clip: "c1".into(), degrees: 270.0 },
            Op::Crop { clip: "c1".into(), crop: Crop { left: 0.1, top: 0.0, right: 0.1, bottom: 0.0 } },
        ],
    );
    let x = c(&q, "c1");
    assert!(x.reverse && x.visual.transform.flip_h);
    assert_eq!(x.visual.transform.rotation, -90.0);
    assert_eq!(x.moment_at(0), 5 * S, "倒放从尾巴开始");
    assert!(err(&p, &[Op::Crop { clip: "c1".into(), crop: Crop { left: 0.6, top: 0.0, right: 0.6, bottom: 0.0 } }]).message.contains("裁剪"));
    let q = ok(&p, &[Op::ReplaceSource { clip: "c3".into(), source: Source::Video { path: "b.mp4".into(), duration: Some(8 * S) } }]);
    assert_eq!((c(&q, "c3").src_in, c(&q, "c3").src_out, c(&q, "c3").start), (0, 5 * S, 10 * S));
    assert!(err(&p, &[Op::ReplaceSource { clip: "c3".into(), source: Source::Video { path: "b.mp4".into(), duration: Some(2 * S) } }]).message.contains("不够长"));
    let q = ok(&p, &[Op::ReplaceSource { clip: "c3".into(), source: Source::Image { path: "p.png".into() } }]);
    assert_eq!(c(&q, "c3").len(), 5 * S);
}

#[test]
fn tracks_and_markers() {
    let p = base();
    let done = apply(&p, &[Op::AddTrack { kind: TrackKind::Sticker, at: Some(1), name: "贴纸".into(), id: None }]).unwrap();
    let id = done.created[0].clone();
    assert_eq!(done.project.tracks[1].id, id);
    let q = ok(&p, &[Op::AddTrack { kind: TrackKind::Sticker, at: Some(1), name: "贴纸".into(), id: Some("s".into()) }]);
    let q = ok(&q, &[Op::MoveTrack { track: "s".into(), to: 99 }]);
    assert_eq!(q.tracks.last().unwrap().id.as_str(), "s");
    let q = ok(&q, &[Op::RemoveTrack { track: "s".into() }]);
    assert_eq!(q, p);
    assert!(err(&p, &[Op::RemoveTrack { track: "t1".into() }]).message.contains("主轨"));
    assert!(err(&p, &[Op::AddTrack { kind: TrackKind::Text, at: None, name: String::new(), id: Some("c1".into()) }]).message.contains("已经有了"));
    assert!(err(&p, &[Op::SetTrack { track: "t2".into(), path: "/main".into(), value: true.into() }]).message.contains("视频轨"));
    let q = ok(&p, &[Op::AddMarker { at: 3 * S, label: "高潮".into(), id: Some("m1".into()) }]);
    assert!(brief(&q).contains("高潮"));
    assert!(snap_points(&q, &[]).contains(&(3 * S)));
    ok(&q, &[Op::RemoveMarker { marker: "m1".into() }]);
}

#[test]
fn turning_magnet_on_closes_gaps() {
    let mut p = base();
    p.settings.magnet = false;
    let p = ok(&p, &[Op::Delete { clips: vec!["c1".into()], ripple: false }]);
    let p = add(&p, "t2", text("x", 6 * S, S, "骑 c2"));
    assert_eq!(c(&p, "c2").start, 5 * S);
    let q = ok(&p, &[Op::SetProject { path: "/settings/magnet".into(), value: true.into() }]);
    assert_eq!((c(&q, "c2").start, c(&q, "c3").start), (0, 5 * S));
    assert_eq!(c(&q, "x").start, S);
}

#[test]
fn batch_is_atomic_and_errors_say_which_step() {
    let p = base();
    let e = err(&p, &[Op::Split { clip: "c1".into(), at: S }, Op::Delete { clips: vec!["nope".into()], ripple: false }]);
    assert!(e.message.starts_with("第 2 步："), "{}", e.message);
    assert!(e.message.contains("找不到片段 nope"));
}

#[test]
fn editor_undo_redo() {
    let mut ed = Editor::new(base());
    let start = ed.project.clone();
    ed.apply(&[Op::Split { clip: "c1".into(), at: 2 * S }], "分割").unwrap();
    ed.apply(&[Op::Delete { clips: vec!["c2".into()], ripple: false }], "删除").unwrap();
    let end = ed.project.clone();
    assert_eq!(ed.undo_label(), Some("删除"));
    assert_eq!(ed.undo().unwrap().as_deref(), Some("删除"));
    assert_eq!(ed.undo().unwrap().as_deref(), Some("分割"));
    assert_eq!(ed.project, start);
    assert_eq!(ed.undo().unwrap(), None);
    ed.redo().unwrap();
    ed.redo().unwrap();
    assert_eq!(ed.project, end);
    assert!(!ed.can_redo());
    ed.undo().unwrap();
    ed.apply(&[Op::Reverse { clip: "c3".into() }], "倒放").unwrap();
    assert!(!ed.can_redo());
    assert!(ed.apply(&[Op::Reverse { clip: "nope".into() }], "x").is_err());
    assert_eq!(ed.undo_label(), Some("倒放"));
}

#[test]
fn layers_order_hidden_disabled_and_anims() {
    let p = base();
    let mut x = text("x", 0, 2 * S, "标题");
    x.visual.anim.enter = Some(Anim { name: "fade".into(), duration: S });
    let p = add(&p, "t2", x);
    let ls = layers_at(&p, 500_000);
    assert_eq!(ls.iter().map(|l| l.clip.as_str()).collect::<Vec<_>>(), ["c1", "x"], "从下到上");
    assert_eq!(ls[1].anims[0].progress, 0.5);
    let q = ok(&p, &[Op::SetTrack { track: "t2".into(), path: "/hidden".into(), value: true.into() }]);
    assert_eq!(layers_at(&q, 500_000).len(), 1);
    let q = ok(&p, &[Op::Set { clip: "c1".into(), path: "/disabled".into(), value: true.into() }]);
    assert_eq!(layers_at(&q, 500_000).len(), 1);
    assert!(layers_at(&p, 99 * S).is_empty());
}

#[test]
fn brief_and_clip_list() {
    let p = add(&base(), "t2", text("x", 0, S, "大家好"));
    let b = brief(&p);
    for s in ["c1", "c2", "c3", "「大家好」", "a.mp4", "主轨", "15.00s"] {
        assert!(b.contains(s), "简报缺 {s}：\n{b}");
    }
    let list = clip_list(&p);
    assert_eq!(list.len(), 4);
    assert_eq!(list.iter().find(|i| i.id.as_str() == "x").unwrap().name, "大家好");
}

#[test]
fn riders_follow_their_moment_and_groups_ride_as_one() {
    let p = base();
    let p1 = add(&p, "t2", text("x", 7 * S, S, "x"));
    let q = ok(&p1, &[Op::SetSpeed { clip: "c2".into(), speed: Speed::Constant(2.0), ripple: false }]);
    assert_eq!(c(&q, "x").start, 6 * S);
    let p2 = ok(&p, &[Op::AddTrack { kind: TrackKind::Sticker, at: None, name: String::new(), id: Some("st".into()) }]);
    let p2 = add(&p2, "t2", text("a", 11 * S, 3 * S, "标题"));
    let mut b = Clip::new("b".into(), Source::Sticker { name: "星星".into() }, 9 * S, 0, S);
    b.visual.opacity = 0.8;
    let p2 = add(&p2, "st", b);
    let p2 = ok(&p2, &[Op::Link { clips: vec!["a".into(), "b".into()] }]);
    let q = ok(&p2, &[Op::Delete { clips: vec!["c1".into()], ripple: false }]);
    assert_eq!((c(&q, "a").start, c(&q, "b").start), (6 * S, 4 * S));
}

#[test]
fn cut_range_takes_a_stretch_out_of_every_track() {
    let p = base();
    let p = add(&p, "t2", text("a", 6 * S, 2 * S, "跨左边"));
    let p = add(&p, "t2", text("b", 9 * S, S, "在里面"));
    let p = add(&p, "t3", audio("bgm", 0, 15 * S));
    let p = ok(&p, &[Op::AddMarker { at: 12 * S, label: "m".into(), id: Some("m1".into()) }]);
    let done = apply(&p, &[Op::CutRange { start: 7 * S, end: 10500 * 1000 }]).unwrap();
    ok(&p, &[Op::CutRange { start: 7 * S, end: 10500 * 1000 }]);
    let q = done.project;
    assert_eq!((c(&q, "c2").end(), c(&q, "c3").start, c(&q, "c3").src_in), (7 * S, 7 * S, 20500 * 1000));
    assert_eq!(c(&q, "a").end(), 7 * S);
    assert!(!has(&q, "b"));
    assert_eq!(c(&q, "bgm").end(), 7 * S);
    let r = c(&q, done.created[0].as_str());
    assert_eq!((r.start, r.src_in, r.end()), (7 * S, 10500 * 1000, 11500 * 1000));
    assert_eq!(q.markers[0].at, 8500 * 1000);
    assert_eq!(query::duration(&q), 11500 * 1000);
    assert!(err(&p, &[Op::CutRange { start: 5 * S, end: 5 * S }]).message.contains("不对"));
}

#[test]
fn history_round_trips_through_json() {
    let mut ed = Editor::new(base());
    ed.apply(&[Op::Split { clip: "c1".into(), at: 2 * S }], "分割").unwrap();
    let (u, r) = ed.history();
    let json = serde_json::to_string(&(u, r)).unwrap();
    let (u, r): (Vec<yunxin_core::history::Step>, Vec<yunxin_core::history::Step>) = serde_json::from_str(&json).unwrap();
    let mut back = Editor::with_history(ed.project.clone(), u, r);
    assert_eq!(back.depth(), 1);
    back.undo().unwrap();
    assert_eq!(back.project, base());
}

#[test]
fn mask_indices_use_the_frame_decoded_for_video_and_freeze() {
    let mut p = base();
    let plan = FaceMask {
        from: 40_000, fps: 20.0, faces: true,
        frames: (1..=3).map(|k| vec![MaskRegion { x: k as f64 / 10.0, ..Default::default() }]).collect(),
        ..Default::default()
    };
    p.tracks[0].clips[0].face_mask = Some(plan.clone());
    let clip = c(&p, "c1");
    assert!(query::mask_regions(clip, 40_000, false).is_none());
    assert_eq!(query::mask_regions(clip, 40_000, true), Some(plan.frames[0].as_slice()));
    assert_eq!(layers_at(&p, 99_000)[0].mosaic, plan.frames[0]);
    let layer = &layers_at(&p, 99_000)[0];
    assert_eq!(layer.mask_fps, Some(20.0));
    assert!(layer.mask_scanned);
    assert!(!layers_at(&p, 40_000)[0].mask_scanned);
    assert!(serde_json::to_value(layer).unwrap().get("mask_fps").is_none());
    assert!(serde_json::to_value(layer).unwrap().get("mask_scanned").is_none());
    assert_eq!(layers_at(&p, 100_000)[0].mosaic, plan.frames[1]);
    assert!(query::mask_regions(clip, 200_000, false).is_none());
    assert_eq!(video_frame(33_334, 20.0, None), 0.0);
    assert_eq!(still_frame(33_334, 20.0, None), 1.0);
    assert_eq!(video_frame(33_333, 30.0, None), 1.0);
    for n in 0..60 {
        let m = Fps::new(30, 1).time_of(n) + 33_320;
        assert_eq!(video_frame(m, 30.0, None), n as f64);
    }
    assert_eq!(video_frame(1_000_001, 30.0, Some(S)), 29.0);
    assert_eq!(video_frame(-1, 30.0, Some(S)), 0.0);
    let q = ok(&p, &[Op::Freeze { clip: "c1".into(), at: 40_000, duration: S, id: Some("still".into()) }]);
    assert_eq!(layers_at(&q, 50_000)[0].mosaic, plan.frames[0]);
    assert_eq!(layers_at(&q, 50_000)[0].mask_fps, Some(20.0));
}

#[test]
fn face_mask_and_steady_follow_source_time() {
    let p = base();
    let plan = FaceMask { from: 10 * S, fps: 10.0, cell: 0.05, frames: (0..50).map(|k| vec![MaskRegion { x: k as f64 / 100.0, y: 0.1, w: 0.2, h: 0.2, oval: true }]).collect(), ok: true, ..Default::default() };
    let steady = Steady { level: "normal".into(), from: 10 * S, fps: 10.0, zoom: 1.12, fix: (0..50).map(|k| [k as f64, 0.0, 0.0]).collect() };
    let p = ok(&p, &[Op::Set { clip: "c2".into(), path: "/face_mask".into(), value: serde_json::to_value(&plan).unwrap() }, Op::Set { clip: "c2".into(), path: "/steady".into(), value: serde_json::to_value(&steady).unwrap() }]);
    let l = layers_at(&p, 6_250_000).into_iter().find(|l| l.clip.as_str() == "c2").unwrap();
    assert_eq!(l.mosaic[0].x, 0.12);
    assert_eq!(l.mosaic_cell, 0.05);
    assert_eq!(l.steady, Some(([12.0, 0.0, 0.0], 1.12)));
    let q = ok(&p, &[Op::Split { clip: "c2".into(), at: 6 * S }]);
    let l = layers_at(&q, 6_250_000).into_iter().find(|l| l.track.as_str() == "t1").unwrap();
    assert_eq!(l.mosaic[0].x, 0.12);
    let q = ok(&p, &[Op::ReplaceSource { clip: "c2".into(), source: video("b.mp4") }]);
    assert!(c(&q, "c2").face_mask.is_none() && c(&q, "c2").steady.is_none());
    let old: FaceMask = serde_json::from_str(r#"{"from":0,"fps":30,"cell":0.05,"frames":[],"ok":true}"#).unwrap();
    assert!(old.faces && old.picks.is_empty());
}

#[test]
fn old_v1_file_still_loads() {
    let old = r##"{
      "version": 1, "name": "旧草稿",
      "stage": { "width": 1080, "height": 1920, "fps": { "num": 30, "den": 1 }, "background": { "type": "color", "color": "#000000" } },
      "settings": { "magnet": true, "linkage": true },
      "tracks": [
        { "id": "t1", "kind": "video", "main": true, "clips": [
          { "id": "c1", "source": { "type": "video", "path": "a.mp4", "duration": 10000000 }, "start": 0, "src_in": 0, "src_out": 5000000,
            "visual": { "opacity": 1.0 }, "audio": { "volume": 1.0 } } ] },
        { "id": "t2", "kind": "text", "clips": [
          { "id": "c2", "source": { "type": "text", "text": "标题", "style": { "size": 80, "bold": true, "color": "#FFD400", "stroke": { "color": "#000000", "width": 6 }, "line_spacing": 1.2 } },
            "start": 0, "src_in": 0, "src_out": 2000000 } ] },
        { "id": "t3", "kind": "caption", "caption_style": { "text": { "size": 56, "stroke": { "color": "#000000", "width": 4 } } }, "clips": [] }
      ],
      "next_id": 3
    }"##;
    let p = Project::from_json(old).unwrap();
    let c1 = &p.tracks[0].clips[0];
    assert!(c1.face_mask.is_none() && c1.steady.is_none());
    assert_eq!(layers_at(&p, 0).len(), 2);
    assert!(layers_at(&p, 0)[0].mosaic.is_empty());
    let q = ok(&p, &[Op::Split { clip: "c1".into(), at: 2 * S }]);
    assert_eq!(q.tracks[0].clips.len(), 2);
    let _ = Clip { id: "x".into(), start: 1, ..Clip::new(Id::default(), video("a.mp4"), 0, 0, S) };
    let _ = yunxin_core::Layer { clip: "x".into(), ..Default::default() };
    let _ = Track { name: "配乐".into(), ..Track::new("t9".into(), TrackKind::Audio) };
}


#[test]
fn duplicate_on_main_inserts_after_and_undoes() {
    let p = base();
    let done = apply(&p, &[Op::Duplicate { clips: vec!["c2".into()] }]).unwrap();
    assert_eq!(done.created.len(), 1);
    let q = ok(&p, &[Op::Duplicate { clips: vec!["c2".into()] }]);
    let n = c(&q, done.created[0].as_str());
    assert_eq!((n.start, n.src_in, n.src_out), (10 * S, 10 * S, 15 * S), "紧接在 c2 后面，同一段素材");
    assert_eq!(c(&q, "c3").start, 15 * S, "主轨磁吸：后面的往后推");
    let p = add(&p, "t2", text("x1", 0, 2 * S, "a"));
    let p = add(&p, "t2", text("x2", 2 * S, S, "b"));
    let done = apply(&p, &[Op::Duplicate { clips: vec!["x1".into()] }]).unwrap();
    let q = ok(&p, &[Op::Duplicate { clips: vec!["x1".into()] }]);
    let id = done.created.iter().find(|i| has(&q, i.as_str())).unwrap();
    assert_eq!(c(&q, id.as_str()).start, 2 * S);
    assert_ne!(track_of(&q, id.as_str()), Id::from("t2"));
    assert_eq!(q.tracks.len(), p.tracks.len() + 1);
}

#[test]
fn duplicate_copies_the_group_as_a_new_group() {
    let mut p = base();
    p.settings.magnet = false;
    let p = add(&p, "t2", text("a", 0, S, "a"));
    let p = add(&p, "t3", audio("s", 0, S));
    let p = ok(&p, &[Op::Link { clips: vec!["a".into(), "s".into()] }]);
    let done = apply(&p, &[Op::Duplicate { clips: vec!["a".into()] }]).unwrap();
    ok(&p, &[Op::Duplicate { clips: vec!["a".into()] }]);
    let q = done.project;
    assert_eq!(done.created.len(), 3, "编组一起复制");
    let (na, ns) = (c(&q, done.created[0].as_str()), c(&q, done.created[1].as_str()));
    assert_eq!((na.start, ns.start), (S, S));
    assert!(na.link.is_some() && na.link == ns.link, "新的两个是一组");
    assert_eq!(na.link.as_ref(), Some(&done.created[2]));
    assert_ne!(na.link, c(&q, "a").link, "跟原来的不是一组");
}

#[test]
fn paste_from_clipboard_json() {
    let mut p = base();
    p.settings.magnet = false;
    let p = add(&p, "t2", text("x", 6 * S, S, "标题"));
    let board = serde_json::to_value(vec![c(&p, "c2").clone(), c(&p, "x").clone()]).unwrap();
    let op: Op = serde_json::from_value(serde_json::json!({ "op": "paste", "track": "t2", "at": 20 * S, "clips": board })).unwrap();
    let done = apply(&p, std::slice::from_ref(&op)).unwrap();
    let q = ok(&p, std::slice::from_ref(&op));
    let pasted: Vec<&Clip> = done.created.iter().filter(|i| has(&q, i.as_str())).map(|i| c(&q, i.as_str())).collect();
    assert_eq!(pasted.len(), 2);
    let v = pasted.iter().find(|x| matches!(x.source, Source::Video { .. })).unwrap();
    let t = pasted.iter().find(|x| matches!(x.source, Source::Text(_))).unwrap();
    assert_eq!((v.start, t.start), (20 * S, 21 * S), "最早的落在 at，其余保持相对位置");
    assert_eq!(track_of(&q, t.id.as_str()), Id::from("t2"));
    let vt = track_of(&q, v.id.as_str());
    assert!(vt != Id::from("t2") && vt != Id::from("t1"), "文字轨放不了视频：新开一条视频轨");
    let q2 = ok(&q, &[op]);
    assert_eq!(clip_list(&q2).len(), clip_list(&q).len() + 2);
    assert!(err(&p, &[Op::Paste { track: "t2".into(), at: 0, clips: vec![] }]).message.contains("剪贴板"));
    assert_eq!(err(&p, &[Op::Paste { track: "t9".into(), at: 0, clips: vec![text("y", 0, S, "a")] }]).code, ErrorCode::NotFound);
}

#[test]
fn paste_on_magnet_main_inserts_and_others_follow() {
    let p = base();
    let board = vec![vclip("c2", 5 * S, 10 * S, 5 * S), text("x", 6 * S, S, "跟着")];
    let done = apply(&p, &[Op::Paste { track: "t1".into(), at: 6 * S, clips: board.clone() }]).unwrap();
    let q = ok(&p, &[Op::Paste { track: "t1".into(), at: 6 * S, clips: board }]);
    let ids: Vec<&Id> = done.created.iter().filter(|i| has(&q, i.as_str())).collect();
    let v = ids.iter().map(|i| c(&q, i.as_str())).find(|x| matches!(x.source, Source::Video { .. })).unwrap();
    let t = ids.iter().map(|i| c(&q, i.as_str())).find(|x| matches!(x.source, Source::Text(_))).unwrap();
    assert_eq!(track_of(&q, v.id.as_str()), Id::from("t1"));
    assert_eq!(v.start, 5 * S);
    assert_eq!(t.start, 6 * S);
    assert_eq!(c(&q, "c2").start, 10 * S);
}

#[test]
fn paste_compound_gets_fresh_inner_ids() {
    let p = add(&base(), "t2", text("x", 5 * S, S, "a"));
    let p = ok(&p, &[Op::MakeCompound { clips: vec!["c2".into(), "x".into()], id: Some("k".into()) }]);
    let board = vec![c(&p, "k").clone()];
    let done = apply(&p, &[Op::Paste { track: "t1".into(), at: 15 * S, clips: board }]).unwrap();
    let inner = |q: &Project, id: &str| -> Vec<Id> {
        let Source::Compound { tracks } = &c(q, id).source else { panic!() };
        tracks.iter().flat_map(|t| std::iter::once(t.id.clone()).chain(t.clips.iter().map(|c| c.id.clone()))).collect()
    };
    let old = inner(&done.project, "k");
    let new = inner(&done.project, done.created[0].as_str());
    assert!(new.iter().all(|i| !old.contains(i)), "{old:?} {new:?}");
}

#[test]
fn detach_audio_mutes_video_and_links_audio() {
    let p = ok(&base(), &[
        Op::Set { clip: "c2".into(), path: "/audio/volume".into(), value: serde_json::json!(0.5) },
        Op::Set { clip: "c2".into(), path: "/audio/denoise".into(), value: serde_json::json!(true) },
        Op::SetKeyframe { clip: "c2".into(), prop: Prop::Volume, at: 6 * S, value: 0.8, ease: Ease::Linear },
        Op::SetKeyframe { clip: "c2".into(), prop: Prop::Opacity, at: 6 * S, value: 0.8, ease: Ease::Linear },
    ]);
    let op: Op = serde_json::from_str(r#"{"op":"detach_audio","clip":"c2","id":"a2"}"#).unwrap();
    let q = ok(&p, &[op]);
    let (v, a) = (c(&q, "c2"), c(&q, "a2"));
    assert_eq!(track_of(&q, "a2"), Id::from("t3"), "放到空着的音频轨");
    assert_eq!((a.start, a.src_in, a.src_out), (v.start, v.src_in, v.src_out));
    assert!(matches!(&a.source, Source::Audio { path, .. } if path == "a.mp4"));
    assert_eq!((a.audio.volume, a.audio.denoise), (0.5, true));
    assert!(a.keyframes.contains_key(&Prop::Volume) && !a.keyframes.contains_key(&Prop::Opacity));
    assert_eq!(v.audio.volume, 0.0);
    assert!(!v.keyframes.contains_key(&Prop::Volume) && v.keyframes.contains_key(&Prop::Opacity));
    assert!(v.link.is_some() && v.link == a.link);
    assert_eq!(volume_at(v, 6 * S), 0.0);
    let r = ok(&q, &[Op::Delete { clips: vec!["c2".into()], ripple: false }]);
    assert!(!has(&r, "a2"));
    assert!(err(&q, &[Op::DetachAudio { clip: "c2".into(), id: None }]).message.contains("静音"));
    let q2 = add(&q, "t2", text("x", 0, S, "a"));
    assert_eq!(err(&q2, &[Op::DetachAudio { clip: "x".into(), id: None }]).code, ErrorCode::Invalid);
    let p2 = add(&p, "t3", audio("bg", 0, 15 * S));
    let done = apply(&p2, &[Op::DetachAudio { clip: "c2".into(), id: None }]).unwrap();
    ok(&p2, &[Op::DetachAudio { clip: "c2".into(), id: None }]);
    assert_eq!(done.project.tracks.len(), p2.tracks.len() + 1);
}

#[test]
fn squash_makes_several_steps_one_undo() {
    let mut ed = Editor::new(base());
    ed.apply(&[Op::Reverse { clip: "c3".into() }], "倒放").unwrap();
    let mark = ed.depth();
    let before = ed.project.clone();
    ed.apply(&[Op::Split { clip: "c1".into(), at: 2 * S }], "分割").unwrap();
    ed.apply(&[Op::Delete { clips: vec!["c2".into()], ripple: false }], "删除").unwrap();
    ed.apply(&[Op::AddMarker { at: S, label: "x".into(), id: None }], "标记").unwrap();
    let after = ed.project.clone();
    assert!(ed.squash(mark, "一键成片"));
    assert_eq!(ed.depth(), mark + 1);
    assert_eq!(ed.undo().unwrap().as_deref(), Some("一键成片"));
    assert_eq!(ed.project, before);
    assert_eq!(ed.redo().unwrap().as_deref(), Some("一键成片"));
    assert_eq!(ed.project, after);
    assert!(!ed.squash(ed.depth() - 1, "一步不用并"));
    assert_eq!(ed.undo_label(), Some("一键成片"));
}

#[test]
fn setting_the_same_value_is_a_clean_no_op() {
    let p = ok(&base(), &[Op::Set { clip: "c2".into(), path: "/visual/filter".into(), value: serde_json::json!({ "name": "cream", "intensity": 1.0 }) }]);
    let mut ed = Editor::new(p.clone());
    let depth = ed.depth();
    for (path, value) in [
        ("/visual/filter", serde_json::json!({ "name": "cream", "intensity": 1 })),
        ("/visual/transform", serde_json::json!({ "x": 0, "y": 0, "scale_x": 1, "scale_y": 1, "rotation": 0, "flip_h": false, "flip_v": false })),
        ("/visual/opacity", serde_json::json!(1)),
        ("/disabled", serde_json::json!(false)),
        ("/name", serde_json::json!("")),
        ("/visual/mask", serde_json::Value::Null),
    ] {
        ed.apply(&[Op::Set { clip: "c2".into(), path: path.into(), value: value.clone() }], "没变").unwrap_or_else(|e| panic!("{path} = {value}：{e}"));
    }
    assert_eq!(ed.depth(), depth, "没变就不记撤销");
    assert_eq!(ed.project, p);
    for path in ["/visual/bogus", "/visual/filter/bogus", "/bogus"] {
        assert!(err(&p, &[Op::Set { clip: "c2".into(), path: path.into(), value: serde_json::json!(1) }]).message.contains("没有"), "{path}");
    }
}

#[test]
fn rename_marker_keeps_place_and_colour() {
    let mut p = base();
    p.markers.push(Marker { id: "m1".into(), at: 2 * S, label: "旧".into(), color: Some(Color([255, 0, 0, 255])) });
    let op: Op = serde_json::from_str(r#"{"op":"rename_marker","marker":"m1","label":"新的字"}"#).unwrap();
    let q = ok(&p, &[op]);
    assert_eq!(q.markers[0], Marker { label: "新的字".into(), ..p.markers[0].clone() }, "位置、颜色不动");
    assert_eq!(err(&p, &[Op::RenameMarker { marker: "m9".into(), label: "x".into() }]).code, ErrorCode::NotFound);
}

#[test]
fn unknown_op_fields_are_errors_in_plain_chinese() {
    let e = serde_json::from_str::<Op>(r#"{"op":"delete","clips":["c1"],"rippl":true}"#).unwrap_err().to_string();
    assert!(e.contains("delete 没有 rippl 这一项，是不是 ripple？") && e.contains("它认得：clips、ripple"), "{e}");
    let e = serde_json::from_value::<Op>(serde_json::json!({ "op": "reverse", "clip": "c1", "speed": 2 })).unwrap_err().to_string();
    assert!(e.starts_with("reverse 没有 speed 这一项（它认得：clip）"), "差得远不瞎猜：{e}");
    assert!(serde_json::from_str::<Vec<Op>>(r#"[{"op":"split","clip":"c1","at":1},{"op":"split","clip":"c1","at":2,"rippel":true}]"#).is_err());
    assert!(serde_json::from_str::<Op>(r#"{"op":"delete","clips":["c1"],"ripple":true}"#).is_ok());
    assert!(serde_json::from_str::<Op>(r#"{"op":"nope"}"#).unwrap_err().to_string().contains("nope"));
    let mut ed = Editor::new(base());
    ed.apply(&[Op::Split { clip: "c1".into(), at: 2 * S }], "分割").unwrap();
    let (undo, _) = ed.history();
    let saved = serde_json::to_string(undo).unwrap();
    let back: Vec<yunxin_core::history::Step> = serde_json::from_str(&saved).unwrap();
    assert_eq!(back, undo);
}

#[test]
fn text_wrap_width_is_optional_validated_and_undoable() {
    let p = add(&base(), "t2", text("x1", S, 2 * S, "这是一段会自动换行的文字"));
    let width = |value| Op::Set { clip: "x1".into(), path: "/source/max_width".into(), value };
    for bad in [0.0, -0.1, 1.01] {
        err(&p, &[width(bad.into())]);
    }
    for fraction in [0.125, 1.0] {
        let q = ok(&p, &[width(fraction.into())]);
        let Source::Text(content) = &c(&q, "x1").source else { unreachable!() };
        assert_eq!(content.max_width, Some(fraction));
        let reset = ok(&q, &[width(serde_json::Value::Null)]);
        assert_eq!(c(&reset, "x1").source, c(&p, "x1").source);
    }
}

#[test]
fn trim_slow_head_keeps_neighbor_transition_and_round_trips() {
    for reverse in [false, true] {
        for magnet in [false, true] {
            let mut p = Project::new(1080, 1920, Fps::new(30, 1));
            p.settings.magnet = magnet;
            let mut first = vclip("slow", 0, S, 800_000);
            first.speed = Speed::Constant(0.25);
            first.reverse = reverse;
            let mut next = vclip("next", first.end(), 0, S);
            next.transition = Some(Transition { kind: "dissolve".into(), duration: 500_000 });
            p.tracks[0].clips = vec![first.clone(), next];
            let q = ok(&p, &[Op::CutRange { start: 0, end: 33_334 }]);
            let slow = c(&q, "slow");
            assert_eq!((slow.start, slow.end()), (0, first.end() - 33_334));
            assert_eq!(slow.end(), c(&q, "next").start);
            assert_eq!(c(&q, "next").transition, c(&p, "next").transition);
            for t in [0, S, 2 * S, slow.end() - 1] {
                assert!(slow.moment_at(t).abs_diff(first.moment_at(t + 33_334)) <= 1);
            }
            assert_eq!(Project::from_json(&q.to_json()).unwrap(), q);
        }
    }
}

#[test]
fn replace_reverse_speed_clip_with_photo_keeps_visual_key_times() {
    let mut p = base();
    let v = &mut p.tracks[0].clips[1];
    v.speed = Speed::Constant(2.0);
    v.reverse = true;
    p.settings.magnet = false;
    let p = ok(&p, &[Op::SetKeyframe { clip: "c2".into(), prop: Prop::X, at: 6 * S, value: 0.25, ease: Ease::Linear }]);
    let q = ok(&p, &[Op::ReplaceSource { clip: "c2".into(), source: Source::Image { path: "i.png".into() } }]);
    let v = c(&q, "c2");
    assert_eq!(v.end(), c(&p, "c2").end());
    assert_eq!(v.time_of_moment(v.keyframes[&Prop::X][0].at), Some(6 * S));
}

#[test]
fn breaking_slow_compounds_keeps_distinct_ids_and_cut_boundaries() {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    p.settings.magnet = false;
    let mut slow = vclip("slow", 0, 0, S);
    slow.speed = Speed::Constant(0.25);
    p.tracks[0].clips.push(slow);
    let p = ok(&p, &[Op::MakeCompound { clips: vec!["slow".into()], id: Some("k".into()) }]);
    let at = 33_334;
    for op in [
        Op::CutRange { start: 0, end: at },
        Op::CutRange { start: at, end: 2 * at + 1 },
        Op::OverwriteClip { track: "t1".into(), at, clip: vclip("ov", 0, 0, at + 1) },
        Op::InsertClip { track: "t1".into(), at, clip: vclip("in", 0, 0, at + 1) },
        Op::Split { clip: "k".into(), at },
    ] {
        let q = ok(&p, &[op]);
        let open = q.tracks[0].clips.iter().filter(|c| matches!(c.source, Source::Compound { .. }))
            .map(|c| Op::BreakCompound { clip: c.id.clone() }).collect::<Vec<_>>();
        let restored = ok(&q, &open);
        let bounds = |p: &Project| p.tracks[0].clips.iter().map(|c| (c.start, c.end())).collect::<Vec<_>>();
        assert_eq!(bounds(&restored), bounds(&q));
        assert_eq!(restored.tracks.len(), 1);
    }
}

#[test]
fn photo_replacement_preserves_interpolation_across_curve_cut() {
    for reverse in [false, true] {
        let mut p = base();
        let mut v = vclip("v", 0, S, 10 * S);
        v.speed = Speed::Curve(vec![[0.0, 1.0], [0.5, 1.0], [1.0, 1.0]]);
        v.reverse = reverse;
        p.tracks[0].clips = vec![v];
        let p = ok(&p, &[
            Op::SetKeyframe { clip: "v".into(), prop: Prop::X, at: 0, value: 0.0, ease: Ease::Linear },
            Op::SetKeyframe { clip: "v".into(), prop: Prop::X, at: 10 * S, value: 100.0, ease: Ease::Linear },
            Op::Split { clip: "v".into(), at: 5 * S },
        ]);
        let ops = p.tracks[0].clips.iter().map(|c| Op::ReplaceSource {
            clip: c.id.clone(), source: Source::Image { path: "photo.png".into() },
        }).collect::<Vec<_>>();
        let q = ok(&p, &ops);
        let x = |p: &Project, at| layers_at(p, at)[0].visual.transform.x;
        assert_eq!(x(&q, 5 * S), 50.0);
        for at in [0, S, 5 * S - 1, 5 * S, 7 * S, 10 * S - 1] {
            assert_eq!(x(&q, at), x(&p, at));
        }
    }
}

fn nested_pair() -> Project {
    let p = ok(&base(), &[Op::AddTimeline { name: None, id: Some("b".into()) }]);
    let p = ok(&p, &[
        Op::AddClip { track: p.tracks[0].id.clone(), clip: vclip("b1", 0, 0, 4 * S) },
        Op::AddClip { track: p.tracks[0].id.clone(), clip: vclip("b2", 4 * S, 0, 4 * S) },
        Op::Link { clips: vec!["b1".into(), "b2".into()] },
        Op::SwitchTimeline { timeline: p.timelines[0].id.clone() },
    ]);
    ok(&p, &[Op::NestTimeline { timeline: "b".into(), track: None, at: 15 * S, id: Some("nest".into()) }])
}

#[test]
fn break_nested_timeline_reports_visible_ids_and_groups() {
    let p = nested_pair();
    let done = apply(&p, &[Op::BreakCompound { clip: "nest".into() }]).unwrap();
    let pieces = &done.project.tracks[0].clips[3..];
    assert_eq!(pieces.len(), 2);
    assert_eq!(pieces[0].link, pieces[1].link);
    assert_eq!(done.created.len(), 3);
    for id in [&pieces[0].id, &pieces[1].id, pieces[0].link.as_ref().unwrap()] {
        assert!(done.created.contains(id));
    }
}

#[test]
fn detached_timeline_halves_remain_independent() {
    let p = nested_pair();
    let p = ok(&p, &[Op::Split { clip: "nest".into(), at: 17 * S }, Op::RemoveTimeline { timeline: "b".into() }]);
    let p = Project::from_json(&p.to_json()).unwrap();
    let right = p.tracks[0].clips[4].id.clone();
    let q = ok(&p, &[Op::BreakCompound { clip: "nest".into() }, Op::BreakCompound { clip: right }]);
    let pieces = &q.tracks[0].clips[3..];
    assert_eq!(pieces.len(), 3);
    assert_ne!(pieces[0].id, pieces[1].id);
    assert_ne!(pieces[0].link, pieces[1].link);
    assert_eq!(pieces[1].link, pieces[2].link);
}

#[test]
fn exhausted_ids_fail_without_mutating_the_project() {
    let mut p = base();
    p.next_id = u64::MAX - 1;
    let before = p.clone();
    assert!(apply(&p, &[Op::AddTimeline { name: None, id: None }]).is_err());
    assert!(p.push_timeline("第二条", base()).is_err());
    assert_eq!(p, before);
}

#[test]
fn freeze_keeps_mosaic_and_replace_keeps_the_need() {
    let face = MaskRegion { x: 0.4, y: 0.3, w: 0.2, h: 0.3, oval: true };
    let plate = MaskRegion { x: 0.05, y: 0.7, w: 0.3, h: 0.1, oval: false };
    let mut frames = vec![vec![]; 150];
    for k in [4, 10, 16, 29] {
        frames[k] = vec![face];
    }
    frames[10].push(plate);
    let plan = FaceMask { from: 0, fps: 30.0, cell: 0.05, frames, ok: true, faces: true, picks: vec![MaskPick { at: 3 * S, x: 0.1, y: 0.7, w: 0.2, h: 0.1 }], ..Default::default() };
    let p = ok(&base(), &[Op::Set { clip: "c1".into(), path: "/face_mask".into(), value: serde_json::to_value(&plan).unwrap() }]);
    for (ms, k) in [(120, 4), (320, 10), (520, 16), (960, 29)] {
        let q = ok(&p, &[Op::Freeze { clip: "c1".into(), at: ms * 1000, duration: 2 * S, id: Some("fz".into()) }]);
        let fz = c(&q, "fz");
        for t in [fz.start, fz.start + S, fz.end() - 1] {
            let l = layers_at(&q, t).into_iter().find(|l| l.clip.as_str() == "fz").unwrap();
            assert_eq!(l.mosaic, plan.frames[k], "{ms} 毫秒定格、片子 {t} 微秒处挡的不是第 {k} 帧");
        }
    }
    let q = ok(&p, &[Op::Freeze { clip: "c1".into(), at: 320_000, duration: 2 * S, id: Some("fz".into()) }]);
    let m = c(&q, "fz").face_mask.clone().unwrap();
    assert!(m.faces && m.ok && m.from == 320_000 && m.frames == vec![vec![face, plate]]);
    assert_eq!(m.picks, vec![MaskPick { at: 320_000, x: plate.x, y: plate.y, w: plate.w, h: plate.h }]);
    let off = ok(&q, &[Op::Set { clip: "fz".into(), path: "/face_mask".into(), value: serde_json::Value::Null }]);
    assert!(layers_at(&off, 320_000 + S).into_iter().find(|l| l.clip.as_str() == "fz").unwrap().mosaic.is_empty());
    let late = FaceMask { from: 40_000, frames: plan.frames[1..30].to_vec(), ..plan.clone() };
    for at in [120_000, 990_000, S] {
        assert_eq!(late.still_at(at, Some(S)).frames, vec![vec![face]], "{at} 微秒定格挡错了帧");
    }
    let short = FaceMask { frames: plan.frames[..3].to_vec(), ..plan.clone() };
    let q = ok(&p, &[Op::Set { clip: "c1".into(), path: "/face_mask".into(), value: serde_json::to_value(&short).unwrap() }, Op::Freeze { clip: "c1".into(), at: 120_000, duration: 2 * S, id: Some("fz".into()) }]);
    let m = c(&q, "fz").face_mask.clone().unwrap();
    assert!(m.faces && !m.ok && m.frames.is_empty() && m.picks.is_empty());
    let q = ok(&p, &[Op::ReplaceSource { clip: "c1".into(), source: video("b.mp4") }]);
    let m = c(&q, "c1").face_mask.clone().unwrap();
    assert!(m.faces && !m.ok && m.frames.is_empty() && m.picks.is_empty());
    let fz = ok(&p, &[Op::Freeze { clip: "c1".into(), at: 320_000, duration: 2 * S, id: Some("fz".into()) }]);
    let manual = ok(&base(), &[Op::Set { clip: "c1".into(), path: "/face_mask".into(), value: serde_json::to_value(FaceMask { faces: false, ..plan.clone() }).unwrap() }]);
    let empty = ok(&base(), &[Op::Set { clip: "c1".into(), path: "/face_mask".into(), value: serde_json::to_value(FaceMask { frames: vec![vec![]; 150], picks: vec![], ..plan.clone() }).unwrap() }]);
    let photo = Source::Image { path: "p.png".into() };
    for (q, id) in [(&p, "c1"), (&manual, "c1"), (&empty, "c1"), (&fz, "fz")] {
        let e = err(q, &[Op::ReplaceSource { clip: id.into(), source: photo.clone() }]);
        assert!(e.message.contains("先去掉这段的打码"), "{}", e.message);
    }
    let q = ok(&p, &[Op::Set { clip: "c1".into(), path: "/face_mask".into(), value: serde_json::Value::Null }, Op::ReplaceSource { clip: "c1".into(), source: photo }]);
    assert!(c(&q, "c1").face_mask.is_none() && c(&q, "c1").source.is_still());
}
