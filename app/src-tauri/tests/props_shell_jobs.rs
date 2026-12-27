
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use yunxin_app::editor::{By, Sessions};
use yunxin_app::error::{CmdError, Res};
use yunxin_app::export::{self, ExportJob, ExportOptions, Exporter, Exports};
use yunxin_app::projects::Store;
use yunxin_app::App;
use yunxin_core::{Op, Project, Reporter};

const WATCHDOG: Duration = Duration::from_secs(30);

#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x2545_F491_4F6C_DD1D | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len() as u64) as usize]
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

static APP_LOCK: Mutex<()> = Mutex::new(());

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn new_app(t: &Path) -> Arc<App> {
    let _g = lock(&APP_LOCK);
    let dirs = yunxin_app::dirs::Dirs::new(t.join("data"), t.join("cache"), &t.join("movies"));
    Arc::new(App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap())
}

fn ops(v: Value) -> Vec<Op> {
    serde_json::from_value(v).unwrap()
}

fn name_ops(v: &str) -> Vec<Op> {
    ops(json!([{ "op": "set_project", "path": "/name", "value": v }]))
}

fn clip_op(id: &str, start: i64) -> Value {
    json!({"op": "add_clip", "track": "t1", "clip": {"id": id, "start": start, "src_in": 0, "src_out": 1_000_000,
        "source": {"type": "video", "path": "a.mp4", "duration": 10_000_000}}})
}

fn clip_ids(p: &Project) -> Vec<String> {
    p.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.0.clone())).collect()
}


#[derive(Debug, Clone)]
enum Act {
    Drag(usize, &'static str, &'static str),
    Plain(usize, &'static str),
    Other(usize, By, &'static str),
    Undo(usize),
    Redo(usize),
    Feature(usize, &'static str),
    Rename(usize, &'static str),
    Fail(usize, &'static str),
    Restart,
}

#[derive(Debug, Clone)]
struct Model {
    cur: String,
    undo: Vec<String>,
    redo: Vec<String>,
    group: Option<&'static str>,
}

impl Model {
    fn push(&mut self, v: &str) {
        if self.cur != v {
            self.undo.push(std::mem::replace(&mut self.cur, v.into()));
            self.redo.clear();
        }
    }
    fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.cur, prev));
        }
        self.group = None;
    }
    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.cur, next));
        }
        self.group = None;
    }
    fn drag(&mut self, g: &'static str, v: &str) {
        if self.cur == v {
            if self.group != Some(g) {
                self.group = None;
            }
        } else if self.group == Some(g) {
            self.cur = v.into();
            self.redo.clear();
        } else {
            self.push(v);
            self.group = Some(g);
        }
    }
}

const VALUES: [&str; 4] = ["一", "二", "三", "四"];

fn sessions(store: &Arc<Store>) -> Sessions {
    Sessions::new(store.clone(), Arc::new(|_: &str, _| {}), yunxin_engine::Config::default())
}

fn run_grouping_case(seed: u64, acts: &[Act], fast: bool) {
    let t = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::new(t.path().join("P"), t.path().join("T")));
    let ids: Vec<String> = ["甲", "乙"].iter().map(|n| store.create(Some(n), yunxin_app::new_project).unwrap().id).collect();
    let mut s = sessions(&store);
    let quiet = |s: &Sessions, id: &str| {
        if fast {
            s.with(id, By::Ui, |e| {
                e.autosave = false;
                Ok(())
            })
            .unwrap();
        }
    };
    let mut m: Vec<Model> = ids
        .iter()
        .map(|id| Model { cur: s.open(id).unwrap().project.name, undo: vec![], redo: vec![], group: None })
        .collect();
    ids.iter().for_each(|id| quiet(&s, id));
    let bad = ops(json!([{ "op": "remove_track", "track": "没有这条" }]));
    for (n, act) in acts.iter().enumerate() {
        let ctx = || format!("种子 {seed}，第 {n} 步 {act:?}，整串：{acts:?}");
        match act {
            Act::Drag(d, g, v) => {
                s.apply_group(&ids[*d], &name_ops(v), &[], Some(g), By::Ui).unwrap_or_else(|e| panic!("{e:?} {}", ctx()));
                m[*d].drag(g, v);
            }
            Act::Plain(d, v) => {
                s.apply_group(&ids[*d], &name_ops(v), &[], None, By::Ui).unwrap();
                m[*d].push(v);
                m[*d].group = None;
            }
            Act::Other(d, By::Ai, v) => {
                let id = &ids[*d];
                let revision = s.snapshot(id).unwrap().revision;
                assert_eq!(s.apply(id, &name_ops(v), By::Ai).unwrap_err().code, "stale", "{}", ctx());
                assert_eq!(s.snapshot(id).unwrap().revision, revision, "{}", ctx());
            }
            Act::Other(d, by, v) => {
                s.apply(&ids[*d], &name_ops(v), *by).unwrap();
                m[*d].push(v);
                m[*d].group = None;
            }
            Act::Undo(d) => {
                s.undo(&ids[*d], By::Undo).unwrap();
                m[*d].undo();
            }
            Act::Redo(d) => {
                s.redo(&ids[*d], By::Redo).unwrap();
                m[*d].redo();
            }
            Act::Feature(d, v) => {
                let o = name_ops(v);
                s.with(&ids[*d], By::Ui, |e| Ok(e.apply(&o, "功能")?)).unwrap();
                if m[*d].cur != *v {
                    m[*d].push(v);
                    m[*d].group = None;
                }
            }
            Act::Rename(d, v) => {
                s.rename(&ids[*d], v).unwrap();
                let model = &mut m[*d];
                if model.cur != *v {
                    for name in model.undo.iter_mut().chain(&mut model.redo) {
                        if *name == model.cur {
                            *name = (*v).into();
                        }
                    }
                    model.cur = (*v).into();
                    model.group = None;
                }
            }
            Act::Fail(d, g) => {
                assert!(s.apply_group(&ids[*d], &bad, &[], Some(g), By::Ui).is_err(), "{}", ctx());
            }
            Act::Restart => {
                for id in &ids {
                    s.with(id, By::Ui, |e| Ok(e.save()?)).unwrap();
                }
                s = sessions(&store);
                for (i, id) in ids.iter().enumerate() {
                    s.open(id).unwrap();
                    quiet(&s, id);
                    m[i].group = None;
                }
            }
        }
        for (d, id) in ids.iter().enumerate() {
            let c = s.snapshot(id).unwrap();
            assert_eq!(
                (c.project.name.as_str(), c.can_undo, c.can_redo),
                (m[d].cur.as_str(), !m[d].undo.is_empty(), !m[d].redo.is_empty()),
                "草稿 {d} 跟模型对不上：{}",
                ctx()
            );
        }
    }
    for (d, id) in ids.iter().enumerate() {
        while !m[d].undo.is_empty() {
            m[d].undo();
            let c = s.undo(id, By::Undo).unwrap();
            assert_eq!(c.project.name, m[d].cur, "撤销时跟模型对不上：种子 {seed}，草稿 {d}，整串：{acts:?}");
        }
        assert!(!s.snapshot(id).unwrap().can_undo, "种子 {seed}：模型撤到底了，草稿还能撤");
        while !m[d].redo.is_empty() {
            m[d].redo();
            let c = s.redo(id, By::Redo).unwrap();
            assert_eq!(c.project.name, m[d].cur, "重做时跟模型对不上：种子 {seed}，草稿 {d}，整串：{acts:?}");
        }
    }
}

fn random_acts(r: &mut Rng, len: usize) -> Vec<Act> {
    let groups = ["拖A", "拖B"];
    (0..len)
        .map(|_| {
            let d = r.below(2) as usize;
            let v = *r.pick(&VALUES);
            match r.below(100) {
                0..=44 => Act::Drag(d, *r.pick(&groups), v),
                45..=52 => Act::Plain(d, v),
                53..=62 => Act::Other(d, *r.pick(&[By::Mcp, By::Ai]), v),
                63..=72 => Act::Undo(d),
                73..=78 => Act::Redo(d),
                79..=84 => Act::Feature(d, v),
                85..=89 => Act::Rename(d, v),
                90..=95 => Act::Fail(d, *r.pick(&groups)),
                _ => Act::Restart,
            }
        })
        .collect()
}

