
use serde_json::json;
use yunxin_core::*;

const S: Us = SECOND;

fn vclip(id: &str, start: Us, len: Us) -> Clip {
    Clip::new(id.into(), Source::Video { path: "a.mp4".into(), duration: Some(60 * S) }, start, 0, len)
}
fn ok(p: &Project, ops: &[Op]) -> Project {
    let done = apply(p, ops).unwrap_or_else(|e| panic!("操作失败：{e}"));
    let back = apply(&done.project, &done.inverse).expect("撤销失败");
    assert_eq!(&back.project, p, "撤销后跟原来不一样");
    let again = apply(&back.project, &back.inverse).expect("重做失败");
    assert_eq!(again.project, done.project, "重做后不一样");
    done.project
}
fn err(p: &Project, ops: &[Op]) -> Error {
    apply(p, ops).err().unwrap_or_else(|| panic!("应该失败：{ops:?}"))
}
fn op(v: serde_json::Value) -> Op {
    serde_json::from_value(v).unwrap()
}
fn main_id(p: &Project) -> Id {
    p.tracks.iter().find(|t| t.main).unwrap().id.clone()
}
fn clips(p: &Project) -> Vec<String> {
    p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.0.clone()).collect()
}
fn names(p: &Project) -> Vec<(String, bool)> {
    p.timelines.iter().map(|t| (t.name.clone(), t.body.is_none())).collect()
}
fn active(p: &Project) -> Id {
    p.timelines[p.active_timeline().unwrap()].id.clone()
}
fn base() -> Project {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    p.name = "草稿".into();
    p.tracks[0].clips = vec![vclip("c1", 0, 10 * S)];
    p.markers.push(Marker { id: "m1".into(), at: S, label: "看这里".into(), color: None });
    p.cover = Some(Cover { at: Some(2 * S), ..Default::default() });
    p.next_id = 10;
    p
}

#[test]
fn 老草稿照旧打开_不写时间线表() {
    let p = base();
    let text = p.to_json();
    assert!(!text.contains("timelines"), "只有一条时，存盘不多写东西");
    let back = Project::from_json(&text).unwrap();
    assert_eq!(back, p);
    assert!(back.timelines.is_empty() && back.active_timeline().is_none());
    let old = json!({ "version": 1, "name": "旧", "stage": { "width": 1080, "height": 1920 }, "tracks": [{ "id": "t1", "kind": "video", "main": true, "clips": [{ "id": "c1", "source": { "type": "image", "path": "a.png" }, "start": 0, "src_out": 1000000 }] }] });
    let q = Project::from_json(&old.to_string()).unwrap();
    assert!(q.timelines.is_empty() && q.tracks[0].clips[0].timeline.is_none());
}

#[test]
fn 新建空白时间线_切过去_撤销回到老样子() {
    let p = base();
    let done = apply(&p, &[op(json!({ "op": "add_timeline" }))]).unwrap();
    let q = ok(&p, &[op(json!({ "op": "add_timeline" }))]);
    assert_eq!(names(&q), [("时间线01".to_string(), false), ("时间线02".to_string(), true)]);
    assert_eq!(done.created, vec![active(&q)], "created 里是新时间线的 id");
    assert_eq!((q.stage.clone(), q.settings), (p.stage.clone(), p.settings));
    assert_eq!(q.tracks.len(), 1);
    assert!(q.tracks[0].main && q.tracks[0].clips.is_empty() && q.markers.is_empty() && q.cover.is_none());
    let first = q.timelines[0].body.as_ref().unwrap();
    assert_eq!((first.tracks.clone(), first.markers.clone(), first.cover.clone()), (p.tracks.clone(), p.markers.clone(), p.cover.clone()));
    let mut ed = Editor::new(p.clone());
    ed.apply(&[op(json!({ "op": "add_timeline", "name": "  竖版\n预告 " }))], "新建时间线").unwrap();
    assert_eq!(ed.project.timelines[1].name, "竖版 预告", "名字一行、去掉多的空白");
    ed.undo().unwrap();
    assert_eq!(ed.project, p);
    let r = ok(&q, &[op(json!({ "op": "rename_timeline", "timeline": q.timelines[0].id, "name": "时间线03" })), op(json!({ "op": "add_timeline" }))]);
    assert_eq!(r.timelines[2].name, "时间线04");
}

