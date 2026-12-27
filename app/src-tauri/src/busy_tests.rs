
use crate::{editor::By, history, App, Job, QUICK};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub(crate) const WATCHDOG: Duration = Duration::from_secs(60);

pub(crate) fn until(what: &str, ok: impl Fn() -> bool) {
    let t0 = Instant::now();
    while !ok() {
        assert!(t0.elapsed() < WATCHDOG, "等不到：{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn at_once<T: Send + 'static>(a: &App, what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let before = a.settle_waits.load(Ordering::SeqCst);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    let got = rx.recv_timeout(WATCHDOG).unwrap_or_else(|_| panic!("{what}：干等着没回来（锁或长活还拿着）"));
    assert_eq!(a.settle_waits.load(Ordering::SeqCst), before, "{what}：在「在忙」规矩里排队等了");
    got
}

#[derive(Default)]
pub(crate) struct Gate {
    st: Mutex<(bool, usize, bool)>,
    cv: Condvar,
}

impl Gate {
    pub(crate) fn close(&self) {
        *self.st.lock().unwrap() = (true, 0, false);
    }
    pub(crate) fn pass(&self, after: usize) {
        let mut g = self.st.lock().unwrap();
        g.1 += 1;
        if g.0 && g.1 >= after {
            g.2 = true;
            self.cv.notify_all();
            while g.0 {
                g = self.cv.wait(g).unwrap();
            }
            g.2 = false;
        }
    }
    pub(crate) fn parked(&self) -> bool {
        self.st.lock().unwrap().2
    }
    pub(crate) fn open(&self) {
        self.st.lock().unwrap().0 = false;
        self.cv.notify_all();
    }
}

fn app(t: &Path) -> Arc<App> {
    let dirs = crate::dirs::Dirs::new(t.join("data"), t.join("cache"), &t.join("movies"));
    Arc::new(App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap())
}

fn ops(v: Value) -> Vec<yunxin_core::Op> {
    serde_json::from_value(v).unwrap()
}

fn clip(id: &str, start: i64) -> Value {
    json!({"op": "add_clip", "track": "t1", "clip": {"id": id, "start": start, "src_in": 0, "src_out": 2_000_000,
        "source": {"type": "video", "path": "a.mp4", "duration": 10_000_000}}})
}

fn clips(p: &yunxin_core::Project) -> usize {
    p.tracks.iter().map(|t| t.clips.len()).sum()
}

fn hold(a: &App, id: &str, name: &str, ago: Duration) {
    let since = Instant::now() - ago;
    a.running.lock().unwrap().insert(id.into(), Job { stop: yunxin_core::Reporter::silent(), name: name.into(), since, by: By::Ui });
}

#[test]
fn quick_holder_is_waited_for_long_one_is_named() {
    let t = tempfile::tempdir().unwrap();
    let a = app(t.path());
    let id = a.store.create(Some("排队"), crate::new_project).unwrap().id;
    let music = json!({ "what": "music" });

    a.running.lock().unwrap().insert(id.clone(), Job { stop: yunxin_core::Reporter::silent(), name: "yunxin.talk-read".into(), since: Instant::now() + Duration::from_secs(3600), by: By::Ui });
    let released = Arc::new(AtomicBool::new(false));
    let (a2, id2, r2) = (a.clone(), id.clone(), released.clone());
    let done = std::thread::spawn(move || {
        until("点的功能排上队", || a2.settle_waits.load(Ordering::SeqCst) > 0);
        r2.store(true, Ordering::SeqCst);
        a2.running.lock().unwrap().remove(&id2);
        a2.freed.notify_all();
    });
    a.run_feature(&id, "yunxin.auto-clean", &music).unwrap();
    assert!(released.load(Ordering::SeqCst), "没等短活做完就跑了");
    done.join().unwrap();
    assert!(a.running.lock().unwrap().is_empty());

    hold(&a, &id, "yunxin.talk-listen", QUICK + Duration::from_secs(1));
    let (a2, id2, m2) = (a.clone(), id.clone(), music.clone());
    let e = at_once(&a, "长活不用等", move || a2.run_feature(&id2, "yunxin.auto-clean", &m2)).unwrap_err();
    assert_eq!(e.code, "busy");
    assert!(e.message.contains("「听口播」"), "{}", e.message);

    hold(&a, &id, "yunxin.talk-listen", QUICK - Duration::from_millis(300));
    let since = a.running.lock().unwrap()[&id].since;
    let other = a.store.create(Some("另一个"), crate::new_project).unwrap().id;
    let (a2, o2, m2) = (a.clone(), other.clone(), music.clone());
    at_once(&a, "别的草稿不该等", move || a2.run_feature(&o2, "yunxin.auto-clean", &m2)).unwrap();
    let waits = a.settle_waits.load(Ordering::SeqCst);
    let (tx, rx) = mpsc::channel();
    let (a2, id2, m2) = (a.clone(), id.clone(), music.clone());
    std::thread::spawn(move || {
        let _ = tx.send(a2.run_feature(&id2, "yunxin.auto-clean", &m2).map(|_| ()));
    });
    let e = rx.recv_timeout(WATCHDOG).expect("一直等着那个长活做完（它不会完），没在满 2 秒时回 busy").unwrap_err();
    assert!(since.elapsed() >= QUICK, "不到 2 秒就说忙了");
    assert!(a.settle_waits.load(Ordering::SeqCst) > waits, "没等它满 2 秒就回了");
    assert_eq!(e.code, "busy");
    assert!(a.settled(None).contains_key(&id));
}

#[test]
fn housekeeping_never_makes_a_click_busy() {
    let t = tempfile::tempdir().unwrap();
    let a = app(t.path());
    let id = a.store.create(Some("后台"), crate::new_project).unwrap().id;
    let dir = a.store.dir(&id).unwrap();
    a.sessions.open(&id).unwrap();
    a.sessions.apply(&id, &ops(json!([clip("c0", 0)])), By::Ui).unwrap();

    let tools = yunxin_media::Tools::locate(None).ok();
    let big = dir.join("assets/big.mp4");
    if let Some(tools) = &tools {
        std::fs::create_dir_all(big.parent().unwrap()).unwrap();
        let ok = std::process::Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=1280x2272:rate=25:duration=3", "-pix_fmt", "yuv420p"])
            .arg(&big)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        a.proxies.want(tools, &dir, [(big.clone(), (1280, 2272))]);
    }

    let stop = Arc::new(AtomicBool::new(false));
    let bg = |f: Box<dyn Fn() + Send>| {
        let stop = stop.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                f();
                std::thread::sleep(Duration::from_millis(3));
            }
        })
    };
    let (a1, i1) = (a.clone(), id.clone());
    let (a2, a3, i3) = (a.clone(), a.clone(), id.clone());
    let refused = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let r3 = refused.clone();
    let workers = [
        bg(Box::new(move || history::keep(&a1, &i1, "后台存"))),
        bg(Box::new(move || {
            crate::cache::usage(&a2);
        })),
        bg(Box::new(move || {
            if let Err(e) = a3.run_feature(&i3, "yunxin.talk-read", &json!({})) {
                if e.code == "busy" {
                    r3.lock().unwrap().push(e.message);
                }
            }
        })),
    ];

    for i in 1..=15 {
        if let Err(e) = a.run_feature(&id, "yunxin.auto-clean", &json!({ "what": "music" })) {
            panic!("第 {i} 次点功能被挡：{e:?}");
        }
        a.sessions.apply(&id, &ops(json!([clip(&format!("c{i}"), i * 2_000_000)])), By::Ui).unwrap();
    }
    stop.store(true, Ordering::SeqCst);
    for w in workers {
        w.join().unwrap();
    }
    assert!(refused.lock().unwrap().is_empty(), "后台读逐字稿被挡：{:?}", refused.lock().unwrap());
    assert_eq!(clips(&a.sessions.project(&id).unwrap()), 16);

    if tools.is_some() {
        let file = dir.join(yunxin_engine::FILE);
        let before = std::fs::read(&file).unwrap();
        until("代理做出来", || crate::proxy::ready(&dir, &big).is_some());
        let made = crate::proxy::ready(&dir, &big).expect("代理没做出来");
        assert!(made.starts_with(dir.join(".yunxin/proxy")), "{}", made.display());
        assert_eq!(std::fs::read(&file).unwrap(), before, "做代理动了草稿文件");
    }
}

