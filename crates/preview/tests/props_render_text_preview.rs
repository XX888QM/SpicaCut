#[path = "../../render-text/tests/common/test_fonts.rs"]
mod test_fonts;

use serde_json::json;
use yunxin_core::{Id, Op, Project};
use yunxin_media::Tools;
use yunxin_preview::{changed_ranges, read_rgba, FrameSource, GpuContext, ProjectSource, Want};
use yunxin_render_text::FontLib;

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.next() % 100 < pct
    }
}

fn check_size(p: &Project, w: u32, h: u32, cw: u32, ch: u32, tag: &str) {
    let (x, y) = ProjectSource::output_size(p, cw, ch);
    let ctx = format!("{tag}: 舞台 {w}x{h} 窗口 {cw}x{ch} -> {x}x{y}");
    assert!(x >= 2 && y >= 2 && x % 2 == 0 && y % 2 == 0, "{ctx}: 不是 >=2 的偶数");
    let cap_w = ((cw.min(w.max(2))) & !1).max(2);
    let cap_h = ((ch.min(h.max(2))) & !1).max(2);
    assert!(x <= cap_w && y <= cap_h, "{ctx}: 超出上限 {cap_w}x{cap_h}");
    let ratio = w.max(2) as f64 / h.max(2) as f64;
    let err = |a: u32, b: u32| (b as f64 * ratio / a as f64 - 1.0).abs();
    let feasible = cap_w <= 2000
        && (2..=cap_w).step_by(2).any(|a| {
            let b0 = ((a as f64 / ratio * 0.5).round() * 2.0) as i64;
            (b0 - 2..=b0 + 2).any(|b| b >= 2 && b % 2 == 0 && b as u32 <= cap_h && err(a, b as u32) < 0.01)
        });
    if feasible {
        assert!(err(x, y) < 0.01, "{ctx}: 窗口里有比例误差 1% 以内的尺寸，却给了误差 {:.3}", err(x, y));
    }
}

#[test]
fn output_size_is_even_inside_both_caps_and_keeps_the_ratio_when_possible() {
    let mut cases = 0u64;
    for (w, h) in [(1080u32, 1920u32), (1920, 1080), (1080, 1080), (1080, 1440), (2560, 1080), (720, 1280), (360, 640)] {
        let p = Project::new(w, h, yunxin_core::Fps::new(30, 1));
        for cw in (2..=400).step_by(7) {
            for ch in (2..=400).step_by(11) {
                check_size(&p, w, h, cw, ch, "穷举");
                cases += 1;
            }
        }
    }
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let (w, h) = (r.range(2, 4000) as u32, r.range(2, 4000) as u32);
        let p = Project::new(w, h, yunxin_core::Fps::new(30, 1));
        let (cw, ch) = (r.range(0, 700) as u32, r.range(0, 700) as u32);
        check_size(&p, w, h, cw, ch, &format!("seed {seed}"));
        cases += 1;
    }
    eprintln!("出图尺寸：{cases} 组");
}

type ClipSpec = (String, i64, i64, f64, Option<i64>);

#[derive(Clone)]
struct Spec {
    tracks: Vec<(bool, Vec<ClipSpec>)>,
    width: u32,
}

impl Spec {
    fn project(&self) -> Project {
        let tracks: Vec<_> = self
            .tracks
            .iter()
            .enumerate()
            .map(|(i, (hidden, clips))| {
                let cs: Vec<_> = clips
                    .iter()
                    .map(|(id, s, l, o, t)| {
                        let mut c = json!({ "id": id, "start": s, "src_in": 0, "src_out": l,
                            "source": { "type": "solid", "color": "#C04020" }, "visual": { "opacity": o } });
                        if let Some(d) = t {
                            c["transition"] = json!({ "kind": "dissolve", "duration": d });
                        }
                        c
                    })
                    .collect();
                json!({ "id": format!("t{i}"), "kind": "video", "main": i == 0, "hidden": hidden, "clips": cs })
            })
            .collect();
        let text = json!({ "version": 1, "stage": { "width": self.width, "height": 640, "fps": { "num": 30, "den": 1 } }, "tracks": tracks }).to_string();
        Project::from_json(&text).unwrap_or_else(|e| panic!("草稿读不进：{}", e.message))
    }
}

