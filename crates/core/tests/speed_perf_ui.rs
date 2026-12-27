
use std::time::Instant;
use yunxin_core::query::snap_points;
use yunxin_core::*;

const S: Us = SECOND;

fn med(reps: usize, mut f: impl FnMut()) -> f64 {
    let mut v: Vec<f64> = (0..reps)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn big(n: usize, caps: usize) -> Project {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    let hour = 3600 * S;
    let len = hour / n as Us;
    let talk = Source::Video { path: "media/验收口播.mp4".into(), duration: Some(41 * S) };
    p.tracks[0].clips = (0..n)
        .map(|i| {
            let src_in = (i as Us % 30) * S;
            let mut c = Clip::new(format!("v{i}").into(), talk.clone(), i as Us * len, src_in, src_in + len);
            c.name = "验收口播.mp4".into();
            c
        })
        .collect();
    if caps > 0 {
        let mut t = Track::new("tC".into(), TrackKind::Caption);
        let clen = hour / caps as Us;
        t.clips = (0..caps)
            .map(|i| {
                let words = (0..8).map(|k| WordTime { text: "字".into(), start: k * clen / 8, end: (k + 1) * clen / 8 }).collect();
                let cue = CueContent { text: format!("第{i}句口播字幕内容示例八个"), words, second: None };
                Clip::new(format!("s{i}").into(), Source::Cue(cue), i as Us * clen, 0, clen - 50_000)
            })
            .collect();
        p.tracks.push(t);
        let mut a = Track::new("tA".into(), TrackKind::Audio);
        a.clips = vec![Clip::new("a1".into(), Source::Audio { path: "media/music.m4a".into(), duration: Some(hour + 60 * S), stream: None }, 0, 0, hour)];
        p.tracks.push(a);
    }
    p.next_id = 100_000;
    p
}

fn payload(p: &Project) -> String {
    let mut v = serde_json::to_value(p).unwrap();
    for (t, tv) in p.tracks.iter().zip(v["tracks"].as_array_mut().into_iter().flatten()) {
        for (c, cv) in t.clips.iter().zip(tv["clips"].as_array_mut().into_iter().flatten()) {
            cv["len"] = c.len().into();
        }
    }
    serde_json::json!({ "id": "bench", "revision": 1, "project": v, "created": [], "canUndo": true, "canRedo": false, "by": "ui" }).to_string()
}

fn history_json(ed: &Editor) -> String {
    let (undo, redo) = ed.history();
    serde_json::json!({ "undo": undo, "redo": redo, "one_click": serde_json::Value::Null }).to_string()
}

fn write_synced(path: &std::path::Path, bytes: &[u8]) {
    use std::io::Write as _;
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp).unwrap();
    f.write_all(bytes).unwrap();
    f.sync_all().unwrap();
    drop(f);
    std::fs::rename(&tmp, path).unwrap();
}

fn line(name: &str, ms: f64) {
    println!("PERFUI\t{name}\t{ms:.3}");
}