#[test]
fn b118_b119_drag_grouping_matches_the_model() {
    use Act::*;
    let seeds: Vec<Vec<Act>> = vec![
        vec![Drag(0, "拖A", "九"), Undo(0), Other(0, By::Mcp, "外部改"), Drag(0, "拖A", "十")],
        vec![Drag(0, "拖A", "一"), Drag(0, "拖A", "一"), Drag(0, "拖A", "二"), Drag(0, "拖A", "三")],
        vec![Drag(0, "拖A", "一"), Other(0, By::Ai, "二"), Drag(0, "拖A", "三"), Drag(0, "拖A", "四")],
        vec![Drag(0, "拖B", "三"), Feature(0, "三"), Other(0, By::Ai, "四"), Drag(0, "拖B", "一"), Undo(0)],
        vec![Drag(0, "拖A", "一"), Other(0, By::Mcp, "二"), Drag(0, "拖A", "三"), Drag(0, "拖A", "四")],
        vec![Drag(0, "拖A", "一"), Drag(1, "拖A", "二"), Drag(0, "拖A", "三"), Other(1, By::Mcp, "四"), Drag(0, "拖A", "二")],
        vec![Drag(0, "拖A", "一"), Drag(0, "拖A", "二"), Restart, Drag(0, "拖A", "三")],
        vec![Plain(0, "一"), Plain(0, "二"), Plain(0, "一"), Rename(0, "三"), Restart, Undo(0), Undo(0), Redo(0), Redo(0)],
    ];
    for (i, acts) in seeds.iter().enumerate() {
        run_grouping_case(i as u64, acts, false);
    }
    let mut r = Rng::new(0x5118);
    for seed in 0..120 {
        let len = r.range(4, 30) as usize;
        let acts = random_acts(&mut r, len);
        run_grouping_case(1000 + seed, &acts, seed % 30 != 0);
    }
}


#[test]
fn b203_snapshot_never_waits_and_is_the_last_whole_step() {
    let mut r = Rng::new(0x5203);
    for case in 0..24 {
        let t = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::new(t.path().join("P"), t.path().join("T")));
        let id = store.create(Some("快照"), yunxin_app::new_project).unwrap().id;
        let s = Arc::new(sessions(&store));
        let pre = r.range(0, 3);
        for i in 0..pre {
            s.apply(&id, &ops(json!([clip_op(&format!("p{i}"), i * 1_000_000)])), By::Ui).unwrap();
        }
        let base = s.snapshot(&id).unwrap().revision;
        let k = r.range(0, 6);
        let (held, wait_held) = mpsc::channel();
        let (go, wait_go) = mpsc::channel::<()>();
        let (s2, i2) = (s.clone(), id.clone());
        let holder = std::thread::spawn(move || {
            s2.with(&i2, By::Ui, |e| {
                for j in 0..k {
                    e.apply(&ops(json!([clip_op(&format!("j{j}"), (pre + j) * 1_000_000)])), "长活一步")?;
                }
                held.send(()).unwrap();
                wait_go.recv().unwrap();
                Ok(())
            })
            .unwrap();
        });
        wait_held.recv_timeout(WATCHDOG).unwrap();
        let (tx, rx) = mpsc::channel();
        let (s3, i3) = (s.clone(), id.clone());
        std::thread::spawn(move || {
            let snap = s3.snapshot(&i3).unwrap();
            let opened = s3.open_now(&i3).unwrap();
            let _ = tx.send((snap, opened));
        });
        let got = rx.recv_timeout(WATCHDOG);
        go.send(()).unwrap();
        holder.join().unwrap();
        let (snap, (opened, busy)) = got.unwrap_or_else(|_| panic!("种子 {case}：长活拿着草稿时读快照等了锁（pre={pre} k={k}）"));
        assert_eq!(clip_ids(&snap.project).len() as i64, pre + k, "种子 {case}：快照不是最近报出的那一步（pre={pre} k={k}）");
        assert_eq!(snap.revision, base + k as u64, "种子 {case}：快照的版本号不对");
        assert_eq!(opened.project, snap.project, "种子 {case}");
        assert!(busy, "种子 {case}：拿着草稿时该说在忙");
        let (after, busy) = s.open_now(&id).unwrap();
        assert!(!busy && clip_ids(&after.project).len() as i64 == pre + k, "种子 {case}：做完后读到的不对");
    }
}


#[test]
fn b137_long_job_steps_stay_contiguous_and_versions_are_whole() {
    let mut r = Rng::new(0x5137);
    let t = tempfile::tempdir().unwrap();
    let a = new_app(t.path());
    for case in 0..10 {
        let id = a.store.create(Some(&format!("串改{case}")), yunxin_app::new_project).unwrap().id;
        a.sessions.open(&id).unwrap();
        let k = r.range(2, 6);
        let m = r.range(1, 4);
        let jitter: Vec<u64> = (0..16).map(|_| 3 + r.below(6)).collect();
        let (a1, i1, j1) = (a.clone(), id.clone(), jitter.clone());
        let job = std::thread::spawn(move || {
            a1.sessions
                .with(&i1, By::Ui, |e| {
                    for j in 0..k {
                        e.apply(&ops(json!([clip_op(&format!("j{j}"), j * 1_000_000)])), "功能一步")?;
                        std::thread::sleep(Duration::from_millis(j1[j as usize]));
                    }
                    Ok(())
                })
                .unwrap();
        });
        let (a2, i2, j2) = (a.clone(), id.clone(), jitter.clone());
        let other = std::thread::spawn(move || {
            for x in 0..m {
                std::thread::sleep(Duration::from_millis(j2[8 + x as usize]));
                a2.sessions.apply(&i2, &ops(json!([clip_op(&format!("x{x}"), (20 + x) * 1_000_000)])), By::Mcp).unwrap();
            }
        });
        let (a3, i3) = (a.clone(), id.clone());
        let saver = std::thread::spawn(move || {
            for _ in 0..30 {
                yunxin_app::history::keep(&a3, &i3, "后台存");
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        job.join().unwrap();
        other.join().unwrap();
        saver.join().unwrap();
        let mut order = Vec::new();
        let mut now: HashSet<String> = clip_ids(&a.sessions.project(&id).unwrap()).into_iter().collect();
        loop {
            let c = a.sessions.undo(&id, By::Undo).unwrap();
            let after: HashSet<String> = clip_ids(&c.project).into_iter().collect();
            let gone: Vec<String> = now.difference(&after).cloned().collect();
            if gone.is_empty() {
                break;
            }
            order.extend(gone.iter().map(|g| g[..1].to_string()));
            now = after;
        }
        let first = order.iter().position(|w| w == "j").unwrap();
        let last = order.iter().rposition(|w| w == "j").unwrap();
        assert!(order[first..=last].iter().all(|w| w == "j"), "种子 {case}：长活的几步中间串进了别的改动：{order:?}");
        let dir = a.store.dir(&id).unwrap();
        for e in std::fs::read_dir(yunxin_app::history::dir_of(&dir)).into_iter().flatten().flatten() {
            let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
            let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
            if v["reason"] != "后台存" {
                continue;
            }
            let p = Project::from_json(&v["project"].to_string()).unwrap();
            let j = clip_ids(&p).iter().filter(|c| c.starts_with('j')).count() as i64;
            assert!(j == 0 || j == k, "种子 {case}：存下了半截的版本（{j}/{k} 段）");
        }
    }
}


fn long_job(name: &str, by: By, ago: Duration) -> yunxin_app::Job {
    yunxin_app::Job { stop: Reporter::silent(), name: name.into(), since: Instant::now() - ago, by }
}

#[test]
fn b071_long_job_is_named_for_every_feature_and_caller() {
    let t = tempfile::tempdir().unwrap();
    let a = new_app(t.path());
    let mut titles: Vec<(String, String)> = yunxin_engine::tools::actions()
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x["id"].as_str().unwrap().to_string(), x["title"].as_str().unwrap().to_string()))
        .collect();
    titles.push(("highlight_listen".into(), "长片听写".into()));
    titles.push(("没有这个功能".into(), "没有这个功能".into()));
    let mut cases = 0;
    for (name, title) in &titles {
        for by in [By::Ui, By::Mcp, By::Ai] {
            lock(&a.running).clear();
            lock(&a.running).insert("甲".into(), long_job(name, by, yunxin_app::QUICK + Duration::from_secs(1)));
            let e = a.ensure_not_busy("甲").unwrap_err();
            assert_eq!(e.code, "busy", "{name} {by:?}");
            assert!(e.message.contains(&format!("「{title}」")), "{name} {by:?}：{}", e.message);
            assert_eq!(e.message.contains("外面的 AI"), by == By::Mcp, "{name} {by:?}：{}", e.message);
            assert!(a.ensure_not_busy("乙").is_ok(), "别的草稿被 {name} 挡了");
            cases += 1;
        }
    }
    lock(&a.running).clear();
    assert!(cases >= 3 * 3, "功能清单是空的？");
}

#[test]
fn b071_quick_jobs_are_waited_for_and_never_block_other_drafts() {
    let t = tempfile::tempdir().unwrap();
    let a = new_app(t.path());
    let mut r = Rng::new(0x5071);
    for case in 0..12 {
        let forever = Instant::now() + Duration::from_secs(3600);
        lock(&a.running).insert("甲".into(), yunxin_app::Job { stop: Reporter::silent(), name: "yunxin.talk-read".into(), since: forever, by: By::Ui });
        let (a2, (tx, rx)) = (a.clone(), mpsc::channel());
        std::thread::spawn(move || {
            let _ = tx.send(a2.ensure_not_busy("乙").is_ok());
        });
        assert_eq!(rx.recv_timeout(WATCHDOG).ok(), Some(true), "种子 {case}：问别的草稿等了这个草稿的短活");
        let released = Arc::new(AtomicBool::new(false));
        let (a3, r3, wait) = (a.clone(), released.clone(), Duration::from_millis(r.range(5, 25) as u64));
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(wait);
            r3.store(true, Ordering::SeqCst);
            lock(&a3.running).remove("甲");
            a3.freed.notify_all();
        });
        assert!(a.ensure_not_busy("甲").is_ok(), "种子 {case}：短活占着回了 busy");
        assert!(released.load(Ordering::SeqCst), "种子 {case}：没等短活做完就说不忙");
        releaser.join().unwrap();
    }
    for left in [15u64, 40, 90] {
        let since = Instant::now() - (yunxin_app::QUICK - Duration::from_millis(left));
        lock(&a.running).insert("甲".into(), yunxin_app::Job { stop: Reporter::silent(), name: "yunxin.talk-listen".into(), since, by: By::Ui });
        let e = a.ensure_not_busy("甲").unwrap_err();
        assert!(since.elapsed() >= yunxin_app::QUICK, "还差 {left}ms 满 2 秒就说忙了");
        assert_eq!(e.code, "busy");
        lock(&a.running).clear();
    }
}