fn rand_spec(r: &mut Rng) -> Spec {
    let mut tracks = Vec::new();
    for ti in 0..r.range(1, 3) {
        let mut at = r.range(0, 2_000_000);
        let mut clips = Vec::new();
        for ci in 0..r.range(1, 5) {
            let len = r.range(200_000, 3_000_000);
            let tr = (ci > 0 && r.chance(30)).then(|| r.range(2, 600_000));
            clips.push((format!("c{ti}_{ci}"), at, len, 1.0, tr));
            at += len + r.range(0, 1_500_000);
        }
        tracks.push((false, clips));
    }
    Spec { tracks, width: 360 }
}

#[test]
fn changed_ranges_cover_exactly_the_touched_clips() {
    let mut cases = 0;
    for seed in 1..=800u64 {
        let mut r = Rng::new(seed ^ 0x5EED);
        let old = rand_spec(&mut r);
        let mut new = old.clone();
        let mut touched: Vec<(i64, i64)> = Vec::new();
        for _ in 0..r.range(1, 3) {
            let ti = r.range(0, new.tracks.len() as i64 - 1) as usize;
            let nclips = new.tracks[ti].1.len();
            match r.range(0, 4) {
                0 => {
                    let ci = r.range(0, nclips as i64 - 1) as usize;
                    let c = &mut new.tracks[ti].1[ci];
                    c.3 = if c.3 > 0.6 { 0.5 } else { 1.0 };
                    touched.push((c.1, c.1 + c.2));
                }
                1 => {
                    let ci = r.range(0, nclips as i64 - 1) as usize;
                    let c = &mut new.tracks[ti].1[ci];
                    touched.push((c.1, c.1 + c.2));
                    c.2 += 1 + r.range(0, 500_000);
                    let end = c.1 + c.2;
                    touched.push((c.1, end));
                    let mut floor = end;
                    for k in ci + 1..nclips {
                        let n = &mut new.tracks[ti].1[k];
                        if n.1 < floor {
                            touched.push((n.1, n.1 + n.2));
                            n.1 = floor;
                            touched.push((n.1, n.1 + n.2));
                        }
                        floor = n.1 + n.2;
                    }
                }
                2 if nclips > 1 => {
                    let ci = r.range(0, nclips as i64 - 1) as usize;
                    let c = new.tracks[ti].1.remove(ci);
                    touched.push((c.1, c.1 + c.2));
                }
                3 => {
                    let end = new.tracks[ti].1.iter().map(|c| c.1 + c.2).max().unwrap_or(0);
                    let (s, l) = (end + r.range(0, 1_000_000), r.range(100_000, 1_000_000));
                    new.tracks[ti].1.push((format!("n{seed}_{}", touched.len()), s, l, 1.0, None));
                    touched.push((s, s + l));
                }
                _ => {
                    new.tracks[ti].0 = !new.tracks[ti].0;
                    touched.extend(new.tracks[ti].1.iter().map(|c| (c.1, c.1 + c.2)));
                }
            }
        }
        touched.clear();
        for (a, b) in old.tracks.iter().zip(&new.tracks) {
            if a.0 != b.0 {
                touched.extend(a.1.iter().chain(&b.1).map(|c| (c.1, c.1 + c.2)));
                continue;
            }
            for c in &a.1 {
                if !b.1.contains(c) {
                    touched.push((c.1, c.1 + c.2));
                }
            }
            for c in &b.1 {
                if !a.1.contains(c) {
                    touched.push((c.1, c.1 + c.2));
                }
            }
        }
        let (po, pn) = (old.project(), new.project());
        let got = changed_ranges(&po, &pn).unwrap_or_else(|| panic!("seed {seed}: 只改了片段却说整片都要重画"));
        let pad = old.tracks.iter().chain(&new.tracks).flat_map(|t| t.1.iter()).filter_map(|c| c.4).map(|d| d / 2 + 1).max().unwrap_or(0);
        assert!(got.windows(2).all(|w| w[0].1 < w[1].0), "seed {seed}: 时间段没排好序或没合并 {got:?}");
        assert!(got.iter().all(|(s, e)| *s >= 0 && s <= e), "seed {seed}: 时间段起点为负或倒着 {got:?}");
        let mut probes: Vec<i64> = touched.iter().flat_map(|(s, e)| [s - pad - 1, s - pad, s - pad + 1, e + pad - 1, e + pad, e + pad + 1, (s + e) / 2]).collect();
        probes.extend((0..40).map(|_| r.range(0, 12_000_000)));
        let truth = |t: i64| touched.iter().any(|(s, e)| t >= s - pad && t <= e + pad);
        let in_got = |t: i64| got.iter().any(|(s, e)| t >= *s && t <= *e);
        for t in probes.into_iter().filter(|t| *t >= 0) {
            assert_eq!(truth(t), in_got(t), "seed {seed}: t={t} pad={pad} 改动 {touched:?} 给出的重画时间段 {got:?}");
            cases += 1;
        }
    }
    eprintln!("重画时间段：{cases} 个采样点");
}

