
use serde_json::json;
use std::path::PathBuf;
use yunxin_core::{Clip, Id, Op, Reporter, Source, TrackKind};
use yunxin_engine::{Config, Session};

fn fresh(name: &str) -> (Session, PathBuf) {
    let d = std::env::temp_dir().join(format!("yx-feat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let s = Session::create(&d, name, Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap();
    (s, d)
}

fn put(s: &mut Session, name: &str, x: &[f32]) -> Id {
    let rel = format!("assets/{name}.wav");
    std::fs::write(s.abs(&rel), yunxin_ai::tts::wav::encode(x)).unwrap();
    let source = s.source_of(&rel).unwrap();
    let len = source.duration().unwrap();
    let tid = Id::from(format!("a-{name}").as_str());
    let ops = [Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(tid.clone()) }, Op::AddClip { track: tid, clip: Clip::new(Id::default(), source, 0, 0, len) }];
    s.apply(&ops, "放声音").unwrap()[1].clone()
}

const RATE: f64 = 24_000.0;

fn drums(bpm: f64, seconds: usize) -> Vec<f32> {
    let (p, off) = (60.0 / bpm, 0.25);
    let mut seed: u32 = 7;
    (0..seconds * RATE as usize)
        .map(|i| {
            let t = i as f64 / RATE;
            let (k, h) = (((t - off) % p + p) % p, ((t - off - p / 2.0) % p + p) % p);
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let mut v = 0.0;
            if t >= off {
                v += 0.9 * (2.0 * std::f64::consts::PI * (55.0 * k + 120.0 * (1.0 - (-k * 40.0).exp()))).sin() * (-k * 9.0).exp();
            }
            if t >= off + p / 2.0 {
                v += 0.25 * (seed as f64 / 2f64.powi(32) * 2.0 - 1.0) * (-h * 70.0).exp();
            }
            v as f32
        })
        .collect()
}

fn sine(amp: f32, seconds: f64) -> Vec<f32> {
    (0..(seconds * RATE) as usize).map(|i| amp * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / RATE as f32).sin()).collect()
}