#[test]
fn 两条来回切_各改各的_撤销跨过切换() {
    let mut ed = Editor::new(base());
    ed.apply(&[op(json!({ "op": "add_timeline", "id": "tlB" }))], "新建").unwrap();
    let a = ed.project.timelines[0].id.clone();
    let tb = main_id(&ed.project);
    ed.apply(&[Op::AddClip { track: tb.clone(), clip: vclip("b1", 0, 4 * S) }, Op::AddMarker { at: S, label: "B".into(), id: Some("mB".into()) }], "B 放片段").unwrap();
    ed.apply(&[Op::SetProject { path: "/stage/width".into(), value: json!(1920) }, Op::SetProject { path: "/stage/height".into(), value: json!(1080) }], "B 横屏").unwrap();
    ed.apply(&[Op::SwitchTimeline { timeline: a.clone() }], "切到 A").unwrap();
    assert_eq!(clips(&ed.project), ["c1"]);
    assert_eq!((ed.project.stage.width, ed.project.markers[0].id.0.as_str(), ed.project.cover.as_ref().unwrap().at), (1080, "m1", Some(2 * S)));
    assert_eq!(query::duration(&ed.project), 10 * S, "片长、导出读的都是眼前这条");
    ed.apply(&[Op::Split { clip: "c1".into(), at: 5 * S }], "切").unwrap();
    ed.apply(&[Op::SwitchTimeline { timeline: "tlB".into() }], "切到 B").unwrap();
    assert_eq!(clips(&ed.project), ["b1"]);
    assert_eq!((ed.project.stage.width, ed.project.markers.len()), (1920, 1));
    assert_eq!(ed.undo().unwrap().as_deref(), Some("切到 B"));
    assert_eq!((active(&ed.project), clips(&ed.project).len()), (a.clone(), 2));
    ed.undo().unwrap();
    assert_eq!(clips(&ed.project), ["c1"]);
    ed.undo().unwrap();
    assert_eq!((active(&ed.project).0.as_str(), clips(&ed.project)), ("tlB", vec!["b1".to_string()]));
    ed.redo().unwrap();
    ed.redo().unwrap();
    ed.redo().unwrap();
    assert_eq!((active(&ed.project).0.as_str(), clips(&ed.project)), ("tlB", vec!["b1".to_string()]));
    ed.apply(&[Op::SwitchTimeline { timeline: a }], "切到 A").unwrap();
    assert_eq!(clips(&ed.project).len(), 2, "A 上切的那刀重做回来了");
    let depth = ed.depth();
    let me = active(&ed.project);
    ed.apply(&[Op::SwitchTimeline { timeline: me }], "原地").unwrap();
    assert_eq!(ed.depth(), depth);
}

#[test]
fn 删不在眼前的_删眼前的_最后一条不能删() {
    let p = ok(&base(), &[op(json!({ "op": "add_timeline", "id": "tlB" })), op(json!({ "op": "add_timeline", "id": "tlC" }))]);
    let a = p.timelines[0].id.clone();
    assert_eq!(active(&p).0, "tlC");
    let q = ok(&p, &[Op::RemoveTimeline { timeline: "tlB".into() }]);
    assert_eq!(q.timelines.iter().map(|t| t.id.0.as_str()).collect::<Vec<_>>(), [a.0.as_str(), "tlC"]);
    assert_eq!(active(&q).0, "tlC");
    let r = ok(&q, &[Op::RemoveTimeline { timeline: "tlC".into() }]);
    assert_eq!((r.timelines.len(), active(&r)), (1, a.clone()));
    assert_eq!(clips(&r), ["c1"]);
    let s = ok(&p, &[Op::SwitchTimeline { timeline: "tlB".into() }, Op::RemoveTimeline { timeline: "tlB".into() }]);
    assert_eq!(active(&s).0, "tlC");
    assert!(err(&r, &[Op::RemoveTimeline { timeline: a }]).message.contains("只剩这一条"));
    assert_eq!(err(&r, &[Op::RemoveTimeline { timeline: "nope".into() }]).code, ErrorCode::NotFound);
}

