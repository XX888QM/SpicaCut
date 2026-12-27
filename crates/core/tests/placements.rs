use serde_json::json;
use yunxin_core::*;

fn base() -> Project {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    let mut sound = Track::new("sound".into(), TrackKind::Audio);
    sound.clips.push(Clip::new("song".into(), Source::Audio { path: "song.wav".into(), duration: Some(9 * SECOND), stream: None }, SECOND, SECOND, 6 * SECOND));
    p.tracks.push(sound);
    p.tracks[0].clips.push(Clip::new("v".into(), Source::Video { path: "v.mp4".into(), duration: Some(12 * SECOND) }, 0, SECOND, 7 * SECOND));
    p
}

#[test]
fn overwrite_preserves_outside_both_edges_and_is_atomic() {
    let mut p = base();
    let op = Op::OverwriteClip { track: "t1".into(), at: 2 * SECOND, clip: Clip::new("new".into(), Source::Image { path: "image.png".into() }, 0, 0, SECOND) };
    let result = apply(&p, std::slice::from_ref(&op)).unwrap();
    let v = &result.project.tracks[0].clips;
    assert_eq!(v.iter().map(|c| (c.start, c.src_in, c.src_out)).collect::<Vec<_>>(), [(0, SECOND, 3 * SECOND), (2 * SECOND, 0, SECOND), (3 * SECOND, 4 * SECOND, 7 * SECOND)]);
    assert_eq!(result.project.tracks[1], p.tracks[1]);
    assert_eq!(apply(&result.project, &result.inverse).unwrap().project, p);
    p.tracks[0].locked = true;
    assert!(apply(&p, &[op]).is_err());
    assert_eq!(p.tracks[0].clips.len(), 1);
}

#[test]
fn move_recolor_and_height_survive_round_trip_and_undo() {
    let p = base();
    let height = |h| Op::SetTrack { track: "sound".into(), path: "/height".into(), value: json!(h) };
    assert!(apply(&p, &[height(161)]).is_err());
    let result = apply(&p, &[
        Op::AddMarker { id: Some("pin".into()), label: "开头".into(), at: SECOND },
        Op::SetMarker { marker: "pin".into(), at: Some(3 * SECOND), color: Some(Color::WHITE) },
        height(73),
    ]).unwrap();
    let q: Project = serde_json::from_value(json!(result.project)).unwrap();
    assert_eq!(q.tracks[1].height, Some(73));
    assert_eq!(q.markers[0], Marker { id: "pin".into(), label: "开头".into(), at: 3 * SECOND, color: Some(Color::WHITE) });
    assert_eq!(apply(&q, &result.inverse).unwrap().project, p);
}

#[test]
fn beats_follow_their_half_after_split_move_trim_and_reverse() {
    let mut p = base();
    p.meta.insert("beats".into(), json!({"marks":[{"id":"beat-a","src":"song.wav","at":2000000},{"id":"beat-b","src":"song.wav","at":5000000}]}).to_string());
    for (id, at) in [("beat-a", 2), ("beat-b", 5), ("user", 5)] {
        p.markers.push(Marker { id: id.into(), label: "节拍".into(), at: at * SECOND, ..Default::default() });
    }
    let split = apply(&p, &[Op::Split { clip: "song".into(), at: 3 * SECOND }]).unwrap();
    let right = split.created[0].clone();
    let moved = apply(&split.project, &[Op::Move { clip: right.clone(), start: 7 * SECOND, track: None }]).unwrap();
    assert_eq!(moved.project.markers.iter().map(|m| (m.id.as_str(), m.at)).collect::<Vec<_>>(), [("beat-a", 2 * SECOND), ("user", 5 * SECOND), ("beat-b", 9 * SECOND)]);
    let rev = apply(&moved.project, &[Op::Reverse { clip: right.clone() }]).unwrap();
    assert_eq!(rev.project.markers[2].at, 8 * SECOND);
    let trimmed = apply(&moved.project, &[Op::Trim { clip: right, edge: Edge::End, to: 8 * SECOND, ripple: false }]).unwrap();
    assert_eq!(trimmed.project.markers.len(), 2);
    assert_eq!(apply(&trimmed.project, &trimmed.inverse).unwrap().project, moved.project);
}

#[test]
fn clear_all_volume_points_after_split_without_touching_the_other_half() {
    let mut p = base();
    p.tracks[1].clips[0].start = 0;
    p.tracks[1].clips[0].src_in = 0;
    p.tracks[1].clips[0].src_out = 4 * SECOND;
    let set = |at, value| Op::SetKeyframe { clip: "song".into(), prop: Prop::Volume, at, value, ease: Ease::Linear };
    let split = apply(&p, &[set(SECOND, 1.0), set(3 * SECOND, 0.125), Op::Split { clip: "song".into(), at: 2 * SECOND }]).unwrap();
    let right = split.created[0].clone();
    let before = query::volume_at(&split.project.tracks[1].clips[1], 2 * SECOND);
    let cleared = apply(&split.project, &[
        Op::Set { clip: right.clone(), path: "/keyframes/volume".into(), value: json!([]) },
        Op::Set { clip: right, path: "/audio/volume".into(), value: json!(0.421875) },
    ]).unwrap();
    let cs = &cleared.project.tracks[1].clips;
    assert_eq!(cs[0].keyframes[&Prop::Volume].len(), 2);
    assert!(!cs[1].keyframes.contains_key(&Prop::Volume));
    assert!((cs[1].audio.volume - before).abs() < 1e-8);
    assert_eq!(apply(&cleared.project, &cleared.inverse).unwrap().project, split.project);
}