fn reference(blocks: &[Vec<f32>]) -> Option<yunxin_app::meters::Levels> {
    let frames: Vec<[f32; 2]> = blocks.iter().flat_map(|b| b.chunks_exact(2).map(|f| [f[0], f[1]])).collect();
    if frames.is_empty() {
        return None;
    }
    let mut l = yunxin_app::meters::Levels::default();
    for ch in 0..2 {
        l.peak[ch] = frames.iter().fold(0f32, |m, f| m.max(f[ch].abs()));
        let sum: f64 = frames.iter().map(|f| (f[ch] as f64).powi(2)).sum();
        l.rms[ch] = (sum / frames.len() as f64).sqrt() as f32;
    }
    Some(l)
}

fn feed_all(blocks: &[Vec<f32>]) -> Option<yunxin_app::meters::Levels> {
    let mut m = yunxin_app::meters::Meter::default();
    blocks.iter().for_each(|b| m.feed(b));
    let got = m.take();
    assert!(m.take().is_none(), "报过一次就该清零");
    got
}

#[test]
fn b083_meter_channels_exhaustive_small_blocks() {
    let vals = [0.0f32, 0.05, -0.5, 2.0];
    let mut cases = 0u64;
    for len in 0..=8usize {
        for code in 0..4usize.pow(len as u32) {
            let block: Vec<f32> = (0..len).map(|i| vals[(code / 4usize.pow(i as u32)) % 4]).collect();
            let got = feed_all(std::slice::from_ref(&block));
            let want = reference(std::slice::from_ref(&block));
            assert_eq!(got.map(|g| g.peak), want.map(|w| w.peak), "{block:?}");
            if let (Some(g), Some(w)) = (got, want) {
                for ch in 0..2 {
                    assert!((g.rms[ch] - w.rms[ch]).abs() <= 1e-6 * w.rms[ch].max(1.0), "{block:?} {g:?} {w:?}");
                }
                let swapped: Vec<f32> = block.chunks_exact(2).flat_map(|f| [f[1], f[0]]).collect();
                let s = feed_all(&[swapped]).unwrap();
                assert_eq!((s.peak, s.rms), ([g.peak[1], g.peak[0]], [g.rms[1], g.rms[0]]), "左右对调后没跟着对调：{block:?}");
            }
            cases += 1;
        }
    }
    assert_eq!(cases, (0..=8).map(|n| 4u64.pow(n)).sum::<u64>());
}

#[test]
fn b083_meter_random_blocks_and_preview_chain() {
    let mut r = Rng::new(0x5083);
    let mut cases = 0;
    for case in 0..400u64 {
        let (gl, gr) = if case == 0 { (0.5f32, 0.05f32) } else { (r.unit() as f32 * 2.0, r.unit() as f32 * 2.0) };
        let mut blocks: Vec<Vec<f32>> = Vec::new();
        for _ in 0..r.range(1, 6) {
            let n = r.range(0, 257) as usize;
            blocks.push((0..n).map(|i| (if i % 2 == 0 { gl } else { gr }) * (r.unit() as f32 * 2.0 - 1.0)).collect());
        }
        let cut = r.below(blocks.len() as u64 + 1) as usize;
        let mut m = yunxin_app::meters::Meter::default();
        blocks[..cut].iter().for_each(|b| m.feed(b));
        let first = m.take();
        blocks[cut..].iter().for_each(|b| m.feed(b));
        let second = m.take();
        for (got, want) in [(first, reference(&blocks[..cut])), (second, reference(&blocks[cut..]))] {
            assert_eq!(got.is_some(), want.is_some(), "种子 {case}");
            if let (Some(g), Some(w)) = (got, want) {
                assert_eq!(g.peak, w.peak, "种子 {case}");
                for ch in 0..2 {
                    assert!((g.rms[ch] - w.rms[ch]).abs() <= 1e-5 * w.rms[ch].max(1e-3), "种子 {case} 声道 {ch}：{g:?} {w:?}");
                }
            }
        }
        let gain = r.unit() as f32;
        let meter = Arc::new(Mutex::new(yunxin_app::meters::Meter::default()));
        let all: Vec<f32> = blocks.concat();
        let src = all.clone();
        let g = Arc::new(std::sync::atomic::AtomicU32::new(gain.to_bits()));
        let mut chain = yunxin_app::preview::gained(
            yunxin_app::meters::metered(move |_, out: &mut [f32]| out.copy_from_slice(&src[..out.len()]), meter.clone()),
            g,
        );
        let mut out = vec![0f32; all.len()];
        chain(0, &mut out);
        for (o, x) in out.iter().zip(&all) {
            assert_eq!(*o, if gain == 1.0 { *x } else { *x * gain }, "种子 {case}：送声卡的不是乘过音量的");
        }
        let seen = lock(&meter).take();
        assert_eq!(seen.map(|l| l.peak), reference(&[all]).map(|l| l.peak), "种子 {case}：音量表量的该是乘音量之前的");
        cases += 1;
    }
    assert_eq!(cases, 400);
}


fn keys_of<T: serde::Serialize + Default>() -> Vec<String> {
    serde_json::to_value(T::default()).unwrap().as_object().unwrap().keys().cloned().collect()
}

fn near_misses(k: &str) -> Vec<String> {
    let mut v = vec![
        k.to_uppercase(),
        format!("{}{}", k[..1].to_uppercase(), &k[1..]),
        format!("{k}s"),
        k[..k.len() - 1].to_string(),
        format!("_{k}"),
        format!(" {k}"),
        format!("{k} "),
        k.replace('_', ""),
        k.chars().flat_map(|c| if c.is_uppercase() { vec!['_', c.to_ascii_lowercase()] } else { vec![c] }).collect(),
        k.split('_').enumerate().map(|(i, w)| if i == 0 { w.to_string() } else { format!("{}{}", w[..1].to_uppercase(), &w[1..]) }).collect(),
        k.chars().map(|c| if c.is_ascii_lowercase() { char::from_u32(c as u32 - 'a' as u32 + 'ａ' as u32).unwrap() } else { c }).collect(),
    ];
    v.retain(|x| x != k && !x.is_empty());
    v
}

#[test]
fn b051_unknown_fields_are_always_refused() {
    let mut r = Rng::new(0x5051);
    let structs: [(&str, Vec<String>, fn(&Value) -> bool); 3] = [
        ("ExportOptions", keys_of::<ExportOptions>(), |v| serde_json::from_value::<ExportOptions>(v.clone()).is_ok()),
        ("GifMore", keys_of::<export::GifMore>(), |v| serde_json::from_value::<export::GifMore>(v.clone()).is_ok()),
        ("Rect", vec!["x".into(), "y".into(), "w".into(), "h".into()], |v| serde_json::from_value::<yunxin_app::preview::Rect>(v.clone()).is_ok()),
    ];
    let mut cases = 0;
    for (name, keys, parses) in &structs {
        let base = |with: &[String]| -> Value {
            let mut o = serde_json::Map::new();
            if *name == "Rect" {
                for k in ["x", "y", "w", "h"] {
                    o.insert(k.into(), json!(1.5));
                }
            }
            for k in with {
                o.insert(k.clone(), Value::Null);
            }
            Value::Object(o)
        };
        let known: HashSet<&String> = keys.iter().collect();
        for k in keys {
            if *name != "Rect" {
                assert!(parses(&base(std::slice::from_ref(k))), "{name}.{k} 是认识的字段却不收");
            }
            for bad in near_misses(k) {
                if known.contains(&bad) {
                    continue;
                }
                assert!(!parses(&base(&[bad.clone()])), "{name} 收了写错的字段 {bad:?}（本来是 {k}）");
                cases += 1;
            }
        }
        for _ in 0..300 {
            let len = r.range(1, 12) as usize;
            let s: String = (0..len).map(|_| *r.pick(&['a', 'q', 'Z', '_', '9', '名', ' ', '-', 'é'])).collect();
            if !known.contains(&s) {
                assert!(!parses(&base(&[s.clone()])), "{name} 收了随机字段 {s:?}");
                cases += 1;
            }
        }
    }
    for k in ["sidecarPath", "coverPath", "coverFiles", "sidecar_path", "cover_path", "cover_files"] {
        assert!(serde_json::from_value::<ExportOptions>(json!({ k: "/etc/hosts" })).is_err(), "界面能塞外壳自己定的 {k}");
    }
    assert!(cases > 500, "{cases}");
}