#[test]
fn 复制时间线_id全换新_编组还在一起() {
    let mut p = base();
    p.tracks.push(Track::new("t2".into(), TrackKind::Text));
    let mut tx = Clip::new("x1".into(), Source::Text(Box::new(TextContent { text: "字".into(), ..Default::default() })), 0, 0, 2 * S);
    tx.link = Some("g1".into());
    p.tracks[1].clips.push(tx);
    p.tracks[0].clips[0].link = Some("g1".into());
    let q = ok(&p, &[Op::DuplicateTimeline { timeline: None, name: None, id: None }]);
    assert_eq!(names(&q), [("时间线01".to_string(), false), ("时间线01 副本".to_string(), true)]);
    let orig = q.timelines[0].body.as_ref().unwrap();
    let ids_a: Vec<&Id> = orig.tracks.iter().flat_map(|t| std::iter::once(&t.id).chain(t.clips.iter().map(|c| &c.id))).chain(orig.markers.iter().map(|m| &m.id)).collect();
    for t in &q.tracks {
        assert!(!ids_a.contains(&&t.id));
        for c in &t.clips {
            assert!(!ids_a.contains(&&c.id), "{} 跟原来那条重了", c.id);
        }
    }
    assert_eq!(q.tracks.iter().map(|t| t.clips.len()).collect::<Vec<_>>(), [1, 1]);
    assert_eq!(q.tracks[0].clips[0].source, p.tracks[0].clips[0].source);
    assert_eq!((q.markers.len(), q.cover.clone()), (1, p.cover.clone()), "标记、封面一起复制");
    let (l0, l1) = (q.tracks[0].clips[0].link.clone(), q.tracks[1].clips[0].link.clone());
    assert!(l0.is_some() && l0 == l1 && l0 != Some("g1".into()), "编组换了新号还是一组");
    let first = q.timelines[0].id.clone();
    let r = ok(&q, &[Op::DuplicateTimeline { timeline: Some(first), name: None, id: None }]);
    assert_eq!(r.timelines[2].name, "时间线01 副本 02");
    let s = ok(&r, &[Op::Delete { clips: vec![r.tracks[0].clips[0].id.clone()], ripple: false }]);
    assert_eq!(s.timelines[0].body.as_ref().unwrap().tracks[0].clips.len(), 1);
}

#[test]
fn id在整个草稿里不重复() {
    let p = ok(&base(), &[op(json!({ "op": "add_timeline", "id": "tlB" }))]);
    let tb = main_id(&p);
    assert!(err(&p, &[Op::AddClip { track: tb.clone(), clip: vclip("c1", 0, S) }]).message.contains("已经有了"));
    assert!(err(&p, &[Op::AddMarker { at: 0, label: String::new(), id: Some("m1".into()) }]).message.contains("已经有了"));
    let q = ok(&p, &[Op::AddClip { track: tb, clip: vclip("", 0, S) }]);
    let new = &q.tracks[0].clips[0].id;
    assert!(!["c1", "m1", "tlB"].contains(&new.0.as_str()));
    assert!(err(&q, &[op(json!({ "op": "add_timeline", "id": "c1" }))]).message.contains("已经有了"), "时间线 id 也不能撞片段");
    let mut bad = serde_json::to_value(&q).unwrap();
    bad["tracks"][0]["clips"][0]["id"] = json!("c1");
    assert!(Project::from_json(&bad.to_string()).unwrap_err().message.contains("别的时间线"));
    let mut two = serde_json::to_value(&q).unwrap();
    two["timelines"][0]["body"] = serde_json::Value::Null;
    assert!(Project::from_json(&two.to_string()).unwrap_err().message.contains("正好一条"));
}