#[test]
fn snapshots_only_see_whole_steps() {
    let t = tempfile::tempdir().unwrap();
    let a = app(t.path());
    let id = a.store.create(Some("存版本"), crate::new_project).unwrap().id;
    let dir = a.store.dir(&id).unwrap();
    a.sessions.apply(&id, &ops(json!([clip("c0", 0)])), By::Ui).unwrap();

    let (a2, i2) = (a.clone(), id.clone());
    let user = std::thread::spawn(move || {
        a2.sessions
            .with(&i2, By::Ui, |s| {
                for i in 1..=10 {
                    s.apply(&ops(json!([clip(&format!("c{i}"), i * 2_000_000)])), "加一段")?;
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(())
            })
            .unwrap();
    });
    let (a3, i3) = (a.clone(), id.clone());
    let saver = std::thread::spawn(move || {
        for _ in 0..60 {
            history::keep(&a3, &i3, "后台存");
            std::thread::sleep(Duration::from_millis(3));
        }
    });
    user.join().unwrap();
    saver.join().unwrap();
    history::keep(&a, &id, "后台存");

    let mut seen = Vec::new();
    for e in std::fs::read_dir(history::dir_of(&dir)).unwrap().flatten() {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
        let p = yunxin_core::Project::from_json(&v["project"].to_string()).unwrap();
        if v["reason"] == "后台存" {
            seen.push(clips(&p));
        }
    }
    assert!(seen.contains(&11), "{seen:?}");
    assert!(seen.iter().all(|n| *n == 1 || *n == 11), "存到了半截：{seen:?}");
}

fn pdf(path: &Path, n: usize) {
    let mut objs: Vec<String> = vec!["<< /Type /Catalog /Pages 2 0 R >>".into(), String::new()];
    let mut kids = Vec::new();
    for i in 0..n {
        let c = format!("{} 0.4 0.2 rg 50 50 200 300 re f", (i % 10) as f32 / 10.0);
        let at = objs.len() + 1;
        kids.push(format!("{at} 0 R"));
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Contents {} 0 R >>", at + 1));
        objs.push(format!("<< /Length {} >>\nstream\n{c}\nendstream", c.len()));
    }
    objs[1] = format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" "));
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offs = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offs.push(out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offs {
        out.extend(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    std::fs::write(path, out).unwrap();
}

#[test]
fn mcp_jobs_follow_the_same_busy_rule() {
    use yunxin_mcp::Editor as _;
    let t = tempfile::Builder::new().prefix("yx").tempdir().unwrap();
    let gate = Arc::new(Gate::default());
    let g2 = gate.clone();
    let dirs = crate::dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
    let a = Arc::new(App::new(dirs, t.path().join("exe"), false, None, Arc::new(move |e: &str, _| if e == "feature:progress" { g2.pass(2) })).unwrap());
    crate::access::add_ai_folder(&a, t.path()).unwrap();
    let id = a.store.create(Some("外面的 AI"), crate::new_project).unwrap().id;
    let thick = t.path().join("厚.pdf");
    pdf(&thick, 20);
    let note = yunxin_mcp::Note::default();
    gate.close();
    let (a2, i2, n2, p2) = (a.clone(), id.clone(), note.clone(), thick.display().to_string());
    let ai = std::thread::spawn(move || {
        crate::bridge::Host(a2).run(&i2, "yunxin.docs-import", &json!({ "path": p2, "at": 0 }), true, &n2)
    });
    until("MCP 的活占上草稿、停在第 2 次进度", || gate.parked());
    let job = a.running_job(&id).expect("MCP 的活没占上草稿");
    assert_eq!((job["name"].as_str(), job["by"].as_str()), (Some("yunxin.docs-import"), Some("mcp")), "{job}");
    assert_eq!(job["title"], "导入 PDF / PPT");
    assert!(!ai.is_finished(), "活该停在闸上");
    a.running.lock().unwrap().get_mut(&id).unwrap().since = Instant::now() - QUICK - Duration::from_secs(1);
    assert!(a.running_job(&id).unwrap()["secs"].as_f64().unwrap() >= QUICK.as_secs_f64());

    let a2 = a.clone();
    let i2 = id.clone();
    let e = at_once(&a, "用户点功能", move || a2.run_feature(&i2, "yunxin.auto-clean", &json!({ "what": "music" }))).unwrap_err();
    assert_eq!(e.code, "busy");
    assert!(e.message.contains("「导入 PDF / PPT」") && e.message.contains("外面的 AI"), "{}", e.message);
    assert!(!note.get().is_empty(), "MCP 那头看不到进度");

    a.cancel_feature(&id);
    gate.open();
    let said = ai.join().unwrap().unwrap_err();
    assert!(said.0.contains("取消") || said.0.contains("停"), "{}", said.0);
    assert!(a.running_job(&id).is_none());
    a.run_feature(&id, "yunxin.auto-clean", &json!({ "what": "music" })).unwrap();

    hold(&a, &id, "yunxin.talk-listen", QUICK + Duration::from_secs(1));
    let (tx_locked, rx_locked) = std::sync::mpsc::channel();
    let (tx_release, rx_release) = std::sync::mpsc::channel();
    let (a_hold, id_hold) = (a.clone(), id.clone());
    let holder = std::thread::spawn(move || {
        a_hold
            .sessions
            .with(&id_hold, By::Ui, |_| {
                tx_locked.send(()).unwrap();
                rx_release.recv().unwrap();
                Ok(())
            })
            .unwrap();
    });
    rx_locked.recv().unwrap();
    let host = || crate::bridge::Host(a.clone());
    let (h, i2, n2) = (host(), id.clone(), note.clone());
    let e = at_once(&a, "MCP run", move || h.run(&i2, "yunxin.auto-clean", &json!({ "what": "music" }), true, &n2)).unwrap_err();
    assert!(e.0.contains("「听口播」"), "{}", e.0);

    let (h, i2) = (host(), id.clone());
    let e_apply = at_once(&a, "MCP apply", move || h.apply(&i2, &ops(json!([clip("m1", 0)])), &[])).unwrap_err();
    assert!(e_apply.0.contains("「听口播」"), "{}", e_apply.0);

    let (h, i2) = (host(), id.clone());
    let e_undo = at_once(&a, "MCP undo", move || h.undo(&i2, false)).unwrap_err();
    assert!(e_undo.0.contains("「听口播」"), "{}", e_undo.0);

    let (h, i2, f2) = (host(), id.clone(), thick.display().to_string());
    let e_imp = at_once(&a, "MCP import", move || h.import(&i2, &[f2])).unwrap_err();
    assert!(e_imp.0.contains("「听口播」"), "{}", e_imp.0);

    let (h, i2) = (host(), id.clone());
    let e_brief = at_once(&a, "MCP brief", move || h.brief(&i2)).unwrap_err();
    assert!(e_brief.0.contains("「听口播」"), "{}", e_brief.0);
    let (h, i2) = (host(), id.clone());
    let e_frames = at_once(&a, "MCP frames", move || h.frames(&i2, &[0.0])).unwrap_err();
    assert!(e_frames.0.contains("「听口播」"), "{}", e_frames.0);
    let (h, i2, n2) = (host(), id.clone(), note.clone());
    let e_export = at_once(&a, "MCP export", move || h.export(&i2, &yunxin_mcp::ExportSpec::default(), &n2)).unwrap_err();
    assert!(e_export.0.contains("「听口播」"), "{}", e_export.0);
    let (h, i2) = (host(), id.clone());
    at_once(&a, "MCP open", move || h.open(&i2)).unwrap();

    tx_release.send(()).unwrap();
    holder.join().unwrap();
}

#[test]
fn opening_a_busy_draft_does_not_wait() {
    let t = tempfile::tempdir().unwrap();
    let a = app(t.path());
    let id = a.store.create(Some("开着"), crate::new_project).unwrap().id;
    let (c, busy) = a.sessions.open_now(&id).unwrap();
    assert!(!busy && clips(&c.project) == 0);
    let (a2, i2) = (a.clone(), id.clone());
    let (tx, rx) = mpsc::channel();
    let (go, wait_go) = mpsc::channel::<()>();
    let long = std::thread::spawn(move || {
        a2.sessions
            .with(&i2, By::Ui, |s| {
                s.apply(&ops(json!([clip("c1", 0)])), "加一段")?;
                tx.send(()).unwrap();
                wait_go.recv().unwrap();
                s.apply(&ops(json!([clip("c2", 2_000_000)])), "再加一段")?;
                Ok(())
            })
            .unwrap();
    });
    rx.recv().unwrap();
    let (a2, i2) = (a.clone(), id.clone());
    let (c, busy) = at_once(&a, "打开等了锁", move || a2.sessions.open_now(&i2)).unwrap();
    go.send(()).unwrap();
    assert!(busy, "该说在忙");
    assert_eq!(clips(&c.project), 1, "给的该是活走到的那一步");
    assert_eq!(c.by, By::Open);
    long.join().unwrap();
    let (c, busy) = a.sessions.open_now(&id).unwrap();
    assert!(!busy && clips(&c.project) == 2);
}

#[test]
fn new_models_do_not_wait_for_a_long_job() {
    let t = tempfile::tempdir().unwrap();
    let a = app(t.path());
    let id = a.store.create(Some("装模型"), crate::new_project).unwrap().id;
    a.sessions.open_now(&id).unwrap();
    let (a2, i2) = (a.clone(), id.clone());
    let (tx, rx) = mpsc::channel();
    let (go, wait_go) = mpsc::channel::<()>();
    let long = std::thread::spawn(move || {
        a2.sessions
            .with(&i2, By::Ui, |_| {
                tx.send(()).unwrap();
                wait_go.recv().unwrap();
                Ok(())
            })
            .unwrap();
    });
    rx.recv().unwrap();
    let cfg = yunxin_engine::Config { face_mesh_model: Some("/新装的/face_mesh_478.onnx".into()), ..Default::default() };
    let a2 = a.clone();
    at_once(&a, "换配置等了那个活", move || a2.sessions.refresh_config(cfg));
    go.send(()).unwrap();
    long.join().unwrap();
    let new = || a.sessions.with(&id, By::Ui, |s| Ok(s.config.face_mesh_model.clone())).unwrap().0;
    until("活做完这个草稿用上新配置", || new().is_some());
    assert_eq!(new().as_deref(), Some(Path::new("/新装的/face_mesh_478.onnx")));
}

#[test]
fn mcp_reads_the_draft_without_waiting_for_its_lock() {
    let t = tempfile::tempdir().unwrap();
    let a = app(t.path());
    let id = a.store.create(Some("打码的"), crate::new_project).unwrap().id;
    let mut masked = clip("m1", 0);
    masked["clip"]["name"] = json!("街拍");
    masked["clip"]["face_mask"] = json!({ "from": 0, "fps": 30.0, "cell": 0.05, "frames": [], "ok": true, "faces": true });
    a.sessions.apply(&id, &ops(json!([masked])), By::Ui).unwrap();
    let (tx, rx) = mpsc::channel();
    let (go, wait_go) = mpsc::channel::<()>();
    let (a2, i2) = (a.clone(), id.clone());
    let holder = std::thread::spawn(move || {
        a2.sessions
            .with(&i2, By::Ui, |_| {
                tx.send(()).unwrap();
                wait_go.recv().unwrap();
                Ok(())
            })
            .unwrap();
    });
    rx.recv().unwrap();
    assert!(a.running_job(&id).is_none(), "拿着草稿的不是登记了的活");
    let (h, i2) = (crate::bridge::Host(a.clone()), id.clone());
    let e = at_once(&a, "MCP 读草稿等了锁", move || {
        yunxin_mcp::Editor::run(&h, &i2, "yunxin.export-premiere", &json!({}), false, &yunxin_mcp::Note::default())
    })
    .unwrap_err();
    go.send(()).unwrap();
    holder.join().unwrap();
    assert!(e.0.contains("街拍") && e.0.contains("_confirmed"), "{}", e.0);
}