fn case_variants(s: &str) -> Vec<String> {
    let letters: Vec<usize> = s.char_indices().filter(|(_, c)| c.is_ascii_alphabetic()).map(|(i, _)| i).collect();
    (0..1u32 << letters.len())
        .map(|mask| {
            let mut b = s.as_bytes().to_vec();
            for (bit, &i) in letters.iter().enumerate() {
                if mask >> bit & 1 == 1 {
                    b[i] = b[i].to_ascii_uppercase();
                }
            }
            String::from_utf8(b).unwrap()
        })
        .collect()
}

#[test]
fn b051_option_words_exhaustive() {
    let fields: [(&str, &str, &[&str]); 6] = [
        ("ExportOptions", "quality", &["normal", "high", "master"]),
        ("ExportOptions", "codec", &["h264", "hevc", "prores422hq"]),
        ("ExportOptions", "alpha", &["prores4444", "hevc_alpha", "vp9", "png"]),
        ("ExportOptions", "fill", &["contain", "cover"]),
        ("ExportOptions", "sidecar", &["srt", "vtt", "txt"]),
        ("GifMore", "fill", &["contain", "cover"]),
    ];
    let parse = |st: &str, field: &str, v: Value| -> Option<Value> {
        let o = json!({ field: v });
        match st {
            "ExportOptions" => serde_json::from_value::<ExportOptions>(o).ok().map(|x| serde_json::to_value(x).unwrap()[field].clone()),
            _ => serde_json::from_value::<export::GifMore>(o).ok().map(|x| serde_json::to_value(x).unwrap()[field].clone()),
        }
    };
    let mut total = 0;
    for (st, field, words) in fields {
        for w in words {
            for v in case_variants(w).into_iter().chain([format!(" {w}"), format!("{w} "), format!("{w}s"), w.replace('_', "-")]) {
                let got = parse(st, field, json!(v));
                if v == *w {
                    assert_eq!(got, Some(json!(w)), "{st}.{field} 不收 {v:?}");
                } else {
                    assert_eq!(got, None, "{st}.{field} 收了 {v:?}");
                }
                total += 1;
            }
        }
        for other in [json!(1), json!(true), json!([]), json!({}), json!("")] {
            assert_eq!(parse(st, field, other.clone()), None, "{st}.{field} 收了 {other}");
        }
    }
    let providers = ["standard", "chat", "custom"];
    for w in providers {
        for v in case_variants(w) {
            let got = serde_json::from_value::<yunxin_app::settings::AiProvider>(json!(v)).ok();
            assert_eq!(got.is_some(), v == "custom", "AiProvider 收没收 {v:?} 不对");
            total += 1;
        }
    }
    let letters = |w: &str| 1usize << w.chars().filter(char::is_ascii_alphabetic).count();
    let want: usize = fields.iter().flat_map(|f| f.2.iter()).map(|w| letters(w) + 4).sum::<usize>() + providers.into_iter().map(letters).sum::<usize>();
    assert_eq!(total, want);
}

#[test]
fn b051_export_options_round_trip() {
    use export::{AlphaFormat, Fill, Quality, SubFormat, VideoCodec};
    let mut r = Rng::new(0x5052);
    for case in 0..2000 {
        let maybe = |r: &mut Rng| r.chance(50);
        let o = ExportOptions {
            output: maybe(&mut r).then(|| format!("/影片/第{}版.mp4", r.below(100))),
            width: maybe(&mut r).then(|| r.below(5000) as u32),
            height: maybe(&mut r).then(|| r.below(5000) as u32),
            fps: maybe(&mut r).then(|| r.unit() * 120.0),
            codec: maybe(&mut r).then(|| *r.pick(&[VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Prores422hq])),
            alpha: maybe(&mut r).then(|| *r.pick(&[AlphaFormat::Prores4444, AlphaFormat::HevcAlpha, AlphaFormat::Vp9, AlphaFormat::Png])),
            quality: maybe(&mut r).then(|| *r.pick(&[Quality::Normal, Quality::High, Quality::Master])),
            range: maybe(&mut r).then(|| (r.range(-5, 1 << 40), r.range(-5, 1 << 40))),
            timeline: maybe(&mut r).then(|| format!("tl{}", r.below(9))),
            frame: maybe(&mut r).then(|| format!("{}:{}", r.range(1, 20), r.range(1, 20))),
            fill: maybe(&mut r).then(|| *r.pick(&[Fill::Contain, Fill::Cover])),
            bitrate: maybe(&mut r).then(|| r.unit() * 250.0),
            size_mb: maybe(&mut r).then(|| r.unit() * 1e5),
            audio: maybe(&mut r).then(|| r.chance(50)),
            loudness: maybe(&mut r).then(|| -r.unit() * 80.0),
            sidecar: maybe(&mut r).then(|| *r.pick(&[SubFormat::Srt, SubFormat::Vtt, SubFormat::Txt])),
            cover: maybe(&mut r).then(|| r.chance(50)),
            cover_indices: maybe(&mut r).then(|| (0..r.below(4)).map(|i| i as usize).collect()),
            ranges: maybe(&mut r).then(|| (0..r.below(4)).map(|i| (i as i64, i as i64 + 9)).collect()),
            workers: maybe(&mut r).then(|| r.below(16) as usize),
            cover_first: maybe(&mut r).then(|| r.chance(50)),
            template_clip: maybe(&mut r).then(|| "c1".to_string()),
            template_scale: maybe(&mut r).then(|| r.unit() * 3.0),
            ..Default::default()
        };
        let back: ExportOptions = serde_json::from_value(serde_json::to_value(&o).unwrap()).unwrap_or_else(|e| panic!("种子 {case}：{e} {o:?}"));
        assert_eq!(back, o, "种子 {case}");
    }
}


#[test]
fn b011_export_reads_the_same_font_pack_as_preview() {
    let mut r = Rng::new(0x5011);
    for case in 0..6u64 {
        let t = tempfile::tempdir().unwrap();
        let _g = lock(&APP_LOCK);
        let dirs = yunxin_app::dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let a = App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        let pack = vec![yunxin_app::models::font_dir(a.models.store())];
        let id = a.store.create(Some("字体"), yunxin_app::new_project).unwrap().id;
        for step in 0..3 {
            let shop: String = (0..r.below(6)).map(|_| *r.pick(&['云', '鑫', ' ', 'A', '店'])).collect();
            a.settings.set(&json!({ "shop": { "name": shop } })).unwrap();
            (a.refresh_engine)();
            assert_eq!(yunxin_engine::out::face_config().font_dirs, pack, "种子 {case} 第 {step} 次：导出的配置没带字体包");
            let live = a.sessions.with(&id, By::Ui, |e| Ok(e.config.font_dirs.clone())).unwrap().0;
            assert_eq!(live, pack, "种子 {case} 第 {step} 次：草稿的配置没带字体包");
        }
    }
}


#[derive(Default)]
struct Fake {
    plans: Mutex<HashMap<String, (u8, mpsc::Receiver<()>)>>,
    ran: Mutex<Vec<String>>,
    now: AtomicUsize,
    most: AtomicUsize,
}

impl Exporter for Fake {
    fn ready(&self) -> bool {
        true
    }
    fn run(&self, p: &Project, _: &Path, o: &ExportOptions, out: &Path, r: &Reporter) -> Res<Vec<String>> {
        use std::io::Write as _;
        let n = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(n, Ordering::SeqCst);
        lock(&self.ran).push(p.name.clone());
        let (outcome, go) = lock(&self.plans).remove(&p.name).expect("同一个任务做了两遍");
        let _ = go.recv_timeout(WATCHDOG);
        r.report("导出", 1, 2, "");
        let res = if r.is_cancelled() {
            Err(CmdError::new("cancelled", "已停止"))
        } else {
            match outcome {
                0 => (|| -> Res<Vec<String>> {
                    let mut all = vec![out.to_path_buf()];
                    all.extend(o.sidecar_path.clone());
                    all.extend(o.cover_path.clone());
                    for f in all {
                        std::fs::OpenOptions::new().write(true).create_new(true).open(&f)?.write_all(b"new")?;
                    }
                    Ok(vec![])
                })(),
                1 => Err(CmdError::invalid("坏了")),
                2 => Err(CmdError::new("cancelled", "已停止")),
                _ => {
                    self.now.fetch_sub(1, Ordering::SeqCst);
                    panic!("出片崩了（测试故意的）");
                }
            }
        };
        self.now.fetch_sub(1, Ordering::SeqCst);
        res
    }
}