#[test]
fn 改名_调顺序_最多二十条() {
    let p = base();
    let q = ok(&p, &[Op::RenameTimeline { timeline: None, name: "横版".into() }]);
    assert_eq!(names(&q), [("横版".to_string(), true)]);
    assert!(err(&q, &[Op::RenameTimeline { timeline: None, name: " \n ".into() }]).message.contains("名字"));
    let long = ok(&q, &[Op::RenameTimeline { timeline: None, name: "长".repeat(50) }]);
    assert_eq!(long.timelines[0].name.chars().count(), 40);
    let r = ok(&q, &[op(json!({ "op": "add_timeline", "name": "竖版", "id": "tlB" })), op(json!({ "op": "add_timeline", "name": "预告", "id": "tlC" }))]);
    let s = ok(&r, &[Op::MoveTimeline { timeline: "tlC".into(), to: 0 }]);
    assert_eq!(s.timelines.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["预告", "横版", "竖版"]);
    assert_eq!(active(&s).0, "tlC");
    let mut t = q.clone();
    for _ in 1..timelines::TIMELINES_MAX {
        t = apply(&t, &[Op::AddTimeline { name: None, id: None }]).unwrap().project;
    }
    assert_eq!(t.timelines.len(), 20);
    assert!(err(&t, &[Op::AddTimeline { name: None, id: None }]).message.contains("最多 20"));
    assert!(err(&t, &[Op::DuplicateTimeline { timeline: None, name: None, id: None }]).message.contains("最多 20"));
}

