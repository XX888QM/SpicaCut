
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_vision::ffmpeg::{facts, hard_cuts};
use yunxin_vision::{ErrorCode, Reporter, interp, steady};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-a05-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn make(out: &Path, vf: &str, secs: u32) {
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=size=480x320:rate=30:duration={secs}"), "-vf", vf, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "20"])
        .args(["-frames:v", &(secs * 30).to_string()])
        .arg(out)
        .status()
        .unwrap()
        .success();
    assert!(ok, "造测试视频失败");
}

#[test]
fn steady_flattens_synthetic_shake() {
    let d = dir("steady");
    let f = d.join("shaky.mp4");
    make(&f, "loop=loop=-1:size=1,setpts=N/30/TB,crop=400:260:x='40+7*sin(n*1.9)+4*sin(n*3.7)':y='30+5*cos(n*2.3)'", 3);
    let r = Reporter::silent();
    let ff = facts(&f).unwrap();
    let (moves, w, h) = steady::measure(&f, 0, None, &ff, &r).unwrap();
    let path = steady::steady_path(&moves, w, h, ff.fps, steady::Level::Normal);
    let mut x = 0.0;
    let seen: Vec<f64> = moves.iter().zip(&path.fix).map(|(m, f)| { x += m.dx; x - f.x * w as f64 }).collect();
    let before: f64 = moves.iter().skip(1).map(|m| m.dx.abs()).sum::<f64>() / (moves.len() - 1) as f64;
    let after: f64 = seen.windows(2).map(|p| (p[1] - p[0]).abs()).sum::<f64>() / (seen.len() - 1) as f64;
    assert!(after < before * 0.25, "抖动 {before:.2} → {after:.2}");
    assert!(path.zoom <= 1.12 + 1e-9);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn interpolate_progress_count_and_cancel() {
    let d = dir("interp");
    let f = d.join("src.mp4");
    make(&f, "null", 2);
    let out = d.join("slow.mp4");
    let (r, rx) = Reporter::channel();
    interp::interpolate(&f, 0, 1_000_000, 0.5, interp::Smooth::Blend, &out, &interp::default_codec(), &r).unwrap();
    drop(r);
    let last = rx.iter().last().expect("没报进度");
    assert_eq!((last.done, last.total), (60, 60));
    let n = Command::new("ffprobe").args(["-v", "error", "-count_frames", "-select_streams", "v:0", "-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"]).arg(&out).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&n.stdout).trim(), "60", "0.5 倍速补到 60 张/秒，1 秒 60 张");
    let r = Reporter::silent();
    r.cancel();
    let e = interp::interpolate(&f, 0, 1_000_000, 0.5, interp::Smooth::Flow, &d.join("stop.mp4"), &interp::default_codec(), &r).unwrap_err();
    assert_eq!(e.code, ErrorCode::Cancelled);
    assert!(!d.join("stop.mp4").exists());
    assert_eq!(interp::interpolate(&f, 0, 1_000_000, 1.0, interp::Smooth::Blend, &out, &[], &Reporter::silent()).unwrap_err().code, ErrorCode::Invalid);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn hard_cut_found_in_real_video() {
    let d = dir("cuts");
    let a = d.join("a.mp4");
    let b = d.join("b.mp4");
    make(&a, "null", 1);
    make(&b, "drawbox=c=red:t=fill", 1);
    let cat = d.join("cat.mp4");
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(&a).arg("-i").arg(&b).args(["-filter_complex", "[0:v][1:v]concat=n=2:v=1[v]", "-map", "[v]", "-c:v", "libx264"]).arg(&cat).status().unwrap().success();
    assert!(ok);
    let (count, cuts) = hard_cuts(&cat, 0, None, &facts(&cat).unwrap(), &Reporter::silent()).unwrap();
    assert_eq!(count, 60);
    assert_eq!(cuts, vec![30]);
    std::fs::remove_dir_all(&d).ok();
}

use yunxin_vision::face::{FaceBox, FaceDetector, MaskSpec, Pick, mask};
use yunxin_vision::ffmpeg::Frames;