type Seen = Arc<Mutex<Vec<(String, String, String)>>>;

fn collecting(fin: mpsc::Sender<String>) -> (Seen, yunxin_app::Emit) {
    let seen: Seen = Arc::default();
    let s2 = seen.clone();
    let fin = Mutex::new(fin);
    (
        seen,
        Arc::new(move |name: &str, v: Value| {
            let job = v["job"].as_str().unwrap_or_default().to_string();
            lock(&s2).push((name.to_string(), job.clone(), v["state"].as_str().unwrap_or_default().to_string()));
            if name == "export:finished" {
                let _ = lock(&fin).send(job);
            }
        }),
    )
}

fn tiny(name: &str) -> Project {
    let mut p = Project::new(64, 64, yunxin_core::Fps::new(30, 1));
    p.name = name.into();
    p
}

#[test]
fn export_queue_one_at_a_time_never_clobbers_and_ends_once() {
    let mut r = Rng::new(0xE001);
    let pool = ["成片.mp4", "成片.MP4", "成片 (2).mp4", "b.mov", "B.MOV", "片子.mp4"];
    for case in 0..120u64 {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path();
        let mut old = Vec::new();
        for name in pool {
            if r.chance(30) && !dir.join(name).exists() {
                std::fs::write(dir.join(name), format!("old {name}")).unwrap();
                old.push((dir.join(name), std::fs::read(dir.join(name)).unwrap()));
            }
        }
        let fake = Arc::new(Fake::default());
        let (fin_tx, fin) = mpsc::channel();
        let (seen, emit) = collecting(fin_tx);
        let ex = Exports::new(fake.clone(), emit);
        let k = r.range(1, 5) as usize;
        let mut jobs: Vec<ExportJob> = Vec::new();
        let mut plans = Vec::new();
        let mut gos = Vec::new();
        for i in 0..k {
            let outcome = match r.below(100) { 0..=59 => 0, 60..=74 => 1, 75..=89 => 2, _ => 3 };
            let (go, wait) = mpsc::channel();
            lock(&fake.plans).insert(format!("job{i}"), (outcome, wait));
            let o = ExportOptions {
                sidecar: r.chance(40).then_some(export::SubFormat::Srt),
                cover: r.chance(40).then_some(true),
                ..Default::default()
            };
            let j = ex.start("草稿", tiny(&format!("job{i}")), dir.into(), o, dir.join(r.pick(&pool)));
            assert_eq!(j.queued, i > 0, "种子 {case}：前面有在做的，后来的该排队");
            let mut taken = HashSet::new();
            for job in jobs.iter().chain([&j]) {
                for f in std::iter::once(&job.output).chain(&job.files) {
                    assert!(taken.insert(f.to_lowercase()), "种子 {case}：两个排着的任务都要写 {f}");
                }
            }
            for f in std::iter::once(&j.output).chain(&j.files) {
                assert!(!Path::new(f).exists(), "种子 {case}：分到的名字已经有文件了：{f}");
            }
            jobs.push(j);
            plans.push(outcome);
            gos.push(Some(go));
        }
        let mut stopped = HashSet::new();
        let mut next = 0;
        while next < k {
            if gos[next].is_none() {
                next += 1;
            } else if r.chance(25) {
                let i = r.range(next as i64, k as i64 - 1) as usize;
                ex.cancel(&jobs[i].job).unwrap();
                stopped.insert(i);
                gos[i] = None;
            } else {
                gos[next].take().unwrap().send(()).unwrap();
                next += 1;
            }
        }
        let mut ended = HashSet::new();
        while ended.len() < k {
            let j = fin.recv_timeout(WATCHDOG).unwrap_or_else(|_| panic!("种子 {case}：有任务一直没结束"));
            assert!(ended.insert(j.clone()), "种子 {case}：{j} 结束了两次");
        }
        let finals: HashMap<String, ExportJob> = ex.jobs().into_iter().map(|j| (j.job.clone(), j)).collect();
        let seen = lock(&seen).clone();
        let ran = lock(&fake.ran).clone();
        let ran_idx: Vec<usize> = ran.iter().map(|n| n[3..].parse().unwrap()).collect();
        assert!(ran_idx.windows(2).all(|w| w[0] < w[1]), "种子 {case}：没按先后做：{ran:?}");
        assert!(fake.most.load(Ordering::SeqCst) <= 1, "种子 {case}：同时做了两个");
        for (i, j) in jobs.iter().enumerate() {
            let mine: Vec<&(String, String, String)> = seen.iter().filter(|e| e.1 == j.job).collect();
            assert_eq!(mine.iter().filter(|e| e.0 == "export:finished").count(), 1, "种子 {case} 任务 {i}");
            assert_eq!(mine.last().unwrap().0, "export:finished", "种子 {case} 任务 {i}：结束以后还有事件");
            let end = &finals[&j.job];
            let output = Path::new(&j.output);
            if stopped.contains(&i) {
                assert_eq!(end.state, "cancelled", "种子 {case} 任务 {i}");
                assert!(!output.exists(), "种子 {case} 任务 {i}：停了还留了成片");
                continue;
            }
            assert!(ran_idx.contains(&i), "种子 {case}：任务 {i} 没停却没做");
            match plans[i] {
                0 => {
                    assert_eq!((end.state, end.progress), ("done", 1.0), "种子 {case} 任务 {i}：{:?}", end.error);
                    assert_eq!(std::fs::read(output).unwrap(), b"new");
                    assert_eq!(end.files, j.files, "种子 {case} 任务 {i}");
                }
                1 => assert_eq!((end.state, end.error.as_deref()), ("failed", Some("坏了")), "种子 {case} 任务 {i}"),
                2 => assert_eq!(end.state, "cancelled", "种子 {case} 任务 {i}"),
                _ => assert_eq!((end.state, end.error.as_deref()), ("failed", Some("导出意外中断，请重试")), "种子 {case} 任务 {i}"),
            }
        }
        for (f, bytes) in &old {
            assert_eq!(&std::fs::read(f).unwrap(), bytes, "种子 {case}：已有的 {} 被改了", f.display());
        }
    }
}

#[test]
fn export_queue_names_differing_only_in_unicode_form_do_not_collide() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    let fake = Arc::new(Fake::default());
    let (fin_tx, fin) = mpsc::channel();
    let (_seen, emit) = collecting(fin_tx);
    let ex = Exports::new(fake.clone(), emit);
    let mut gos = Vec::new();
    let mut jobs = Vec::new();
    for (i, name) in ["caf\u{e9}.mp4", "cafe\u{301}.mp4"].iter().enumerate() {
        let (go, wait) = mpsc::channel();
        lock(&fake.plans).insert(format!("job{i}"), (0, wait));
        jobs.push(ex.start("草稿", tiny(&format!("job{i}")), dir.into(), ExportOptions::default(), dir.join(name)));
        gos.push(go);
    }
    gos.into_iter().for_each(|g| g.send(()).unwrap());
    for _ in 0..2 {
        fin.recv_timeout(WATCHDOG).unwrap();
    }
    for j in ex.jobs() {
        assert_eq!(j.state, "done", "{} 没导出来：{:?}", j.output, j.error);
    }
    assert!(jobs[1].output.ends_with(" (2).mp4"));
}

