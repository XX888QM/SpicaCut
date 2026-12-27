use super::*;
use crate::{dirs::Dirs, editor::By};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::time::Instant;
use yunxin_core::{Clip, Color, FaceMask, Id, Op, Source};

fn setup(masked: bool) -> (tempfile::TempDir, Arc<App>, String) {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    let dirs = Dirs::new(dir.join("data"), dir.join("cache"), &dir.join("movies"));
    let app = Arc::new(App::new(dirs, dir.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap());
    let id = app.store.create(Some("测试"), crate::new_project).unwrap().id;
    let p = app.sessions.open(&id).unwrap().project;
    let mut clip = Clip::new(Id::from("private"), Source::Solid { color: Color::WHITE }, 0, 0, 3_000_000);
    clip.name = dir.to_string_lossy().into_owned();
    if masked {
        clip.face_mask = Some(FaceMask {
            from: 0,
            fps: 10.0,
            cell: 0.05,
            frames: vec![vec![]],
            ok: true,
            leaks: vec![],
            faces: true,
            picks: vec![],
        });
    }
    app.sessions
        .apply(
            &id,
            &[Op::AddClip {
                track: p.tracks[0].id.clone(),
                clip,
            }],
            By::Ui,
        )
        .unwrap();
    (t, app, id)
}

fn read(file: &Path) -> Value {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

fn open(app: &Arc<App>, id: &str) -> (PathBuf, Value) {
    let command = start(app, id).unwrap();
    let active = lock(app);
    let order = active.as_ref().unwrap();
    let root = order.root.clone();
    let key = order.key.as_deref().unwrap();
    assert!(command.contains(key) && command.contains(root.to_str().unwrap()));
    let mirror = read(&root.join("project.json"));
    for name in ["README.md", "mep.json", "docs/timeline.md", "project.json", "status.json"] {
        let text = fs::read_to_string(root.join(name)).unwrap();
        assert!(!text.contains(key) && !text.contains("private") && !text.contains("/var/") && !text.contains("/Users/"));
        assert_eq!(fs::metadata(root.join(name)).unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(fs::metadata(&root).unwrap().permissions().mode() & 0o777, 0o700);
    let request = json!({"mep":1,"who":"测试 1","key":key,"base":mirror["revision"],"ops":[{"op":"cut","clip":mirror["clips"][0]["id"],"at":1.0}]});
    (root, request)
}

fn wait(check: impl Fn() -> bool) {
    let start = Instant::now();
    while !check() {
        assert!(start.elapsed() < Duration::from_secs(40));
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn send(root: &Path, id: &str, request: &Value) -> Value {
    let input = root.join(format!("requests/{id}.json"));
    let output = root.join(format!("results/{id}.json"));
    files::write(&input, &serde_json::to_vec(request).unwrap(), true).unwrap();
    wait(|| !input.exists() && output.is_file());
    let receipt = read(&output);
    assert!(!receipt.to_string().contains(request["key"].as_str().unwrap()));
    receipt
}

#[test]
fn edit_once_conflict_duplicate_and_undo() {
    let (_tmp, app, id) = setup(false);
    assert_eq!(status(&app, &id)["state"], "stopped");
    assert!(!app.dirs.data.join("mep").exists());
    let (root, mut req) = open(&app, &id);
    assert!(start(&app, &id).unwrap().contains(req["key"].as_str().unwrap()));
    let before = app.sessions.snapshot(&id).unwrap();
    let cut = req["ops"][0].clone();
    req["ops"] = json!([cut, cut]);
    let error = send(&root, "invalid", &req);
    assert_eq!(error["error"]["code"], "bad_request");
    assert!(error["error"]["message"].as_str().unwrap().contains('2'));
    assert_eq!(before.revision, app.sessions.snapshot(&id).unwrap().revision);
    req["ops"][0]["at"] = json!(2);
    let first = send(&root, "first", &req);
    assert_eq!(first["ok"], true);
    assert_eq!(first["changes"]["created"].as_array().unwrap().len(), 2);
    let mirror = read(&root.join("project.json"));
    assert_eq!(mirror["revision"], first["revision"]);
    assert_eq!(mirror["clips"].as_array().unwrap().len(), 3);
    assert_eq!(send(&root, "stale", &req)["error"]["code"], "conflict");
    req["base"] = first["revision"].clone();
    assert_eq!(send(&root, "first", &req), first);
    wait(|| read(&root.join("status.json"))["refused"]["code"] == "id_used");
    let activity = app.mcp_activity.lock().unwrap().clone();
    let last = activity.last().unwrap();
    assert_eq!(last["source"], "mep");
    assert_eq!(last["state"], "done");
    assert_eq!(last["ops"], json!(["split", "split"]));
    assert_eq!(last["revision"], before.revision + 1);
    assert!(!last.to_string().contains(req["key"].as_str().unwrap()));
    let undone = app.sessions.undo_checked(&id, By::Undo, last["revision"].as_u64()).unwrap();
    assert_eq!(undone.project, before.project);
    assert_eq!(send(&root, "changed", &req)["error"]["code"], "conflict");
    shutdown(&app);
}

#[test]
fn move_keeps_other_tracks_and_undo_after_reopen() {
    let (_tmp, app, id) = setup(false);
    let track = Id::from("overlay");
    let before = app
        .sessions
        .apply(
            &id,
            &[
                Op::AddTrack {
                    kind: yunxin_core::TrackKind::Video,
                    at: None,
                    name: String::new(),
                    id: Some(track.clone()),
                },
                Op::AddClip {
                    track,
                    clip: Clip::new(Id::from("top"), Source::Solid { color: Color::BLACK }, 0, 0, 500_000),
                },
            ],
            By::Ui,
        )
        .unwrap();
    let (root, mut req) = open(&app, &id);
    let mirror = read(&root.join("project.json"));
    req["ops"] = json!([{"op":"move","clip":mirror["clips"][1]["id"],"at":1.25}]);
    let receipt = send(&root, "move", &req);
    assert_eq!(receipt["ok"], true);
    assert!(receipt.get("changes").is_none());
    let edited = app.sessions.snapshot(&id).unwrap().project;
    assert_eq!(edited.tracks[0], before.project.tracks[0]);
    assert_eq!(edited.tracks[1].clips[0].start, 1_250_000);
    transition(&app, || app.sessions.close_checked(&id)).unwrap();
    let reopened = app.sessions.open(&id).unwrap();
    let undone = app.sessions.undo_checked(&id, By::Undo, Some(reopened.revision)).unwrap();
    assert_eq!(undone.project, before.project);
}

#[test]
fn order_ends_on_stop_expiry_and_switch() {
    let (_tmp, app, id) = setup(false);
    let (root, req) = open(&app, &id);
    let mut wrong = req.clone();
    wrong["key"] = json!(random_token().unwrap());
    assert_eq!(send(&root, "wrong", &wrong)["error"]["code"], "unauthorized");
    stop(&app, &id);
    assert_eq!(status(&app, &id)["state"], "stopped");
    assert!(!root.join("project.json").exists());
    assert_eq!(send(&root, "closed", &req)["error"]["code"], "order_closed");
    let (next, _) = open(&app, &id);
    assert_ne!(root, next);
    assert_eq!(send(&next, "old", &req)["error"]["code"], "unauthorized");
    lock(&app).as_mut().unwrap().status["expiresAt"] = json!(0);
    assert_eq!(status(&app, &id)["state"], "expired");
    assert_eq!(send(&next, "late", &req)["error"]["code"], "order_closed");
    let (last, current) = open(&app, &id);
    let other = app.store.create(None, crate::new_project).unwrap().id;
    transition(&app, || {
        files::write(&last.join("requests/queued.json"), &serde_json::to_vec(&current)?, true)?;
        app.sessions.open_now(&other)
    })
    .unwrap();
    assert!(!last.join("requests/queued.json").exists());
    assert_eq!(read(&last.join("results/queued.json"))["error"]["code"], "order_closed");
    assert_eq!(read(&last.join("status.json"))["state"], "offline");
    assert!(!last.join("project.json").exists());
    assert!(start(&app, &id).is_err());
    assert_eq!(app.sessions.snapshot(&id).unwrap().revision, 1);
    assert_eq!(app.sessions.snapshot(&other).unwrap().revision, 0);
    transition(&app, || app.sessions.open_now(&id)).unwrap();
    assert_eq!(status(&app, &id)["state"], "stopped");
    let (reopened, mut fresh) = open(&app, &id);
    assert_ne!(reopened, last);
    fresh["base"] = current["base"].clone();
    assert_eq!(send(&reopened, "old_revision", &fresh)["error"]["code"], "conflict");
    yunxin_mcp::Editor::open(&Host(app.clone()), &other).unwrap();
    assert_eq!(read(&reopened.join("status.json"))["state"], "offline");
    assert!(lock(&app).is_none());
}

#[test]
fn only_current_draft_can_commit_and_manual_edit_wins() {
    let (_tmp, app, id) = setup(false);
    let (root, req) = open(&app, &id);
    let (snapshot, job) = prepare(
        &app,
        lock(&app).as_mut().unwrap(),
        "late",
        Ok(serde_json::to_vec(&req).unwrap()),
    )
    .unwrap();
    let changed = app
        .sessions
        .apply(
            &id,
            &[Op::SetTrack {
                track: snapshot.project.tracks[0].id.clone(),
                path: "/locked".into(),
                value: json!(true),
            }],
            By::Ui,
        )
        .unwrap();
    assert!(matches!(run(&app,&root,"late",snapshot,job), Err(e) if e["code"]=="conflict"));
    let mut locked = req.clone();
    locked["base"] = json!(lock(&app).as_ref().unwrap().wire_revision(changed.revision));
    assert_eq!(send(&root, "locked", &locked)["error"]["code"], "clip_unavailable");
    assert_eq!(app.sessions.snapshot(&id).unwrap().project, changed.project);
    transition(&app, || app.sessions.close_checked(&id)).unwrap();
    assert_eq!(read(&root.join("status.json"))["state"], "offline");
}

#[test]
fn request_allowlist() {
    let (_tmp, app, id) = setup(false);
    let p = app.sessions.snapshot(&id).unwrap().project;
    let base = "0000000000000001";
    let key = random_token().unwrap();
    for extra in [
        json!({"voice":{}}),
        json!({"look":{"src":"x","at":1}}),
        json!({"look":{"times":[3]}}),
        json!({"look":{"times":[1],"width":961}}),
        json!({"look":{"times":[1]},"ops":[]}),
        json!({"ops":[{"op":"file","path":"x","text":"y"}]}),
        json!({"ops":[]}),
        json!({"look":{"times":[1]},"who":"ai\nother"}),
        json!({"look":{"times":[1]},"id":"new"}),
    ] {
        let mut req = json!({"mep":1,"who":"test","key":key,"base":base});
        req.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        assert!(matches!(parse(&serde_json::to_vec(&req).unwrap(),"id",&key,base,&p),Err(e) if e["code"]=="bad_request"));
    }
}

#[test]
fn safe_files_and_restart_recovery() {
    let tmp = tempfile::tempdir().unwrap();
    let root = files::create(tmp.path(), "o-1111111111111111").unwrap();
    let outside = tmp.path().join("outside");
    fs::write(&outside, b"data").unwrap();
    symlink(&outside, root.join("requests/link.json")).unwrap();
    assert!(files::take(&root, "link").is_err());
    assert_eq!(fs::read(&outside).unwrap(), b"data");
    fs::write(root.join("requests/large.json"), vec![0; MAX_BYTES as usize + 1]).unwrap();
    assert!(files::take(&root, "large").is_err());
    let status = json!({"state":"open","mep":1,"revision":"0000000000000001","working":{"id":"in_progress"}});
    files::write(&root.join("status.json"), &serde_json::to_vec(&status).unwrap(), false).unwrap();
    fs::write(root.join("requests/waiting.json"), b"{}").unwrap();
    assert_eq!(files::retire(&root), Some(true));
    assert_eq!(read(&root.join("status.json"))["state"], "offline");
    assert_eq!(read(&root.join("results/in_progress.json"))["error"]["code"], "interrupted");
    assert_eq!(read(&root.join("results/waiting.json"))["error"]["code"], "order_closed");
    assert!(!root.join("requests/waiting.json").exists());
    for i in 0..KEPT {
        fs::write(root.join(format!("results/r{i}.json")), b"{}").unwrap();
    }
    files::receipt(&root, "latest", &json!({"ok":true})).unwrap();
    assert_eq!(fs::read_dir(root.join("results")).unwrap().count(), KEPT);
    assert_eq!(read(&root.join("results/latest.json"))["ok"], true);
    fs::rename(root.join("results"), root.join("old")).unwrap();
    symlink(tmp.path(), root.join("results")).unwrap();
    assert!(files::receipt(&root, "other", &json!({})).is_err());
    assert!(!tmp.path().join("other.json").exists());
}

#[test]
fn startup_removes_only_our_offline_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap().join("mep");
    let [offline, open_one, broken] = ["o-1111111111111111", "o-2222222222222222", "o-3333333333333333"].map(|n| files::create(tmp.path(), n).unwrap());
    let status = |state: &str| json!({"mep":1,"state":state,"revision":"0000000000000001"}).to_string();
    fs::write(offline.join("status.json"), status("offline")).unwrap();
    fs::write(open_one.join("status.json"), status("open")).unwrap();
    fs::write(broken.join("status.json"), b"{").unwrap();
    let odd = base.join("notes");
    fs::create_dir(&odd).unwrap();
    fs::write(odd.join("status.json"), status("offline")).unwrap();
    let outside = tmp.path().canonicalize().unwrap().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("status.json"), status("offline")).unwrap();
    fs::write(outside.join("keep"), b"data").unwrap();
    let link = base.join("o-4444444444444444");
    symlink(&outside, &link).unwrap();
    symlink(&outside, offline.join("inner")).unwrap();
    for kept in [true, false] {
        recover(tmp.path());
        assert!(!offline.exists());
        assert_eq!(open_one.exists(), kept);
        assert!(broken.join("status.json").is_file());
        assert!(odd.join("status.json").is_file());
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(fs::read(outside.join("keep")).unwrap(), b"data");
        assert_eq!(fs::read(outside.join("status.json")).unwrap(), status("offline").as_bytes());
    }
}

#[test]
fn crash_receipts_stay_readable_until_the_next_startup() {
    let tmp = tempfile::tempdir().unwrap();
    let root = files::create(tmp.path(), "o-1111111111111111").unwrap();
    let status = json!({"state":"open","mep":1,"revision":"0000000000000001","working":{"id":"in_progress"}});
    files::write(&root.join("status.json"), &serde_json::to_vec(&status).unwrap(), false).unwrap();
    fs::write(root.join("requests/waiting.json"), b"{}").unwrap();
    recover(tmp.path());
    assert_eq!(read(&root.join("results/in_progress.json"))["error"]["code"], "interrupted");
    assert_eq!(read(&root.join("results/waiting.json"))["error"]["code"], "order_closed");
    assert_eq!(read(&root.join("status.json"))["state"], "offline");
    recover(tmp.path());
    assert!(!root.exists());
}

#[test]
fn look_renders_export_frames_and_refuses_incomplete_masks() {
    for masked in [false, true] {
        let (_tmp, app, id) = setup(masked);
        let (root, mut req) = open(&app, &id);
        req.as_object_mut().unwrap().remove("ops");
        req["look"] = json!({"times":[1.0],"width":180});
        let v = send(&root, "preview", &req);
        if masked {
            assert_eq!(v["error"]["code"], "not_ready");
        } else {
            assert_eq!(v["ok"], true);
            let file = root.join(v["result"]["files"][0].as_str().unwrap());
            let (w, h, pixels) = yunxin_render::harness::read_png(&file).unwrap();
            assert_eq!((w, h), (180, 320));
            assert!(pixels[0] > 245);
        }
        stop(&app, &id);
        assert_eq!(fs::read_dir(root.join("looks")).unwrap().count(), 0);
    }
}