#[test]
fn 一条时间线放进另一条_改了切回来跟着变_不能套圈() {
    let mut ed = Editor::new(base());
    ed.apply(&[op(json!({ "op": "add_timeline", "name": "片头", "id": "tlB" }))], "新建").unwrap();
    let tb = main_id(&ed.project);
    ed.apply(&[Op::AddClip { track: tb, clip: vclip("b1", 0, 4 * S) }], "放").unwrap();
    let a = ed.project.timelines[0].id.clone();
    ed.apply(&[Op::SwitchTimeline { timeline: a.clone() }], "切到 A").unwrap();
    let p = ed.project.clone();
    let q = ok(&p, &[op(json!({ "op": "nest_timeline", "timeline": "tlB", "at": 10 * S, "id": "n1" }))]);
    let n = query::find_clip(&q, &"n1".into()).unwrap().1;
    assert_eq!((n.start, n.len(), n.timeline.clone(), n.name.as_str()), (10 * S, 4 * S, Some("tlB".into()), "片头"));
    let Source::Compound { tracks } = &n.source else { panic!("放进来的是复合片段") };
    assert_eq!(tracks[0].clips[0].id.0, "b1");
    assert_eq!(query::duration(&q), 14 * S);
    let layers = query::layers_at(&q, 12 * S);
    assert!(layers.iter().any(|l| l.children.iter().any(|c| c.clip.0 == "b1")), "合成器拿得到里面的画面");
    ed.apply(&[op(json!({ "op": "nest_timeline", "timeline": "tlB", "at": 10 * S, "id": "n1" }))], "放进来").unwrap();
    ed.apply(&[Op::SwitchTimeline { timeline: "tlB".into() }], "切到 B").unwrap();
    let tb = main_id(&ed.project);
    ed.apply(&[Op::AddClip { track: tb, clip: vclip("b2", 4 * S, 2 * S) }], "加长").unwrap();
    let e = ed.apply(&[Op::NestTimeline { timeline: a.clone(), track: None, at: 0, id: None }], "套圈").unwrap_err();
    assert!(e.message.contains("套成圈"), "{}", e.message);
    assert!(ed.apply(&[Op::NestTimeline { timeline: "tlB".into(), track: None, at: 0, id: None }], "自己").unwrap_err().message.contains("自己"));
    let view = ed.project.timeline_project(&a).unwrap();
    let n = query::find_clip(&view, &"n1".into()).unwrap().1;
    let Source::Compound { tracks } = &n.source else { panic!() };
    assert_eq!(tracks[0].clips.len(), 2, "导出别的时间线时，里面放着的眼前这条是最新的");
    assert!(view.timelines.is_empty() && clips(&view).contains(&"c1".to_string()));
    ed.apply(&[Op::SwitchTimeline { timeline: a.clone() }], "切到 A").unwrap();
    let n = query::find_clip(&ed.project, &"n1".into()).unwrap().1;
    let Source::Compound { tracks } = &n.source else { panic!() };
    assert_eq!(tracks[0].clips.len(), 2, "切回 A，放着的 B 是新的");
    assert_eq!(n.len(), 4 * S, "片段长度不自己变（现版也是），要长自己拉");
    ed.apply(&[Op::SwitchTimeline { timeline: "tlB".into() }], "切到 B").unwrap();
    ed.apply(&[Op::Delete { clips: vec!["b1".into(), "b2".into()], ripple: false }, Op::AddClip { track: main_id(&ed.project), clip: vclip("b3", 0, S) }], "改短").unwrap();
    ed.apply(&[Op::SwitchTimeline { timeline: a.clone() }], "切到 A").unwrap();
    let holder = query::find_clip(&ed.project, &"n1".into()).unwrap().1.clone();
    ed.apply(&[Op::SwitchTimeline { timeline: "tlB".into() }], "切到 B").unwrap();
    let mut fake = holder.clone();
    fake.timeline = Some(a.clone());
    let tb = main_id(&ed.project);
    assert!(ed.apply(&[Op::Paste { track: tb, at: 0, clips: vec![fake] }], "粘").unwrap_err().message.contains("它自己"));
    ed.apply(&[Op::RemoveTimeline { timeline: "tlB".into() }], "删 B").unwrap();
    let n = query::find_clip(&ed.project, &"n1".into()).unwrap().1;
    assert!(n.timeline.is_none() && matches!(&n.source, Source::Compound { tracks } if tracks[0].clips[0].id.0 == "b3"));
    while ed.undo().unwrap().is_some() {}
    assert_eq!(ed.project, base());
}

#[test]
fn 拆开放进来的时间线_id换新() {
    let p = ok(&base(), &[op(json!({ "op": "add_timeline", "id": "tlB" }))]);
    let p = ok(&p, &[Op::AddClip { track: main_id(&p), clip: vclip("b1", 0, 3 * S) }]);
    let a = p.timelines[0].id.clone();
    let p = ok(&p, &[Op::SwitchTimeline { timeline: a }]);
    let p = ok(&p, &[Op::NestTimeline { timeline: "tlB".into(), track: None, at: 10 * S, id: Some("n1".into()) }]);
    let q = ok(&p, &[Op::BreakCompound { clip: "n1".into() }]);
    let ids = clips(&q);
    assert_eq!(ids.len(), 2);
    assert!(!ids.contains(&"b1".to_string()), "拆出来的不能跟 B 里的 b1 同 id");
}