#[test]
fn export_history_restores_what_was_there() {
    let mut r = Rng::new(0xE002);
    for case in 0..24u64 {
        let t = tempfile::tempdir().unwrap();
        let history = t.path().join("jobs");
        let fake = Arc::new(Fake::default());
        let (fin_tx, fin) = mpsc::channel();
        let (_seen, emit) = collecting(fin_tx);
        let ex = Exports::new(fake.clone(), emit).with_history(history.clone());
        let k = r.range(1, 5) as usize;
        let hang = r.chance(40);
        let mut gos = Vec::new();
        let mut video = Vec::new();
        for i in 0..k {
            let outcome = *r.pick(&[0u8, 0, 1, 2]);
            let (go, wait) = mpsc::channel();
            lock(&fake.plans).insert(format!("job{i}"), (outcome, wait));
            let out = t.path().join(format!("片{i}.mp4"));
            let with_request = r.chance(60);
            let j = if with_request {
                let o = ExportOptions { sidecar: r.chance(50).then_some(export::SubFormat::Vtt), fps: Some(25.0), ..Default::default() };
                ex.start("草稿", tiny(&format!("job{i}")), t.path().into(), o, out)
            } else {
                let fake = fake.clone();
                let p = tiny(&format!("job{i}"));
                ex.spawn("草稿", "gif", out, move |o, r| fake.run(&p, Path::new("."), &ExportOptions::default(), o, r))
            };
            video.push((j.job.clone(), with_request));
            gos.push(go);
        }
        let last = gos.pop().unwrap();
        gos.into_iter().for_each(|g| g.send(()).unwrap());
        if !hang {
            last.send(()).unwrap();
        }
        for _ in 0..k - usize::from(hang) {
            fin.recv_timeout(WATCHDOG).unwrap();
        }
        let live: HashMap<String, ExportJob> = ex.jobs().into_iter().map(|j| (j.job.clone(), j)).collect();
        let back = Exports::new(Arc::new(Fake::default()), Arc::new(|_: &str, _| {})).with_history(history.clone());
        let restored: HashMap<String, ExportJob> = back.jobs().into_iter().map(|j| (j.job.clone(), j)).collect();
        assert_eq!(restored.len(), k, "种子 {case}：读回来的任务数不对");
        for (job, with_request) in &video {
            let (l, b) = (&live[job], &restored[job]);
            assert!(b.restored && !b.queued && b.persistence_error.is_none(), "种子 {case} {job}");
            if l.state == "running" {
                assert_eq!((b.state, b.interrupted, b.error.as_deref()), ("failed", true, Some("上次导出中断")), "种子 {case} {job}");
                assert!(b.files.is_empty(), "种子 {case} {job}：中断的任务还挂着随片文件");
                assert_eq!(b.retryable, *with_request, "种子 {case} {job}");
            } else {
                let strip = |j: &ExportJob| {
                    let mut v = serde_json::to_value(j).unwrap();
                    v.as_object_mut().unwrap().remove("restored");
                    v
                };
                assert_eq!(strip(b), strip(l), "种子 {case} {job}：读回来的跟关之前不一样");
                assert_eq!(b.retryable, *with_request && b.state != "done", "种子 {case} {job}");
            }
        }
        let max = restored.keys().map(|j| j[1..].parse::<u64>().unwrap()).max().unwrap();
        let fresh = back.spawn("草稿", "audio", t.path().join("新.m4a"), |_, _| Ok(vec![]));
        assert!(fresh.job[1..].parse::<u64>().unwrap() > max, "种子 {case}：新任务编号 {} 撞上了旧的", fresh.job);
        drop(last);
        if hang {
            fin.recv_timeout(WATCHDOG).unwrap();
        }
    }
}


fn allowed(alpha: Option<export::AlphaFormat>, codec: Option<export::VideoCodec>, ext: &str, bitrate: bool, size: bool, cover_first: bool) -> bool {
    use export::{AlphaFormat as A, VideoCodec as V};
    let ext = ext.to_ascii_lowercase();
    if alpha.is_some() && codec.is_some() || bitrate && size {
        return false;
    }
    if cover_first && (alpha.is_some() || codec == Some(V::Prores422hq)) {
        return false;
    }
    if (bitrate || size) && (matches!(alpha, Some(A::Prores4444 | A::Png)) || codec == Some(V::Prores422hq)) {
        return false;
    }
    if size && alpha.is_some() {
        return false;
    }
    match alpha {
        Some(a) => ext == a.ext(),
        None if ext == "webm" || ext == "zip" => false,
        None if codec == Some(V::Prores422hq) => ext == "mov",
        None => true,
    }
}

#[test]
fn export_option_combinations_exhaustive() {
    use export::{AlphaFormat as A, VideoCodec as V};
    use yunxin_export::Container;
    let t = tempfile::tempdir().unwrap();
    let mut n = 0;
    for alpha in [None, Some(A::Prores4444), Some(A::HevcAlpha), Some(A::Vp9), Some(A::Png)] {
        for codec in [None, Some(V::H264), Some(V::Hevc), Some(V::Prores422hq)] {
            for ext in ["mp4", "MP4", "mov", "Mov", "webm", "zip", "gif", "wav", ""] {
                for (bitrate, size, cover_first) in (0..8).map(|b| (b & 1 == 1, b & 2 == 2, b & 4 == 4)) {
                    let o = ExportOptions {
                        alpha,
                        codec,
                        bitrate: bitrate.then_some(8.0),
                        size_mb: size.then_some(50.0),
                        cover_first: cover_first.then_some(true),
                        ..Default::default()
                    };
                    let out = t.path().join(if ext.is_empty() { "片".to_string() } else { format!("片.{ext}") });
                    let got = export::to_export_options(&o, &out);
                    let want = allowed(alpha, codec, ext, bitrate, size, cover_first);
                    if ["gif", "wav", ""].contains(&ext) && alpha.is_none() {
                        assert_eq!(got.is_ok(), allowed(alpha, codec, "mp4", bitrate, size, cover_first), "{o:?} {ext}");
                    } else {
                        assert_eq!(got.is_ok(), want, "{o:?} .{ext}：{:?}", got.err().map(|e| e.message));
                    }
                    let given = ExportOptions { output: Some(out.display().to_string()), ..o.clone() };
                    let exts: Vec<&str> = match (alpha, codec) {
                        (Some(a), _) => vec![a.ext()],
                        (None, Some(V::Prores422hq)) => vec!["mov"],
                        _ => vec!["mp4", "mov"],
                    };
                    let picked = Exports::output_for(&given, "片", t.path());
                    assert_eq!(picked.is_ok(), want && exts.contains(&ext.to_ascii_lowercase().as_str()), "给了 .{ext}：{o:?}");
                    if let Ok(p) = picked {
                        let c = export::to_export_options(&o, &p).unwrap().container;
                        let e = p.extension().unwrap().to_string_lossy().to_ascii_lowercase();
                        assert_eq!(c, match e.as_str() { "mov" => Container::Mov, "webm" => Container::Webm, "zip" => Container::Zip, _ => Container::Mp4 });
                    }
                    let auto = Exports::output_for(&o, "片", t.path());
                    let auto_ext = exts[0];
                    assert_eq!(auto.is_ok(), allowed(alpha, codec, auto_ext, bitrate, size, cover_first), "不给存哪：{o:?}");
                    n += 1;
                }
            }
        }
    }
    assert_eq!(n, 5 * 4 * 9 * 8);
}

#[test]
fn export_frame_rate_grid_exhaustive() {
    let p = Path::new("/x/a.mp4");
    for i in 1000..=120_000u32 {
        let f = i as f64 / 1000.0;
        let got = export::to_export_options(&ExportOptions { fps: Some(f), ..Default::default() }, p).unwrap().fps.unwrap();
        let v = got.num as f64 / got.den as f64;
        assert!((v - f).abs() <= 0.5 + 1e-9, "{f} → {}/{}", got.num, got.den);
        let ntsc = [24u32, 30, 48, 60, 120].iter().any(|&n| (f - n as f64 * 1000.0 / 1001.0).abs() < 0.01);
        assert_eq!(got.den == 1001, ntsc, "{f} → {}/{}", got.num, got.den);
    }
    for f in [0.0, 0.999, 120.001, -30.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(export::to_export_options(&ExportOptions { fps: Some(f), ..Default::default() }, p).is_err(), "{f}");
    }
}

fn film(us: i64) -> Project {
    Project::from_json(&format!(
        r##"{{"version":1,"stage":{{"width":64,"height":64,"fps":{{"num":30,"den":1}}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
        {{"id":"c1","start":0,"src_in":0,"src_out":{us},"source":{{"type":"solid","color":"#336699"}}}}]}}]}}"##
    ))
    .unwrap()
}

#[test]
fn export_size_target_never_exceeds_and_suggestion_is_enough() {
    let mut r = Rng::new(0xE003);
    let mut cases = 0;
    for case in 0..4000u64 {
        let total = match r.below(4) { 0 => r.range(1, 1_000_000), 1 => r.range(1, 60) * 1_000_000, _ => r.range(1, 36_000_000_000) };
        let p = film(total);
        let mb = if r.chance(50) { 0.1 + r.unit() * 5.0 } else { 0.1 + r.unit() * 99_999.9 };
        let audio = r.chance(50);
        let range = r.chance(30).then(|| {
            let a = r.range(0, total - 1);
            (a, r.range(a + 1, total))
        });
        let secs = range.map_or(total, |(a, b)| b - a).max(1) as f64 / 1e6;
        match export::size_bitrate(mb, &p, range, audio) {
            Ok(yunxin_export::Bitrate::Cap(k)) => {
                let bytes = (k as f64 * 1000.0 + if audio { 192_000.0 } else { 0.0 }) * secs / 8.0 / 0.995;
                assert!(k <= 400_000, "种子 {case}");
                assert!(bytes <= mb * 1e6 * 1.000_001, "种子 {case}：{mb} MB、{secs} 秒、声音 {audio} → {k} kb/s 要 {bytes} 字节");
            }
            Ok(other) => panic!("种子 {case}：{other:?}"),
            Err(e) => {
                let least: f64 = e.message.split("至少要 ").nth(1).and_then(|s| s.split(' ').next()).and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| panic!("种子 {case}：报错没说至少要多大：{}", e.message));
                assert!(least > mb, "种子 {case}：说至少 {least} MB，可给的 {mb} 已经比它大");
                assert!(export::size_bitrate(least, &p, range, audio).is_ok(), "种子 {case}：照说的 {least} MB 再导还是太小（{secs} 秒，声音 {audio}）");
            }
        }
        cases += 1;
    }
    assert_eq!(cases, 4000);
}