fn bench_project(tag: &str, p: &Project, dir: Option<&std::path::Path>) {
    let reps = 9;
    let n_main = p.tracks[0].clips.len();
    let mid: Id = format!("v{}", n_main / 2).into();
    println!("\n== {tag}: 主轨 {n_main} 段，共 {} 段 ==", p.tracks.iter().map(|t| t.clips.len()).sum::<usize>());

    let pj = payload(p);
    println!("PERFUI\t{tag}.payload_bytes\t{}", pj.len());
    println!("PERFUI\t{tag}.pretty_bytes\t{}", p.to_json().len());
    if let Some(d) = dir {
        std::fs::write(d.join(format!("payload-{tag}.json")), &pj).unwrap();
    }

    line(&format!("{tag}.clone"), med(reps, || drop(std::hint::black_box(p.clone()))));
    let q = p.clone();
    line(&format!("{tag}.eq"), med(reps, || assert!(std::hint::black_box(&q) == p)));
    line(&format!("{tag}.payload_to_string"), med(reps, || drop(std::hint::black_box(payload(p)))));
    line(&format!("{tag}.pretty_to_json"), med(reps, || drop(std::hint::black_box(p.to_json()))));
    let pretty = p.to_json();
    line(&format!("{tag}.from_json(parse+validate)"), med(reps, || drop(std::hint::black_box(Project::from_json(&pretty).unwrap()))));
    line(&format!("{tag}.snap_points(ex1)"), med(reps, || drop(std::hint::black_box(snap_points(p, &[mid.clone()])))));
    let all: Vec<Id> = p.tracks[0].clips.iter().map(|c| c.id.clone()).collect();
    line(&format!("{tag}.snap_points(ex_all_main)"), med(reps, || drop(std::hint::black_box(snap_points(p, &all)))));

    let set1 = vec![Op::Set { clip: mid.clone(), path: "/visual/opacity".into(), value: serde_json::json!(0.5) }];
    let trim1 = vec![Op::Trim { clip: mid.clone(), edge: Edge::End, to: p.tracks[0].clips[n_main / 2].end() - S / 2, ripple: false }];
    let split1 = vec![Op::Split { clip: mid.clone(), at: p.tracks[0].clips[n_main / 2].start + S }];
    let mv1 = vec![Op::Move { clip: mid.clone(), start: 0, track: None }];
    for (name, ops) in [("set_opacity", &set1), ("trim_main_ripple", &trim1), ("split_main", &split1), ("move_main_to_head", &mv1)] {
        line(&format!("{tag}.apply.{name}"), med(reps, || drop(std::hint::black_box(apply(p, ops).unwrap()))));
    }
    for k in [1usize, 10, 100, n_main] {
        let ops: Vec<Op> = p.tracks[0].clips.iter().take(k).map(|c| Op::Set { clip: c.id.clone(), path: "/visual/opacity".into(), value: serde_json::json!(0.5) }).collect();
        line(&format!("{tag}.apply.set_opacity_x{k}"), med(3, || drop(std::hint::black_box(apply(p, &ops).unwrap()))));
    }
    if let Some(ct) = p.tracks.iter().find(|t| t.kind == TrackKind::Caption) {
        let ops: Vec<Op> = ct.clips.iter().rev().map(|c| Op::Move { clip: c.id.clone(), start: c.start + 20_000, track: None }).collect();
        line(&format!("{tag}.apply.move_all_captions_x{}", ops.len()), med(3, || drop(std::hint::black_box(apply(p, &ops).unwrap()))));
    }
    let after = apply(p, &set1).unwrap().project;
    line(&format!("{tag}.patch_diff"), med(reps, || drop(std::hint::black_box(Patch::diff(&after, p)))));

    let mut ed = Editor::new(p.clone());
    line(&format!("{tag}.editor.apply+undo_set"), med(reps, || {
        ed.apply(&set1, "改不透明度").unwrap();
        ed.undo().unwrap();
    }));
    let mut ed = Editor::new(p.clone());
    ed.apply(&set1, "改不透明度").unwrap();
    line(&format!("{tag}.editor.undo+redo"), med(reps, || {
        ed.undo().unwrap();
        ed.redo().unwrap();
    }));

    let mut ed = Editor::new(p.clone());
    let mut done = 0;
    for steps in [1usize, 50, 300] {
        while done < steps {
            let v = if done % 2 == 0 { 0.5 } else { 0.6 };
            let id = p.tracks[0].clips[done % n_main].id.clone();
            ed.apply(&[Op::Set { clip: id, path: "/visual/opacity".into(), value: serde_json::json!(v) }], "改不透明度").unwrap();
            done += 1;
        }
        let h = history_json(&ed);
        println!("PERFUI\t{tag}.history_bytes@{steps}\t{}", h.len());
        #[derive(serde::Deserialize)]
        struct Saved {
            #[allow(dead_code)]
            undo: Vec<yunxin_core::history::Step>,
            #[allow(dead_code)]
            redo: Vec<yunxin_core::history::Step>,
        }
        line(&format!("{tag}.history_parse_on_open@{steps}"), med(3, || drop(std::hint::black_box(serde_json::from_str::<Saved>(&h).unwrap()))));
        line(&format!("{tag}.history_to_string@{steps}"), med(3, || drop(std::hint::black_box(history_json(&ed)))));
        if let Some(d) = dir {
            let f = d.join(format!("history-{tag}.json"));
            line(&format!("{tag}.history_write_sync@{steps}"), med(3, || write_synced(&f, h.as_bytes())));
        }
    }
    if let Some(d) = dir {
        let f = d.join(format!("draft-{tag}.yxproj"));
        line(&format!("{tag}.project_save(pretty+fsync)"), med(reps, || p.save(&f).unwrap()));
        let small = d.join("tiny.bin");
        line("fsync_tiny_file", med(reps, || write_synced(&small, b"x")));
    }

    if let Some(d) = dir {
        let f = d.join(format!("draft-{tag}.yxproj"));
        let hf = d.join(format!("history-{tag}.json"));
        let mut flip = false;
        line(&format!("{tag}.edit_apply_pipeline@300"), med(reps, || {
            flip = !flip;
            ed.apply(&[Op::Set { clip: mid.clone(), path: "/visual/opacity".into(), value: serde_json::json!(if flip { 0.3 } else { 0.4 }) }], "改不透明度").unwrap();
            ed.project.save(&f).unwrap();
            write_synced(&hf, history_json(&ed).as_bytes());
            for _ in 0..3 {
                drop(std::hint::black_box(ed.project.clone()));
            }
            drop(std::hint::black_box(payload(&ed.project)));
            drop(std::hint::black_box(payload(&ed.project)));
        }));
    }
}

#[test]
#[ignore]
fn speed_perf_ui_rust_side() {
    let dir = std::env::var_os("PERF_UI_DIR").map(std::path::PathBuf::from);
    if let Some(d) = &dir {
        std::fs::create_dir_all(d).unwrap();
    }
    bench_project("m500", &big(500, 0), dir.as_deref());
    bench_project("m500c1000", &big(500, 1000), dir.as_deref());
    bench_project("m2000", &big(2000, 0), dir.as_deref());
}