#[test]
fn changed_ranges_none_for_stage_or_track_order_and_symmetric_otherwise() {
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed ^ 0xBEEF);
        let spec = rand_spec(&mut r);
        let a = spec.project();
        assert_eq!(changed_ranges(&a, &a), Some(vec![]), "seed {seed}");
        let mut stage_changes: Vec<Project> = Vec::new();
        let mut w = a.clone();
        w.stage.width += 2;
        stage_changes.push(w);
        let mut h = a.clone();
        h.stage.height += 2;
        stage_changes.push(h);
        let mut f = a.clone();
        f.stage.fps = yunxin_core::Fps::new(60, 1);
        stage_changes.push(f);
        let mut bg = a.clone();
        bg.stage.background = yunxin_core::Background::Blur { amount: 0.5 };
        stage_changes.push(bg);
        for (k, b) in stage_changes.iter().enumerate() {
            assert_eq!(changed_ranges(&a, b), None, "seed {seed}: 舞台改动 #{k} 应该整片重画");
            assert_eq!(changed_ranges(b, &a), None, "seed {seed}: 舞台改动 #{k} 反过来也一样");
        }
        if a.tracks.len() > 1 {
            let mut swapped = a.clone();
            swapped.tracks.swap(0, 1);
            assert_eq!(changed_ranges(&a, &swapped), None, "seed {seed}: 轨道换了层级");
        }
        let mut extra = a.clone();
        let mut t = extra.tracks[0].clone();
        t.id = Id("zz".into());
        t.clips.clear();
        extra.tracks.push(t);
        assert_eq!(changed_ranges(&a, &extra), None, "seed {seed}: 多了一条轨道");
        let mut s2 = spec.clone();
        s2.tracks[0].1[0].3 = 0.25;
        let b = s2.project();
        assert_eq!(changed_ranges(&a, &b), changed_ranges(&b, &a), "seed {seed}: 前后颠倒结果不一样");
    }
}