fn wild_name(r: &mut Rng) -> String {
    let parts = ["/", "..", ".", "\\", ":", "\0", "\n", "\u{7f}", " ", "店", "é", "\u{202e}", "a", "mp4", "(2)", "~"];
    let n = r.range(0, 10);
    let mut s: String = (0..n).map(|_| *r.pick(&parts)).collect();
    if r.chance(3) {
        s = "长".repeat(r.range(60, 120) as usize);
    }
    s
}

#[test]
fn out_path_stays_in_folder_and_never_reuses_a_name() {
    let mut r = Rng::new(0xE004);
    let t = tempfile::tempdir().unwrap();
    let folder = t.path().join("导出");
    for case in 0..1500u64 {
        let stem = wild_name(&mut r);
        let choices: [&[&str]; 4] = [&["mp4", "mov"], &["srt"], &["gif"], &["wav"]];
        let exts: &[&str] = *r.pick(&choices);
        let p = export::out_path(None, exts, &folder, &stem).unwrap_or_else(|e| panic!("种子 {case} {stem:?}：{e:?}"));
        assert_eq!(p.parent(), Some(folder.as_path()), "种子 {case}：{stem:?} 定到了 {}", p.display());
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.ends_with(&format!(".{}", exts[0])), "种子 {case}：{name}");
        assert!(!name.contains('/') && !name.chars().any(char::is_control), "种子 {case}：{name:?}");
        assert!(p.symlink_metadata().is_err(), "种子 {case}：{name} 已经有了");
        if name.len() < 200 && r.chance(50) {
            std::fs::write(&p, b"x").unwrap();
            let again = export::out_path(None, exts, &folder, &stem).unwrap();
            assert_ne!(again, p, "种子 {case}：同名的又给了一遍");
        }
        let rel = format!("{stem}.{}", exts[0]);
        if !Path::new(&rel).is_absolute() {
            assert!(export::out_path(Some(&rel), exts, &folder, "x").is_err(), "种子 {case}：收了相对路径 {rel:?}");
        }
        let abs = t.path().join("给的").join(format!("片{case}.{}", exts[0].to_uppercase()));
        assert_eq!(export::out_path(Some(&abs.display().to_string()), exts, &folder, "x").unwrap(), abs, "种子 {case}");
        let wrong = t.path().join(format!("片{case}.exe"));
        assert!(export::out_path(Some(&wrong.display().to_string()), exts, &folder, "x").is_err(), "种子 {case}");
    }
}

#[test]
fn unique_is_free_same_folder_same_extension() {
    let mut r = Rng::new(0xE005);
    for case in 0..300u64 {
        let t = tempfile::tempdir().unwrap();
        let stem = *r.pick(&["a", "成片", "a.b", "x (2)", " 空格 "]);
        let ext = *r.pick(&["mp4", "srt", "jpg", "WAV"]);
        for n in 1..=r.range(0, 12) {
            if r.chance(70) {
                let name = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") };
                std::fs::write(t.path().join(name), b"old").unwrap();
            }
        }
        let want = t.path().join(format!("{stem}.{ext}"));
        let got = export::unique(want.clone());
        assert!(got.symlink_metadata().is_err(), "种子 {case}：给了已有的 {}", got.display());
        assert_eq!(got.parent(), want.parent(), "种子 {case}");
        assert_eq!(got.extension(), want.extension(), "种子 {case}");
        assert!(got.file_stem().unwrap().to_string_lossy().starts_with(stem), "种子 {case}");
        if want.symlink_metadata().is_err() {
            assert_eq!(got, want, "种子 {case}");
        }
    }
}


#[test]
fn record_wav_header_and_samples_round_trip() {
    let mut r = Rng::new(0xA001);
    for case in 0..800u64 {
        let rate = *r.pick(&[1u32, 8000, 16000, 44100, 48000, 96000, 384_000]);
        let n = r.range(0, 600) as usize;
        let samples: Vec<f32> = (0..n)
            .map(|_| match r.below(20) { 0 => f32::NAN, 1 => f32::INFINITY, 2 => f32::NEG_INFINITY, 3 => 1.0, 4 => -1.0, _ => (r.unit() * 4.0 - 2.0) as f32 })
            .collect();
        let w = yunxin_app::record::wav(&samples, rate);
        let u32_at = |i: usize| u32::from_le_bytes(w[i..i + 4].try_into().unwrap());
        assert_eq!(w.len(), 44 + 2 * n, "种子 {case}");
        assert_eq!((&w[0..4], &w[8..16], &w[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]), "种子 {case}");
        assert_eq!((u32_at(4), u32_at(16), u32_at(24), u32_at(28), u32_at(40)), (w.len() as u32 - 8, 16, rate, rate * 2, 2 * n as u32), "种子 {case}");
        assert_eq!((u16::from_le_bytes([w[20], w[21]]), u16::from_le_bytes([w[22], w[23]]), u16::from_le_bytes([w[34], w[35]])), (1, 1, 16), "种子 {case}");
        for (i, s) in samples.iter().enumerate() {
            let got = i16::from_le_bytes([w[44 + 2 * i], w[45 + 2 * i]]);
            let want = if s.is_nan() { 0 } else { (s.clamp(-1.0, 1.0) * 32767.0) as i16 };
            assert_eq!(got, want, "种子 {case} 第 {i} 个 {s}");
        }
    }
}

fn instant_mic(next: Arc<Mutex<(u32, usize, bool)>>) -> yunxin_app::record::Mic {
    Arc::new(move |mut sink: yunxin_app::record::Sink| {
        let (rate, n, broken) = *lock(&next);
        if broken {
            return Err("这台电脑没找到麦克风".into());
        }
        let block: Vec<f32> = (0..n).map(|i| (i as f32 * 0.07).sin() * 0.5).collect();
        sink(&block);
        Ok((rate, Box::new(|| {}) as yunxin_app::record::Stop))
    })
}

#[test]
fn recorder_one_take_never_clobbers_and_writes_exactly_the_take() {
    let mut r = Rng::new(0xA002);
    for case in 0..150u64 {
        let t = tempfile::tempdir().unwrap();
        let base = t.path();
        let draft = base.join("草稿");
        std::fs::create_dir_all(&draft).unwrap();
        let keep = base.join("已有.wav");
        std::fs::write(&keep, b"keep-me").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&keep, base.join("软链.wav")).unwrap();
        let next = Arc::new(Mutex::new((16000u32, 0usize, false)));
        let rec = yunxin_app::record::Recorder::new(instant_mic(next.clone()));
        let mut protected: HashMap<PathBuf, Vec<u8>> = HashMap::from([(keep.clone(), b"keep-me".to_vec())]);
        let mut cur: Option<(&str, Option<PathBuf>, bool, PathBuf, usize, u32, i64)> = None;
        for step in 0..r.range(4, 16) {
            let ctx = format!("种子 {case} 第 {step} 步");
            let id = *r.pick(&["甲", "乙"]);
            if r.chance(55) {
                let rate = *r.pick(&[8000u32, 16000, 48000]);
                let n = if r.chance(20) { r.range(0, rate as i64 / 10 - 1) as usize } else { r.range(rate as i64 / 10, rate as i64) as usize };
                let broken = r.chance(10);
                *lock(&next) = (rate, n, broken);
                let at = r.range(-2_000_000, 9_000_000);
                let approved = r.chance(25);
                let given: Option<String> = match r.below(8) {
                    0 | 1 => None,
                    2 => Some(base.join(format!("新{case}-{step}.wav")).display().to_string()),
                    3 => Some(keep.display().to_string()),
                    4 => Some("相对.wav".into()),
                    5 => Some(base.join("不对.mp3").display().to_string()),
                    6 => Some(base.join("软链.wav").display().to_string()),
                    _ => Some(base.join(format!("大写{case}-{step}.WAV")).display().to_string()),
                };
                let got = rec.start_checked(id, &draft, at, given.as_deref(), approved);
                let bad_path = given.as_deref().is_some_and(|g| !Path::new(g).is_absolute() || g.ends_with(".mp3") || g.contains("软链"));
                match (&cur, got) {
                    (Some(_), Err(e)) => assert_eq!(e.code, "busy", "{ctx}"),
                    (Some(_), Ok(p)) => panic!("{ctx}：正在录又开了一段 {}", p.display()),
                    (None, Err(e)) => {
                        assert!(bad_path || broken, "{ctx}：好好的开不了：{e:?}");
                        assert_eq!(e.code, if bad_path { "invalid" } else { "denied" }, "{ctx}");
                    }
                    (None, Ok(p)) => {
                        assert!(!bad_path && !broken, "{ctx}：该拒的收了 {given:?}");
                        assert!(p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")), "{ctx}：{}", p.display());
                        match &given {
                            None => assert!(p.starts_with(draft.join("assets/录音")), "{ctx}：{}", p.display()),
                            Some(g) if approved => assert_eq!(p, Path::new(g), "{ctx}"),
                            Some(g) => assert_eq!(p == Path::new(g), !Path::new(g).exists(), "{ctx}：已有的没换名，或者没有的换了名"),
                        }
                        cur = Some((id, given.map(PathBuf::from), approved, p, n, rate, at));
                    }
                }
                if let Some((_, _, false, p, ..)) = &cur {
                    if r.chance(20) && !p.exists() {
                        std::fs::write(p, b"planted").unwrap();
                        protected.insert(p.clone(), b"planted".to_vec());
                    }
                }
            } else {
                let got = rec.stop(id);
                match cur.take() {
                    Some(c) if c.0 == id => {
                        let (_, _, approved, p, n, rate, at) = c;
                        if n < rate as usize / 10 {
                            let e = got.err().unwrap_or_else(|| panic!("{ctx}：不到 0.1 秒也写了"));
                            assert_eq!(e.code, "invalid", "{ctx}");
                            assert_eq!(std::fs::read(&p).ok(), protected.get(&p).cloned(), "{ctx}：太短却动了文件");
                        } else {
                            let done = got.unwrap_or_else(|e| panic!("{ctx}：{e:?}"));
                            if approved {
                                assert_eq!(done.path, p, "{ctx}");
                            } else {
                                assert!(!protected.contains_key(&done.path), "{ctx}：写到了已有的 {}", done.path.display());
                            }
                            let samples: Vec<f32> = (0..n).map(|i| (i as f32 * 0.07).sin() * 0.5).collect();
                            assert_eq!(std::fs::read(&done.path).unwrap(), yunxin_app::record::wav(&samples, rate), "{ctx}");
                            assert_eq!(done.len, (n as f64 * 1e6 / rate as f64).round() as i64, "{ctx}");
                            assert_eq!(done.at, at.max(0), "{ctx}");
                            protected.insert(done.path.clone(), std::fs::read(&done.path).unwrap());
                        }
                        assert_eq!(rec.recording(), None, "{ctx}");
                    }
                    other => {
                        assert_eq!(got.err().map(|e| e.code), Some("invalid".to_string()), "{ctx}：没在录这个草稿却停成了");
                        assert_eq!(rec.recording().as_deref(), other.as_ref().map(|c| c.0), "{ctx}：停错草稿把正在录的打断了");
                        cur = other;
                    }
                }
            }
            for (f, bytes) in &protected {
                assert_eq!(&std::fs::read(f).unwrap(), bytes, "{ctx}：{} 被改了", f.display());
            }
        }
    }
}