#[test]
#[ignore]
fn speed_perf_ui_loop_for_sampling() {
    let Some(d) = std::env::var_os("PERF_UI_DIR").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&d).unwrap();
    let secs: u64 = std::env::var("PERF_UI_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(10);
    let p = big(500, 1000);
    let mut ed = Editor::new(p.clone());
    for i in 0..300 {
        let id = p.tracks[0].clips[i % 500].id.clone();
        ed.apply(&[Op::Set { clip: id, path: "/visual/opacity".into(), value: serde_json::json!(if i % 2 == 0 { 0.5 } else { 0.6 }) }], "改").unwrap();
    }
    let (f, hf) = (d.join("loop.yxproj"), d.join("loop-history.json"));
    let t = Instant::now();
    let mut n = 0u32;
    while t.elapsed().as_secs() < secs {
        let id = p.tracks[0].clips[250].id.clone();
        ed.apply(&[Op::Set { clip: id, path: "/visual/opacity".into(), value: serde_json::json!(if n % 2 == 0 { 0.3 } else { 0.4 }) }], "改").unwrap();
        ed.project.save(&f).unwrap();
        write_synced(&hf, history_json(&ed).as_bytes());
        for _ in 0..3 {
            drop(std::hint::black_box(ed.project.clone()));
        }
        drop(std::hint::black_box(payload(&ed.project)));
        drop(std::hint::black_box(payload(&ed.project)));
        n += 1;
    }
    println!("PERFUI\tloop_iterations\t{n}\tavg_ms\t{:.2}", t.elapsed().as_secs_f64() * 1000.0 / n as f64);
}

#[test]
#[ignore]
fn speed_perf_ui_caption_batch_once() {
    let p = big(500, 1000);
    let ct = p.tracks.iter().find(|t| t.kind == TrackKind::Caption).unwrap();
    let ops: Vec<Op> = ct.clips.iter().rev().map(|c| Op::Move { clip: c.id.clone(), start: c.start + 20_000, track: None }).collect();
    for k in [10usize, 100, 300, 1000] {
        let t = Instant::now();
        apply(&p, &ops[..k]).unwrap();
        println!("PERFUI\tmove_captions_x{k}\t{:.1}", t.elapsed().as_secs_f64() * 1000.0);
    }
}

#[test]
#[ignore]
fn speed_perf_ui_pipeline_steps() {
    let Some(d) = std::env::var_os("PERF_UI_DIR").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&d).unwrap();
    let p = big(500, 1000);
    let mid: Id = "v250".into();
    let trim = vec![Op::Trim { clip: mid.clone(), edge: Edge::End, to: p.tracks[0].clips[250].end() - S / 2, ripple: false }];
    line("m500c1000.trim_main.linkage_on", med(9, || drop(std::hint::black_box(apply(&p, &trim).unwrap()))));
    let mut off = p.clone();
    off.settings.linkage = false;
    line("m500c1000.trim_main.linkage_off", med(9, || drop(std::hint::black_box(apply(&off, &trim).unwrap()))));

    let (f, hf) = (d.join("steps.yxproj"), d.join("steps-history.json"));
    let mut ed = Editor::new(p.clone());
    let mut done = 0usize;
    let mut flip = false;
    for steps in [1usize, 50, 300] {
        while done < steps {
            let id = p.tracks[0].clips[done % 500].id.clone();
            ed.apply(&[Op::Set { clip: id, path: "/visual/opacity".into(), value: serde_json::json!(if done % 2 == 0 { 0.5 } else { 0.6 }) }], "改").unwrap();
            done += 1;
        }
        let mut one = |ed: &mut Editor| {
            flip = !flip;
            ed.apply(&[Op::Set { clip: mid.clone(), path: "/visual/opacity".into(), value: serde_json::json!(if flip { 0.3 } else { 0.4 }) }], "改").unwrap();
        };
        line(&format!("pipeline.now@{steps}"), med(5, || {
            one(&mut ed);
            ed.project.save(&f).unwrap();
            write_synced(&hf, history_json(&ed).as_bytes());
            for _ in 0..3 {
                drop(std::hint::black_box(ed.project.clone()));
            }
            drop(std::hint::black_box(payload(&ed.project)));
            drop(std::hint::black_box(payload(&ed.project)));
        }));
        line(&format!("pipeline.no_hist@{steps}"), med(5, || {
            one(&mut ed);
            ed.project.save(&f).unwrap();
            for _ in 0..3 {
                drop(std::hint::black_box(ed.project.clone()));
            }
            drop(std::hint::black_box(payload(&ed.project)));
            drop(std::hint::black_box(payload(&ed.project)));
        }));
        line(&format!("pipeline.lean@{steps}"), med(5, || {
            one(&mut ed);
            drop(std::hint::black_box(serde_json::to_string(&ed.project).unwrap()));
            drop(std::hint::black_box(ed.project.clone()));
            drop(std::hint::black_box(payload(&ed.project)));
        }));
    }
}