#[test]
fn switching_drafts_reloads_same_relative_font_path() {
    let tools = Tools::locate(None).unwrap();
    let ctx = GpuContext::new().unwrap();
    let first_font = test_fonts::find(&["LongCang-Regular.ttf"]).unwrap_or_else(test_fonts::primary);
    let second_font = test_fonts::find(&["MaShanZheng-Regular.ttf"]).unwrap_or_else(test_fonts::alternate);
    let first_family = FontLib::new().load_file(&first_font).unwrap().remove(0);
    let second_family = FontLib::new().load_file(&second_font).unwrap().remove(0);
    assert_ne!(first_family, second_family);
    let root = std::env::temp_dir().join(format!("yx-preview-fonts-{}", std::process::id()));
    let (a, b) = (root.join("a"), root.join("b"));
    std::fs::create_dir(&root).unwrap();
    for (dir, file) in [(&a, first_font), (&b, second_font)] {
        std::fs::create_dir(dir).unwrap();
        std::fs::copy(file, dir.join("font.ttf")).unwrap();
    }
    let new = || ProjectSource::new(&ctx, tools.clone(), FontLib::new);
    let draw = |ps: &ProjectSource, dir: &std::path::Path, family: &str| {
        let p = Project::from_json(&json!({
            "version": 1, "stage": {"width": 320, "height": 180},
            "fonts": [{"family": family, "file": "font.ttf"}],
            "tracks": [{"id": "t1", "kind": "text", "clips": [{"id": "c1", "start": 0, "src_in": 0, "src_out": 1_000_000,
                "source": {"type": "text", "text": "新店开业", "style": {"size": 64, "font": family}}}]}]
        }).to_string()).unwrap();
        ps.set_project(p, Some(dir));
        let f = ps.frame_at(0, Want::Still, 320, 180).unwrap();
        assert_eq!(ps.last_error(), None);
        read_rgba(&ctx, f.texture.as_ref().unwrap())
    };
    let ps = new();
    let first = draw(&ps, &a, &first_family);
    let switched = draw(&ps, &b, &second_family);
    let cold = draw(&new(), &b, &second_family);
    let mut removed = ps.project();
    removed.fonts.clear();
    assert_eq!(changed_ranges(&ps.project(), &removed), None);
    std::fs::remove_dir_all(&root).unwrap();
    assert!(first != cold);
    assert!(switched == cold);
    assert!(cold.chunks_exact(4).filter(|p| p[0] > 200).count() > 300);
}

fn base_draft(opacity: f64, with_c2: bool) -> Project {
    let mut tracks = vec![json!({ "id": "t1", "kind": "video", "main": true, "clips": [
        { "id": "c1", "start": 0, "src_in": 0, "src_out": 2_000_000, "source": { "type": "solid", "color": "#C04020" }, "visual": { "opacity": opacity } }] })];
    if with_c2 {
        tracks.push(json!({ "id": "t2", "kind": "video", "clips": [
            { "id": "c2", "start": 0, "src_in": 0, "src_out": 2_000_000, "source": { "type": "solid", "color": "#2040C0" }, "visual": { "opacity": 0.5 } }] }));
    }
    let text = json!({ "version": 1, "stage": { "width": 32, "height": 32, "fps": { "num": 30, "den": 1 } }, "tracks": tracks }).to_string();
    Project::from_json(&text).unwrap_or_else(|e| panic!("{}", e.message))
}

fn hex(r: &mut Rng) -> String {
    format!("#{:02X}{:02X}{:02X}", r.range(0, 255), r.range(0, 255), r.range(0, 255))
}

fn rand_trial(r: &mut Rng, with_c2: bool) -> Vec<Op> {
    let mut ops = Vec::new();
    for _ in 0..r.range(1, 2) {
        let target = if with_c2 && r.chance(40) { "c2" } else { "c1" };
        if r.chance(60) {
            ops.push(Op::Set { clip: Id(target.into()), path: "/source/color".into(), value: json!(hex(r)) });
        } else {
            ops.push(Op::Set { clip: Id(target.into()), path: "/visual/opacity".into(), value: json!((r.range(10, 100) as f64) / 100.0) });
        }
    }
    ops
}