#[test]
fn record_stop_places_without_overlap() {
    let mut r = Rng::new(0xA003);
    let t = tempfile::tempdir().unwrap();
    let dirs = yunxin_app::dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
    let mut app = {
        let _g = lock(&APP_LOCK);
        App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap()
    };
    let next = Arc::new(Mutex::new((16000u32, 0usize, false)));
    app.recorder = yunxin_app::record::Recorder::new(instant_mic(next.clone()));
    for draft in 0..3 {
        let id = app.store.create(Some(&format!("录音{draft}")), yunxin_app::new_project).unwrap().id;
        let dir = app.store.dir(&id).unwrap();
        for step in 0..14 {
            let ctx = format!("草稿 {draft} 第 {step} 段");
            let before = app.sessions.project(&id).unwrap();
            let rec_tracks: Vec<&yunxin_core::Track> = before.tracks.iter().filter(|t| t.name == "录音").collect();
            if !rec_tracks.is_empty() && r.chance(25) {
                let tr = r.pick(&rec_tracks);
                let op = json!([{ "op": "set_track", "track": tr.id.0, "path": "/locked", "value": !tr.locked }]);
                app.sessions.apply(&id, &ops(op), By::Ui).unwrap();
                continue;
            }
            let n = r.range(1600, 32000) as usize;
            *lock(&next) = (16000, n, false);
            let at = r.range(0, 8) * 500_000;
            let len = (n as f64 * 1e6 / 16000.0).round() as i64;
            app.recorder.start(&id, &dir, at, None).unwrap();
            std::thread::sleep(Duration::from_millis(2));
            let got = app.record_stop(&id).unwrap_or_else(|e| panic!("{ctx}：{e:?}"));
            let p = app.sessions.project(&id).unwrap();
            let clip = got["clip"].as_str().unwrap();
            let (tr, c) = p.tracks.iter().find_map(|t| t.clips.iter().find(|c| c.id.0 == clip).map(|c| (t, c))).expect("新的一段不在时间线上");
            assert_eq!((c.start, c.len(), tr.name.as_str(), tr.locked), (at, len, "录音", false), "{ctx}");
            let room = |t: &yunxin_core::Track| !t.locked && t.clips.iter().all(|c| c.end() <= at || c.start >= at + len);
            let was_there = before.tracks.iter().any(|t| t.id == tr.id);
            if !was_there {
                assert!(!before.tracks.iter().filter(|t| t.name == "录音").any(room), "{ctx}：有地方放却新开了一条轨");
            }
            for t in p.tracks.iter().filter(|t| t.name == "录音") {
                let mut spans: Vec<(i64, i64)> = t.clips.iter().map(|c| (c.start, c.end())).collect();
                spans.sort();
                assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0), "{ctx}：录音轨上重叠了：{spans:?}");
            }
        }
    }
}


#[test]
fn play_only_opens_exported_media() {
    let t = tempfile::tempdir().unwrap();
    let mut played = Vec::new();
    let mut r = Rng::new(0x9A7);
    let exts = ["mp4", "MOV", "webm", "m4a", "mp3", "wav", "gif", "app", "command", "COMMAND", "sh", "exe", "html", "pdf", "txt", "mp4.command", ""];
    let mut want = Vec::new();
    for case in 0..400u64 {
        let ext = *r.pick(&exts);
        let name = if ext.is_empty() { format!("f{case}") } else { format!("f{case}.{ext}") };
        let p = t.path().join(&name);
        let playable = ["mp4", "mov", "webm", "m4a", "mp3", "wav", "gif"].contains(&ext.to_ascii_lowercase().as_str());
        let (path, ok) = match r.below(6) {
            0 => (name.clone(), false),
            1 => (p.display().to_string(), false),
            2 => {
                std::fs::create_dir_all(&p).unwrap();
                (p.display().to_string(), false)
            }
            3 => {
                let real = t.path().join(format!("real{case}.mp4"));
                std::fs::write(&real, b"x").unwrap();
                std::os::unix::fs::symlink(&real, &p).unwrap();
                (p.display().to_string(), false)
            }
            _ => {
                std::fs::write(&p, b"x").unwrap();
                (p.display().to_string(), playable)
            }
        };
        let got = export::play_with(&path, |p| {
            played.push(p.to_string());
            Ok(())
        });
        assert_eq!(got.is_ok(), ok, "种子 {case}：{path:?}");
        if ok {
            want.push(path);
        }
    }
    assert_eq!(played, want);
}

#[test]
fn b071_housekeeping_never_takes_the_busy_slot() {
    let t = tempfile::tempdir().unwrap();
    let a = new_app(t.path());
    let id = a.store.create(Some("杂活"), yunxin_app::new_project).unwrap().id;
    a.sessions.apply(&id, &ops(json!([clip_op("c0", 0)])), By::Ui).unwrap();
    let mut r = Rng::new(0x5072);
    let stop = Arc::new(AtomicBool::new(false));
    let workers: Vec<_> = (0..3)
        .map(|w| {
            let (a, id, stop) = (a.clone(), id.clone(), stop.clone());
            let plan: Vec<u64> = (0..64).map(|_| r.below(3)).collect();
            std::thread::spawn(move || {
                let mut n = 0;
                while !stop.load(Ordering::SeqCst) {
                    match plan[n % plan.len()] {
                        0 => yunxin_app::history::keep(&a, &id, "后台存"),
                        1 => {
                            yunxin_app::cache::usage(&a);
                        }
                        _ => {
                            let _ = yunxin_app::history::list(&a, &id);
                        }
                    }
                    n += 1;
                    std::thread::sleep(Duration::from_millis(1 + w));
                }
            })
        })
        .collect();
    for i in 1..=12 {
        if let Err(e) = a.run_feature(&id, "yunxin.auto-clean", &json!({ "what": "music" })) {
            panic!("第 {i} 次点功能被后台杂活挡了：{e:?}");
        }
        a.sessions.apply(&id, &ops(json!([clip_op(&format!("c{i}"), i * 1_000_000)])), By::Ui).unwrap();
    }
    stop.store(true, Ordering::SeqCst);
    workers.into_iter().for_each(|w| w.join().unwrap());
    assert!(lock(&a.running).is_empty(), "后台杂活占了「正在跑」");
    assert_eq!(clip_ids(&a.sessions.project(&id).unwrap()).len(), 13);
}