#[test]
fn 踩点_每几拍按数字读_老的真假也认() {
    let (mut s, dir) = fresh("beats");
    let clip = put(&mut s, "drums", &drums(120.0, 20));
    let r = Reporter::silent();
    let mut count = |every: serde_json::Value| {
        let mut input = json!({ "clip": clip.as_str() });
        if !every.is_null() {
            input["every"] = every;
        }
        s.run("yunxin.beats", &input, &r).unwrap();
        let n = s.project().markers.len();
        s.undo().unwrap();
        n
    };
    let (n1, n2, n4) = (count(json!(1)), count(json!(2)), count(json!(4)));
    assert!(n1 >= 30, "20 秒 120 拍每分钟，每一拍约 40 个：{n1}");
    assert!(n2.abs_diff(n1 / 2) <= 1 && n4.abs_diff(n1 / 4) <= 1, "每两拍、每四拍：{n1} {n2} {n4}");
    assert_eq!(count(json!(true)), n1, "老写法 true = 每一拍");
    assert_eq!(count(json!(false)), n4, "老写法 false = 只踩重拍");
    assert_eq!(count(serde_json::Value::Null), n4, "不填 = 只踩重拍");
    for bad in [json!(0), json!("两拍"), json!(-1)] {
        assert!(s.run("yunxin.beats", &json!({ "clip": clip.as_str(), "every": bad }), &r).unwrap_err().message.contains("每几拍"));
    }
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 踩点_音乐切开以后再踩_两半各换各的() {
    let (mut s, dir) = fresh("beats-split");
    let r = Reporter::silent();
    let left = put(&mut s, "drums", &drums(120.0, 20));
    s.apply(&[Op::AddMarker { at: 3_100_000, label: "我的".into(), id: None }], "加标记").unwrap();
    let beats = |s: &Session| -> Vec<i64> {
        let mut v: Vec<i64> = s.project().markers.iter().filter(|m| m.label == "节拍").map(|m| m.at).collect();
        v.sort_unstable();
        v
    };
    let mine = |s: &Session| s.project().markers.iter().filter(|m| m.label == "我的").map(|m| m.at).collect::<Vec<_>>();
    let ids = |s: &Session| s.project().markers.iter().map(|m| m.id.clone()).collect::<std::collections::HashSet<_>>().len() == s.project().markers.len();
    s.run("yunxin.beats", &json!({ "clip": left.as_str(), "every": 1 }), &r).unwrap();
    let once = beats(&s);
    assert!(once.len() >= 30, "{once:?}");
    let right = s.apply(&[Op::Split { clip: left.clone(), at: 10_000_000 }], "切开").unwrap()[0].clone();
    assert_ne!(right, left);
    s.run("yunxin.beats", &json!({ "clip": right.as_str(), "every": 1 }), &r).unwrap();
    assert_eq!(beats(&s), once, "对后半段再踩");
    s.run("yunxin.beats", &json!({ "clip": left.as_str(), "every": 1 }), &r).unwrap();
    assert_eq!(beats(&s), once, "对前半段再踩");
    s.run("yunxin.beats", &json!({ "clip": right.as_str(), "every": 4 }), &r).unwrap();
    let now = beats(&s);
    let (a, b): (Vec<i64>, Vec<i64>) = now.iter().partition(|&&t| t < 10_000_000);
    let (a0, b0): (Vec<i64>, Vec<i64>) = once.iter().partition(|&&t| t < 10_000_000);
    assert_eq!(a, a0, "前半段没动");
    assert!(b.len().abs_diff(b0.len() / 4) <= 1 && b.iter().all(|t| b0.contains(t)), "后半段每四拍：{b:?} / {b0:?}");
    assert_eq!(mine(&s), vec![3_100_000], "用户自己的标记不动");
    assert!(ids(&s), "标记 id 不重");
    s.undo().unwrap();
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(beats(&s), once);
    let src = yunxin_core::query::find_clip(s.project(), &left).unwrap().1.source.clone();
    let copy = s.apply(&[Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some("a-copy".into()) }, Op::AddClip { track: "a-copy".into(), clip: Clip::new(Id::default(), src, 30_000_000, 0, 20_000_000) }], "复制").unwrap()[1].clone();
    s.run("yunxin.beats", &json!({ "clip": copy.as_str(), "every": 1 }), &r).unwrap();
    let both = beats(&s);
    assert_eq!(both.iter().filter(|&&t| t < 30_000_000).copied().collect::<Vec<_>>(), once, "原来那份没动");
    assert_eq!(both.len(), once.len() * 2, "复制的那份也打了");
    s.run("yunxin.beats", &json!({ "clip": left.as_str(), "every": 1 }), &r).unwrap();
    assert_eq!(beats(&s), both, "再踩原来那份，复制的不动");
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 踩点_老草稿的节拍标记再踩时换掉() {
    let (mut s, dir) = fresh("beats-old");
    let r = Reporter::silent();
    let clip = put(&mut s, "drums", &drums(120.0, 8));
    let old = |k: usize, label: &str| Op::AddMarker { at: 250_000 + k as i64 * 500_000, label: label.into(), id: Some(Id::from(format!("beat-{clip}-{k}").as_str())) };
    s.apply(&[old(0, "节拍"), old(1, "节拍"), Op::AddMarker { at: 3_100_000, label: "我的".into(), id: None }], "老草稿").unwrap();
    s.run("yunxin.beats", &json!({ "clip": clip.as_str(), "every": 1 }), &r).unwrap();
    let ms = &s.project().markers;
    assert!(!ms.iter().any(|m| m.id.as_str() == format!("beat-{clip}-0") || m.id.as_str() == format!("beat-{clip}-1")), "老的换掉了");
    assert!(ms.iter().any(|m| m.label == "我的") && ms.iter().filter(|m| m.label == "节拍").count() >= 14);
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 配乐自动变小_不选就找片子里的配乐() {
    let (mut s, dir) = fresh("duck");
    let r = Reporter::silent();
    assert!(s.run("yunxin.duck", &json!({}), &r).unwrap_err().message.contains("没找到配乐"));
    let bgm = put(&mut s, "bgm", &sine(0.3, 6.0));
    let got = s.run("yunxin.duck", &json!({}), &r).unwrap();
    assert_eq!(got.data["clips"], json!([bgm.as_str()]));
    let c = yunxin_core::query::find_clip(s.project(), &bgm).unwrap().1;
    assert!(c.keyframes.contains_key(&yunxin_core::Prop::Volume), "写成了音量关键帧：{}", got.text());
    assert_eq!(s.undo().unwrap().as_deref(), Some("配乐自动变小"));
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 响度统一_选中的调成一样响() {
    let (mut s, dir) = fresh("even");
    let r = Reporter::silent();
    let loud = put(&mut s, "loud", &sine(0.5, 4.0));
    let soft = put(&mut s, "soft", &sine(0.05, 4.0));
    let quiet = put(&mut s, "quiet", &vec![0.0; RATE as usize * 2]);
    let got = s.run("yunxin.even", &json!({ "clips": [loud.as_str(), soft.as_str(), quiet.as_str()] }), &r).unwrap();
    let vol = |id: &Id| yunxin_core::query::find_clip(s.project(), id).unwrap().1.audio.volume;
    let (a, b) = (vol(&loud) * 0.5, vol(&soft) * 0.05);
    assert!((a / b - 1.0).abs() < 0.02, "调完一样响：{a} {b}（{}）", got.text());
    assert!(vol(&soft) > 1.0 && vol(&loud) < vol(&soft));
    assert_eq!(vol(&quiet), 1.0, "没声音的不动");
    assert!(got.text().contains("听不到声音"), "{}", got.text());
    assert!(s.run("yunxin.even", &json!({ "clips": ["nope"] }), &r).is_err());
    assert!(s.run("yunxin.even", &json!({ "clips": [loud.as_str()], "target": 3 }), &r).is_err());
    assert!(matches!(&yunxin_core::query::find_clip(s.project(), &loud).unwrap().1.source, Source::Audio { path, .. } if path == "assets/loud.wav"));
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 导出剪映草稿_放进剪映_没装放导出文件夹_不覆盖_打码明说() {
    let (mut s, dir) = fresh("jianying");
    let home = dir.join("home");
    s.config.home = Some(home.clone());
    let r = Reporter::silent();
    let mut v = Clip::new(Id::default(), Source::Video { path: "a.mp4".into(), duration: Some(3_000_000) }, 0, 0, 2_000_000);
    v.name = "镜头".into();
    let id = s.apply(&[Op::AddClip { track: "t1".into(), clip: v }], "放").unwrap()[0].clone();
    let got = s.run("yunxin.export-jianying", &json!({}), &r).unwrap();
    let folder = PathBuf::from(got.data["folder"].as_str().unwrap());
    assert!(folder.starts_with(dir.join("导出/剪映草稿")) && folder.join("draft_info.json").exists(), "{}", got.text());
    assert!(got.text().contains("没找到剪映"), "{}", got.text());
    assert_eq!(got.data["in_jianying"], false);
    let again = s.run("yunxin.export-jianying", &json!({}), &r).unwrap();
    assert!(again.data["folder"].as_str().unwrap().ends_with(" 2"), "{}", again.data);
    assert!(s.run("yunxin.export-jianying", &json!({ "path": folder }), &r).unwrap_err().message.contains("已经有东西"));
    if cfg!(target_os = "macos") {
        let root = home.join("Movies/JianyingPro/User Data/Projects/com.lveditor.draft");
        std::fs::create_dir_all(&root).unwrap();
        s.apply(&[Op::Set { clip: id.clone(), path: "/face_mask".into(), value: json!({ "from": 0, "fps": 30.0, "cell": 0.05, "frames": [], "ok": true }) }], "打码").unwrap();
        let e = s.run("yunxin.export-jianying", &json!({}), &r).unwrap_err();
        assert!(e.message.contains("镜头") && e.message.contains("露脸"), "{}", e.message);
        assert!(std::fs::read_dir(&root).unwrap().next().is_none(), "没点头不能写出草稿");
        let inside = s.run("yunxin.export-jianying", &json!({ "masks_ok": true }), &r).unwrap();
        assert!(PathBuf::from(inside.data["folder"].as_str().unwrap()).starts_with(&root), "{}", inside.data);
        assert!(inside.text().contains("打开剪映首页"), "{}", inside.text());
        assert!(inside.lines[0].starts_with("✗ 打码带不过去"), "{}", inside.text());
        assert!(inside.data["left_out"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains("打码")));
        let mut perm = std::fs::metadata(&root).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perm, 0o555);
        std::fs::set_permissions(&root, perm.clone()).unwrap();
        let locked = s.run("yunxin.export-jianying", &json!({ "masks_ok": true }), &r);
        std::os::unix::fs::PermissionsExt::set_mode(&mut perm, 0o755);
        std::fs::set_permissions(&root, perm).unwrap();
        let locked = locked.unwrap();
        assert!(locked.text().contains("写不进去") && locked.data["folder"].as_str().unwrap().contains("导出/剪映草稿"), "{}", locked.text());
    }
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 变声名单跟_audio_认得的一样() {
    for v in yunxin_core::fields::VOICES {
        assert!(yunxin_audio::voice::Voice::from_id(v).is_some(), "audio 不认得 {v}");
    }
}

#[test]
fn 画面效果的默认值跟_render_画的一样() {
    let find = |name: &str, key: &str| yunxin_core::fields::EFFECTS.iter().find(|e| e.0 == name).and_then(|e| e.2.iter().find(|p| p.0 == key)).map(|p| p.4 as f32).unwrap();
    let (c, b) = (yunxin_render::ChromaKey::default(), yunxin_render::Beauty::default());
    assert_eq!([find("chroma_key", "tolerance"), find("chroma_key", "softness"), find("chroma_key", "spill")], [c.tolerance, c.softness, c.spill]);
    assert_eq!([find("beauty", "smooth"), find("beauty", "whiten"), find("beauty", "sharpen")], [b.smooth, b.whiten, b.sharpen]);
    assert_eq!(find("chroma_key", "color_rgb") as u32, 0x00ff00);
    assert_eq!(find("cutout", "softness"), yunxin_render::CUTOUT_SOFTNESS);
    assert_eq!(yunxin_render::core_adapter::MIN_FILL_BLUR, 0.8);
    assert!(yunxin_core::fields::manifest()["project"].as_array().unwrap().iter().any(|e| e["path"] == "/stage/background" && e["shape"].as_str().unwrap().contains("不到 0.8 按 0.8")));
}

#[test]
fn 降噪变声进预览的混音_还原原声() {
    let (mut s, dir) = fresh("voicemix");
    let r = Reporter::silent();
    let mut seed: u32 = 1;
    let x: Vec<f32> = (0..RATE as usize * 2)
        .map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            0.3 * (2.0 * std::f32::consts::PI * 220.0 * i as f32 / RATE as f32).sin() + 0.05 * (seed as f32 / u32::MAX as f32 - 0.5)
        })
        .collect();
    let id = put(&mut s, "talk", &x);
    let tools = s.tools().unwrap();
    let mix = |s: &Session| {
        let mut m = yunxin_export::build_mixer(&tools, s.project(), &s.dir).unwrap();
        let mut out = vec![0f32; 48_000 * 2];
        m.render(24_000, &mut out);
        out
    };
    let plain = mix(&s);
    assert!(plain.iter().any(|v| v.abs() > 0.1));
    for mode in ["robot", "denoise"] {
        let got = s.run("yunxin.voice", &json!({ "clips": [id.as_str()], "mode": mode }), &r).unwrap();
        assert!(got.text().contains("预览"), "{}", got.text());
        let done = mix(&s);
        let diff: f32 = done.iter().zip(&plain).map(|(a, b)| (a - b).abs()).sum::<f32>() / plain.len() as f32;
        assert!(diff > 0.005, "{mode} 混出来跟原声一样（差 {diff}）");
        s.run("yunxin.voice", &json!({ "clips": [id.as_str()], "mode": "off" }), &r).unwrap();
        assert_eq!(mix(&s), plain, "还原原声");
    }
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 低清代理_大视频导入时后台做_小的不做() {
    let (mut s, dir) = fresh("proxy");
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let make = |name: &str, size: &str| {
        let f = src.join(name);
        let ok = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=size={size}:rate=30:duration=1"), "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast"])
            .arg(&f)
            .status()
            .unwrap()
            .success();
        assert!(ok, "造素材失败");
        f
    };
    let (big, small) = (make("大.mp4", "1440x2560"), make("小.mp4", "720x1280"));
    s.config.proxies = true;
    let rels = s.import(&[big, small], true).unwrap();
    let t = std::time::Instant::now();
    while s.proxy_of(&rels[0]).is_none() && t.elapsed().as_secs() < 120 {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let proxy = s.proxy_of(&rels[0]).expect("大视频的代理做好了");
    let v = s.probe(proxy.to_str().unwrap()).unwrap().video.unwrap();
    assert_eq!(v.display_size(), (540, 960), "短边 540");
    assert!(s.proxy_of(&rels[1]).is_none(), "1080p 以下不做");
    assert!(s.make_proxies(&rels, &Reporter::silent()).unwrap().is_empty(), "做过的不再做");
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 抠像数据删了_照样导出_回话里说了() {
    let (mut s, dir) = fresh("mattegone");
    let src = dir.join("src.mp4");
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=360x640:rate=30:duration=1", "-f", "lavfi", "-i", "sine=frequency=330:duration=1", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-shortest"])
        .arg(&src)
        .status()
        .unwrap()
        .success();
    assert!(ok, "造素材失败");
    let rels = s.import(&[src], true).unwrap();
    s.place_videos(&rels).unwrap();
    let id = s.project().tracks[0].clips[0].id.clone();
    let matte = dir.join(".yunxin/matte/gone.mkv");
    std::fs::create_dir_all(matte.parent().unwrap()).unwrap();
    std::fs::write(&matte, b"x").unwrap();
    s.apply(&[
        Op::Set { clip: id.clone(), path: "/matte".into(), value: json!([{ "from": 0, "to": 1_000_000, "file": ".yunxin/matte/gone.mkv" }]) },
        Op::Set { clip: id, path: "/visual/effects".into(), value: json!([{ "name": "cutout", "params": { "softness": 0.3 } }]) },
    ], "抠像").unwrap();
    std::fs::remove_file(&matte).unwrap();
    let got = s.export(&yunxin_engine::ExportSpec::default(), &Reporter::silent()).unwrap();
    assert!(std::path::Path::new(got.data["file"].as_str().unwrap()).is_file(), "{}", got.text());
    let warnings = got.data["warnings"].as_array().unwrap();
    assert!(!warnings.is_empty(), "{}", got.text());
    assert!(got.text().contains(warnings[0].as_str().unwrap()), "提醒写进回话：{}", got.text());
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}