fn plate_clip(d: &Path) -> PathBuf {
    let a = d.join("plate.mp4");
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:size=480x320:rate=30:duration=3", "-f", "lavfi", "-i", "testsrc=size=60x30:rate=30:duration=3"])
        .args(["-filter_complex", "[1:v]loop=loop=-1:size=1[p];[0:v][p]overlay=x='40+n*3':y=150:shortest=1,drawbox=c=red:t=fill:enable='gte(n,60)'", "-frames:v", "90", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "18"])
        .arg(&a)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    a
}
fn plate_at(k: usize) -> (f64, f64) {
    ((40.0 + 3.0 * k as f64 + 30.0) / 480.0, (150.0 + 15.0) / 320.0)
}
fn inside(r: &yunxin_vision::face::Region, p: (f64, f64)) -> bool {
    p.0 > r.x && p.0 < r.x + r.w && p.1 > r.y && p.1 < r.y + r.h
}

#[test]
fn box_follows_plate_until_cut() {
    let d = dir("box");
    let f = plate_clip(&d);
    let r = Reporter::silent();
    let p = |at: f64| Pick { at: (at * 1e6) as i64, x: (40.0 + 3.0 * at * 30.0) / 480.0, y: 150.0 / 320.0, w: 60.0 / 480.0, h: 30.0 / 320.0 };
    let (plan, rep) = mask(&f, 0, None, &MaskSpec { faces: false, picks: vec![p(0.5)] }, None, &mut |_, _| panic!("只有手动框不用画来查"), &r).unwrap().unwrap();
    assert!(!rep.checked && rep.ok && rep.rounds == 0);
    let pr = &rep.picks[0];
    assert_eq!((pr.from, pr.to, pr.lost), (Some(0), Some(59), None), "{pr:?}");
    for k in [0usize, 15, 40, 59] {
        assert!(plan.regions[k].iter().any(|g| !g.oval && inside(g, plate_at(k))), "第 {k} 帧车牌没挡住：{:?}", plan.regions[k]);
    }
    assert!(plan.regions[62..].iter().all(|g| g.is_empty()), "换镜头以后不该挡");
    assert!(plan.cell >= 10);
    let (plan, rep) = mask(&f, 1_000_000, Some(800_000), &MaskSpec { faces: false, picks: vec![p(0.3)] }, None, &mut |_, _| Ok(()), &r).unwrap().unwrap();
    assert_eq!(rep.picks[0].from, Some(0));
    assert!(plan.regions[10].iter().any(|g| inside(g, plate_at(40))), "{:?}", plan.regions[10]);
    let got = mask(&f, 0, Some(1_500_000), &MaskSpec { faces: false, picks: vec![Pick { at: 2_500_000, x: 0.4, y: 0.4, w: 0.1, h: 0.1 }] }, None, &mut |_, _| Ok(()), &r).unwrap();
    assert!(got.is_none_or(|(_, rep)| rep.picks[0].from.is_none()));
    std::fs::remove_dir_all(&d).ok();
}

struct WhiteSquare;
impl FaceDetector for WhiteSquare {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, _: bool) -> yunxin_vision::Result<Vec<FaceBox>> {
        let (x, y) = (230 * w / 480, 160 * h / 320);
        Ok(if bgr[(y * w + x) * 3] > 200 { vec![FaceBox { x: 200.0 / 480.0, y: 130.0 / 320.0, w: 60.0 / 480.0, h: 60.0 / 320.0, conf: 0.9 }] } else { vec![] })
    }
}