#[test]
fn trial_never_touches_the_draft_and_frames_match_the_reference() {
    let tools = Tools::locate(None).unwrap();
    let ctx = GpuContext::new().unwrap();
    let dir = std::env::temp_dir();
    let ps = ProjectSource::new(&ctx, tools.clone(), FontLib::new);
    let reference = ProjectSource::new(&ctx, tools, FontLib::new);
    reference.set_project(base_draft(1.0, false), Some(&dir));
    let px = |s: &ProjectSource, want: Want| read_rgba(&ctx, s.frame_at(500_000, want, 32, 32).unwrap().texture.as_ref().unwrap());
    let garbage = vec![0x7Fu8; 32 * 32 * 4];
    let mut steps = 0;
    for seed in 1..=40u64 {
        let mut r = Rng::new(seed ^ 0x7121);
        let mut with_c2 = r.chance(50);
        let mut draft = base_draft(1.0, with_c2);
        ps.set_project(draft.clone(), Some(&dir));
        let mut trial: Option<Vec<Op>> = None;
        for step in 0..r.range(4, 9) {
            let what;
            match r.range(0, 5) {
                0 | 1 => {
                    let ops = rand_trial(&mut r, with_c2);
                    let v0 = ps.version();
                    what = format!("试看 {ops:?}");
                    let res = ps.set_trial(Some(ops.clone()));
                    assert!(res.is_ok(), "seed {seed} step {step}: {what} 应该套得上：{res:?}");
                    assert!(ps.version() > v0, "seed {seed} step {step}: {what} 画法版本没变");
                    trial = Some(ops);
                }
                2 => {
                    let v0 = ps.version();
                    what = "收起".to_string();
                    ps.set_trial(None).unwrap();
                    assert!(ps.version() > v0, "seed {seed} step {step}: 收起 画法版本没变");
                    trial = None;
                }
                3 => {
                    let v0 = ps.version();
                    what = "套不上的改动".to_string();
                    let bad = vec![Op::Set { clip: Id("没有这个片段".into()), path: "/source/color".into(), value: json!("#FFFFFF") }];
                    assert!(ps.set_trial(Some(bad)).is_err(), "seed {seed} step {step}: 套不上的改动该回错");
                    assert!(ps.version() > v0, "seed {seed} step {step}: 报错也要换版本，旧帧要作废");
                    trial = None;
                }
                4 => {
                    with_c2 = with_c2 && r.chance(60);
                    draft = base_draft(r.range(20, 100) as f64 / 100.0, with_c2);
                    what = format!("草稿小改 opacity={} c2={with_c2}", draft.tracks[0].clips[0].visual.opacity);
                    ps.set_project(draft.clone(), None);
                    if let Some(ops) = &trial {
                        if yunxin_core::apply(&draft, ops).is_err() {
                            trial = None;
                        }
                    }
                }
                _ => {
                    with_c2 = r.chance(50);
                    draft = base_draft(r.range(20, 100) as f64 / 100.0, with_c2);
                    what = "换草稿".to_string();
                    ps.set_project(draft.clone(), Some(&dir));
                    trial = None;
                }
            }
            assert_eq!(ps.project(), draft, "seed {seed} step {step} ({what}): 草稿被试看改了");
            let shown = match &trial {
                Some(ops) => yunxin_core::apply(&draft, ops).unwrap().project,
                None => draft.clone(),
            };
            reference.set_project(shown, None);
            let want = px(&reference, Want::Still);
            assert!(px(&ps, Want::Still) == want, "seed {seed} step {step} ({what}): 停着的帧和参考画面不一样（trial={trial:?}）");
            assert!(px(&ps, Want::Scrub) == want, "seed {seed} step {step} ({what}): 拖动的帧和参考画面不一样");
            let g = garbage.clone();
            ps.set_rendered(move |_, w, h| (w == 32 && h == 32).then(|| g.clone()));
            let play = px(&ps, Want::Play);
            if trial.is_none() {
                assert!(play == garbage, "seed {seed} step {step} ({what}): 没试看时正放该用精细预览的画面");
            } else {
                assert!(play == want, "seed {seed} step {step} ({what}): 试看着，正放不该用精细预览的旧画面");
            }
            steps += 1;
        }
    }
    eprintln!("试看：{steps} 步，每步都对了停着、拖动、正放三种取法");
}