#[test]
fn 存盘再打开_撤销历史接着用() {
    let mut ed = Editor::new(base());
    ed.apply(&[op(json!({ "op": "add_timeline", "name": "竖版", "id": "tlB" }))], "新建").unwrap();
    let tb = main_id(&ed.project);
    ed.apply(&[Op::AddClip { track: tb, clip: vclip("b1", 0, 4 * S) }], "放").unwrap();
    let a = ed.project.timelines[0].id.clone();
    ed.apply(&[Op::SwitchTimeline { timeline: a.clone() }], "切到 A").unwrap();
    let dir = std::env::temp_dir().join(format!("yx-core-tl-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.yxproj");
    ed.project.save(&f).unwrap();
    let (undo, redo) = ed.history();
    let hist = serde_json::to_string(&(undo, redo)).unwrap();
    let back = Project::load(&f).unwrap();
    assert_eq!(back, ed.project);
    let (u, r): (Vec<history::Step>, Vec<history::Step>) = serde_json::from_str(&hist).unwrap();
    let mut ed2 = Editor::with_history(back, u, r);
    assert_eq!(ed2.undo().unwrap().as_deref(), Some("切到 A"));
    assert_eq!((active(&ed2.project).0.as_str(), clips(&ed2.project)), ("tlB", vec!["b1".to_string()]));
    ed2.undo().unwrap();
    ed2.undo().unwrap();
    assert_eq!(ed2.project, base());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 改草稿属性不碰时间线表() {
    let p = ok(&base(), &[op(json!({ "op": "add_timeline", "id": "tlB" }))]);
    assert!(err(&p, &[Op::SetProject { path: "/timelines".into(), value: json!([]) }]).message.contains("不能直接改"));
    let q = ok(&p, &[Op::SetProject { path: "/name".into(), value: json!("新名字") }]);
    assert_eq!((q.name.as_str(), q.timelines.len()), ("新名字", 2));
    let done = apply(&p, &[Op::SetProject { path: "/name".into(), value: json!("x") }]).unwrap();
    let Op::Patch(patch) = &done.inverse[0] else { panic!() };
    assert!(patch.timelines.is_none() && patch.head.as_ref().unwrap().timelines.is_empty());
    assert!(err(&base(), &[Op::Set { clip: "c1".into(), path: "/timeline".into(), value: json!("tlB") }]).message.contains("不能"), "clip.timeline 不能 set");
}

#[test]
fn 从主轨创建的复合片段打开后仍有一条主轨() {
    let made = ok(&base(), &[op(json!({"op":"make_compound","clips":["c1"],"id":"wrap"}))]);
    let child = ok(&made, &[op(json!({"op":"open_compound","clip":"wrap"}))]);
    assert_eq!(child.tracks.iter().filter(|t| t.main).count(), 1);
    assert_eq!(child.tracks[0].kind, TrackKind::Video);
    assert_eq!(child.tracks[0].clips[0].id.as_str(), "c1");
}

fn embedded() -> Project {
    let mut p = base();
    p.settings.magnet = false;
    let mut track = Track::new("inside".into(), TrackKind::Video);
    track.main = true;
    track.name = "片内画面".into();
    track.height = Some(88);
    track.clips = vec![vclip("inner1", 0, 5 * S), vclip("inner2", 5 * S, 5 * S)];
    for c in &mut track.clips {
        c.link = Some("pair".into());
    }
    let outer = &mut p.tracks[0].clips[0];
    outer.source = Source::Compound { tracks: vec![track] };
    outer.name = "片头包装".into();
    outer.start = 3 * S;
    outer.src_in = S;
    outer.src_out = 8 * S;
    outer.speed = Speed::Constant(2.0);
    outer.reverse = true;
    outer.visual.opacity = 0.45;
    outer.visual.transform.x = 125.0;
    outer.audio.volume = 0.35;
    outer.keyframes.insert(Prop::Opacity, vec![Keyframe { at: S, value: 0.2, ..Default::default() }]);
    p
}

#[test]
fn 打开复合片段保留外层和子轨_保存后返回同步_一步撤销() {
    let original = embedded();
    let open = op(json!({"op":"open_compound","clip":"c1","id":"tl11"}));
    let opened = ok(&original, std::slice::from_ref(&open));
    let child = active(&opened);
    assert_eq!(child.as_str(), "tl11");
    assert_eq!(opened.timelines[1].name, "片头包装");
    let parent = opened.timelines[0].id.clone();
    assert_ne!(parent, child);
    let mut expected = original.tracks.clone();
    expected[0].clips[0].timeline = Some(child.clone());
    let body = opened.timelines[0].body.as_ref().unwrap();
    assert_eq!(body.tracks, expected);
    assert_eq!((&body.cover, &body.markers), (&original.cover, &original.markers));
    assert!(opened.cover.is_none() && opened.markers.is_empty());
    assert_eq!((&opened.stage, opened.settings), (&original.stage, original.settings));
    assert_eq!(Source::Compound { tracks: opened.tracks.clone() }, original.tracks[0].clips[0].source);
    let mut ed = Editor::new(original.clone());
    assert_eq!(ed.apply(&[open], "进入复合片段").unwrap(), std::slice::from_ref(&child));
    assert_eq!(ed.depth(), 1);
    let (u, r) = serde_json::from_str(&serde_json::to_string(&ed.history()).unwrap()).unwrap();
    let mut ed = Editor::with_history(Project::from_json(&ed.project.to_json()).unwrap(), u, r);
    ed.undo().unwrap();
    assert_eq!(ed.project, original);
    ed.redo().unwrap();
    assert_eq!(ed.project, opened);
    ed.apply(&[Op::Set { clip: "inner1".into(), path: "/name".into(), value: json!("改过的镜头") }], "改内部").unwrap();
    let updated = ed.project.tracks.clone();
    ed.apply(&[Op::SwitchTimeline { timeline: parent }], "返回").unwrap();
    expected[0].clips[0].source = Source::Compound { tracks: updated };
    assert_eq!(ed.project.tracks, expected);
    assert!(ed.apply(&[Op::OpenCompound { clip: "c1".into(), id: None }], "重复进入").is_err());
    ed.apply(&[Op::SwitchTimeline { timeline: child }], "再次进入").unwrap();
    assert_eq!(ed.project.timelines.len(), 2);
    assert_eq!(ed.project.tracks[0].clips[0].name, "改过的镜头");
}

#[test]
fn 打开复合片段仅重编冲突编号_保留编组和其余编号() {
    let mut p = embedded();
    let main = main_id(&p);
    let Source::Compound { tracks } = &mut p.tracks[0].clips[0].source else { panic!() };
    tracks[0].id = main.clone();
    tracks[0].clips[0].id = "c1".into();
    for c in &mut tracks[0].clips {
        c.link = Some("m1".into());
    }
    let next = ok(&p, &[op(json!({"op":"open_compound","clip":"c1"}))]);
    let track = &next.tracks[0];
    assert_ne!(track.id, main);
    assert_ne!(track.clips[0].id.as_str(), "c1");
    assert_eq!(track.clips[1].id.as_str(), "inner2");
    assert_ne!(track.clips[0].link.as_ref().unwrap().as_str(), "m1");
    assert_eq!(track.clips[0].link, track.clips[1].link);
    let outer = &next.timelines[0].body.as_ref().unwrap().tracks[0].clips[0];
    assert_eq!(outer.id.as_str(), "c1");
    assert_eq!(outer.source, Source::Compound { tracks: next.tracks.clone() });
}

#[test]
fn 打开复合片段拒绝锁轨和套圈_整批失败不改草稿() {
    let open = || Op::OpenCompound { clip: "c1".into(), id: Some("child".into()) };
    assert_eq!(err(&base(), &[open()]).code, ErrorCode::Invalid);
    let mut p = embedded();
    p.tracks[0].locked = true;
    assert_eq!(err(&p, &[open()]).code, ErrorCode::Locked);
    p.tracks[0].locked = false;
    let mut ed = Editor::new(p.clone());
    assert!(ed.apply(&[open(), Op::RemoveTrack { track: "missing".into() }], "失败").is_err());
    assert_eq!(ed.project, p);
    assert_eq!(ed.depth(), 0);
    assert!(err(&p, &[Op::OpenCompound { clip: "c1".into(), id: Some("inner1".into()) }]).message.contains("已经有了"));
    let mut broken = ok(&p, &[op(json!({"op":"rename_timeline","name":"父时间线"}))]);
    let parent = active(&broken);
    let Source::Compound { tracks } = &mut broken.tracks[0].clips[0].source else { panic!() };
    tracks[0].clips[0].timeline = Some(parent);
    assert!(err(&broken, &[open()]).message.contains("套成圈"));
    let mut full = p;
    while full.timelines.len() < timelines::TIMELINES_MAX {
        full.push_timeline("占位", Project::default()).unwrap();
    }
    assert!(err(&full, &[open()]).message.contains("最多"));
}

fn styled_draft(broken: bool) -> Project {
    let pick = |bad: f64, good: f64| if broken { bad } else { good };
    let weight = |bad: u16, good: u16| if broken { bad } else { good };
    let text = |size: f64, weight: u16| TextStyle { size, weight, ..Default::default() };
    let words = |id: &str, style: TextStyle, max_width: Option<f64>| {
        Clip::new(id.into(), Source::Text(Box::new(TextContent { text: "字".into(), style, max_width, ..Default::default() })), 0, 0, S)
    };
    let mut p = base();
    let mut cap = Track::new("cap".into(), TrackKind::Caption);
    cap.caption_style = Some(CaptionStyle {
        text: text(pick(0.0, 64.0), weight(950, 900)),
        second: Some(text(pick(-3.0, 64.0), weight(1, 100))),
        transform: Transform { scale_x: pick(-1.0, 1.0), scale_y: 1.5, ..Default::default() },
        max_width: Some(pick(1.2, 1.0)),
        ..Default::default()
    });
    let mut cue = Clip::new("cue".into(), Source::Cue(CueContent { text: "字".into(), ..Default::default() }), 0, 0, S);
    cue.caption_style = Some(CaptionStyle {
        text: text(40.0, 300),
        transform: Transform { scale_x: 2.0, scale_y: pick(0.0, 1.0), ..Default::default() },
        max_width: if broken { Some(0.0) } else { None },
        ..Default::default()
    });
    cap.clips = vec![cue];
    let mut top = Track::new("txt".into(), TrackKind::Text);
    top.clips = vec![words("word", text(pick(0.0, 64.0), 500), Some(pick(3.0, 1.0)))];
    let mut inner = Track::new("in".into(), TrackKind::Text);
    inner.clips = vec![words("deep", text(30.0, weight(1000, 900)), Some(0.5))];
    let mut nest = Track::new("nest".into(), TrackKind::Video);
    nest.clips = vec![Clip::new("box".into(), Source::Compound { tracks: vec![inner] }, 0, 0, S)];
    let mut other = Track::new("far".into(), TrackKind::Text);
    other.clips = vec![words("away", text(20.0, weight(50, 100)), if broken { Some(-1.0) } else { None })];
    p.tracks.extend([cap, top, nest]);
    p.timelines = vec![
        Timeline { id: "tl1".into(), name: "一".into(), body: None },
        Timeline { id: "tl2".into(), name: "二".into(), body: Some(Box::new(TimelineBody { stage: p.stage.clone(), settings: p.settings, tracks: vec![other], markers: Vec::new(), cover: None })) },
    ];
    p
}

#[test]
fn old_draft_with_out_of_range_styles_opens_clamped_and_new_edits_stay_strict() {
    let old = serde_json::to_value(styled_draft(true)).unwrap();
    let p = Project::from_value(old).unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(p, styled_draft(false));
    err(&p, &[op(json!({ "op": "set_track", "track": "cap", "path": "/caption_style/text/weight", "value": 950 }))]);
    err(&p, &[op(json!({ "op": "set", "clip": "word", "path": "/source/style/weight", "value": 950 }))]);
}

#[test]
fn saved_undo_history_with_out_of_range_styles_still_undoes() {
    let good = styled_draft(false);
    let step = json!([{ "label": "旧", "ops": [Op::Patch(Patch::diff(&good, &styled_draft(true)))] }]);
    let mut ed = Editor::with_history(good.clone(), serde_json::from_value(step).unwrap(), Vec::new());
    ed.undo().unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(ed.project, good);
}