#[test]
fn streamed_recheck_names_exposed_frames() {
    let d = dir("live");
    let f = d.join("face.mp4");
    make(&f, "drawbox=c=black:t=fill,drawbox=x=200:y=130:w=60:h=60:c=white:t=fill", 1);
    let r = Reporter::silent();
    let ff = facts(&f).unwrap();
    let run = |skip: std::ops::Range<usize>| {
        mask(&f, 0, None, &MaskSpec { faces: true, picks: vec![] }, Some(&mut WhiteSquare), &mut |plan, sink| {
            for (k, fr) in Frames::video(&f, 0, None, &ff, plan.w, plan.h, "rgba")?.enumerate() {
                let mut px = fr?;
                if !skip.contains(&k) {
                    for g in &plan.regions[k] {
                        let (x0, y0) = ((g.x.max(0.0) * 480.0) as usize, (g.y.max(0.0) * 320.0) as usize);
                        let (x1, y1) = ((((g.x + g.w) * 480.0) as usize).min(480), (((g.y + g.h) * 320.0) as usize).min(320));
                        for y in y0..y1 {
                            for x in x0..x1 {
                                px[(y * 480 + x) * 4..(y * 480 + x) * 4 + 3].fill(128);
                            }
                        }
                    }
                }
                sink(&px, plan.w, plan.h)?;
            }
            Ok(())
        }, &r)
        .unwrap()
        .unwrap()
        .1
    };
    let good = run(0..0);
    assert!(good.ok && good.checked && good.bad.is_empty() && good.rounds == 1, "{good:?}");
    let bad = run(10..15);
    assert!(!bad.ok, "露着脸不能说打好了");
    assert_eq!(bad.bad, (10..15).collect::<Vec<_>>());
    assert_eq!(bad.rounds, 4);
    std::fs::remove_dir_all(&d).ok();
}

fn separator() -> Option<yunxin_vision::separate::Separator> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let bin = std::env::var_os("YUNXIN_SEP_BIN").map(PathBuf::from).or_else(|| {
        let progs = std::fs::read_dir(root.join("语音识别/程序")).ok()?;
        progs.flatten().map(|e| e.path().join("bin/sherpa-onnx-offline-source-separation")).find(|p| p.is_file())
    })?;
    let model = std::env::var_os("YUNXIN_SPLEETER").map(PathBuf::from).unwrap_or_else(|| root.join("人声分离/sherpa-onnx-spleeter-2stems-fp16"));
    yunxin_vision::separate::Separator::new(&bin, &model).ok()
}

fn mono(p: &Path) -> Vec<f64> {
    let b = std::fs::read(p).unwrap();
    let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
    b[at..].chunks_exact(4).map(|c| (i16::from_le_bytes([c[0], c[1]]) as f64 + i16::from_le_bytes([c[2], c[3]]) as f64) / 2.0).collect()
}

#[test]
fn separated_stems_keep_source_length_and_alignment() {
    let Some(sep) = separator() else {
        eprintln!("这台电脑没装人声分离程序或模型，跳过");
        return;
    };
    let d = dir("sep");
    let tone = "aevalsrc='0.3*sin(2*PI*(220+20*sin(2*PI*5*t))*t)*gt(sin(2*PI*1.3*t),0)':s=44100:d=40";
    let wav = d.join("src.wav");
    let m4a = d.join("src.m4a");
    for (out, codec) in [(&wav, ["-c:a", "pcm_s16le", "-ac", "2"]), (&m4a, ["-c:a", "aac", "-ar", "48000"])] {
        assert!(Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", tone]).args(codec).arg(out).status().unwrap().success());
    }
    let r = Reporter::silent();
    for src in [&wav, &m4a] {
        let out = d.join(src.extension().unwrap());
        let (v, a) = sep.split(src, 0, &out, 4, &r).unwrap();
        for stem in [&v, &a] {
            assert_eq!(yunxin_vision::separate::wav_frames(stem).unwrap(), 1_764_000, "{} 应该正好 40.00 秒", stem.display());
        }
    }
    let (s, v) = (mono(&wav), mono(&d.join("wav/vocals.wav")));
    let (from, len) = (2000usize, 22050usize);
    let seg = &s[from..from + len];
    let dot = |x: &[f64], y: &[f64]| x.iter().zip(y).map(|(a, b)| a * b).sum::<f64>();
    let best = (-1500i64..=1500)
        .map(|lag| {
            let y = &v[(from as i64 + lag) as usize..(from as i64 + lag) as usize + len];
            (dot(seg, y) / (dot(y, y) * dot(seg, seg)).sqrt().max(1e-9), lag)
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap();
    assert!(best.0 > 0.5, "人声和原声对不上：{best:?}");
    assert!(best.1.abs() <= 44, "人声偏了 {} 个采样", best.1);
    std::fs::remove_dir_all(&d).ok();
}
