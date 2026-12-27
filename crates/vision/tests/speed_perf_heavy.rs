
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use yunxin_core::secs;
use yunxin_vision::face::look_size;
use yunxin_vision::face::mesh::{FaceMesh, MeshDetector};
use yunxin_vision::face::points::{PointDetector, track_points};
use yunxin_vision::face::yunet::YuNet;
use yunxin_vision::ffmpeg::{Facts, Frames, facts};
use yunxin_vision::matte::{Modnet, matte_video, steady3, work_size};
use yunxin_vision::{Reporter, interp, separate, steady};

fn video() -> Option<PathBuf> {
    let v = std::env::var_os("YX_BENCH_VIDEO").map(PathBuf::from);
    if v.is_none() {
        eprintln!("没给 YX_BENCH_VIDEO，跳过");
    }
    v
}
fn runs() -> usize {
    std::env::var("YX_BENCH_RUNS").ok().and_then(|s| s.parse().ok()).unwrap_or(3)
}
fn env(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).map(PathBuf::from)
}
fn tmp(name: &str) -> PathBuf {
    let d = env("YX_BENCH_TMP").unwrap_or_else(std::env::temp_dir).join(format!("yx-speed-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn now(t: Instant) -> f64 {
    t.elapsed().as_secs_f64()
}
fn decode_all(file: &Path, f: &Facts, w: u32, h: u32, pix: &str, max: usize) -> (Vec<Vec<u8>>, f64) {
    let t = Instant::now();
    let frames: Vec<Vec<u8>> = Frames::video(file, 0, None, f, w, h, pix).unwrap().take(max).map(|x| x.unwrap()).collect();
    (frames, now(t))
}
fn threads() -> usize {
    std::thread::available_parallelism().map_or(8, |n| n.get())
}

#[test]
#[ignore]
fn steady_split() {
    let Some(file) = video() else { return };
    let f = facts(&file).unwrap();
    let (w, h) = steady::probe_size(&f);
    for run in 0..runs() {
        let t = Instant::now();
        let (moves, _, _) = steady::measure(&file, 0, None, &f, &Reporter::silent()).unwrap();
        let whole = now(t);
        let (frames, decode) = decode_all(&file, &f, w, h, "gray", usize::MAX);
        let t = Instant::now();
        let serial: Vec<_> = frames.windows(2).map(|p| steady::move_of(&p[0], &p[1], w as usize, h as usize)).collect();
        let one = now(t);
        let n = threads();
        let t = Instant::now();
        let pairs: Vec<usize> = (1..frames.len()).collect();
        let parallel: Vec<_> = std::thread::scope(|s| {
            let parts: Vec<_> = pairs.chunks(pairs.len().div_ceil(n)).map(|c| s.spawn(|| c.iter().map(|&k| steady::move_of(&frames[k - 1], &frames[k], w as usize, h as usize)).collect::<Vec<_>>())).collect();
            parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
        });
        let many = now(t);
        assert_eq!(serial, parallel, "分线程算的结果要跟一帧一帧算的一样");
        assert_eq!(&moves[1..], &serial[..], "跟产品的 measure 一样");
        println!("{}", serde_json::json!({ "what": "steady", "run": run, "frames": frames.len(), "size": [w, h], "measure_total": whole, "decode_only": decode, "move_of_serial": one, "move_of_parallel": many, "threads": n }));
    }
}

#[test]
#[ignore]
fn matte_split() {
    let Some(file) = video() else { return };
    let (Some(ort), Some(model)) = (env("YUNXIN_ORT"), env("YUNXIN_MODNET")) else { return eprintln!("没给 YUNXIN_ORT / YUNXIN_MODNET，跳过") };
    let f = facts(&file).unwrap();
    let size = work_size(f.w, f.h);
    let dir = tmp("matte");
    let sample = 150;
    for run in 0..runs() {
        let t = Instant::now();
        let mut net = Modnet::new(&model, &ort, size, true).unwrap();
        let load_gpu = now(t);
        let t = Instant::now();
        let mut cpu = Modnet::new(&model, &ort, size, false).unwrap();
        let load_cpu = now(t);
        let (frames, decode) = decode_all(&file, &f, size.0, size.1, "rgb24", sample);
        let _ = net.alpha(&frames[0]).unwrap();
        let t = Instant::now();
        let alphas: Vec<Vec<u8>> = frames.iter().map(|x| net.alpha(x).unwrap()).collect();
        let infer_gpu = now(t) / frames.len() as f64;
        let _ = cpu.alpha(&frames[0]).unwrap();
        let t = Instant::now();
        for x in frames.iter().take(30) {
            cpu.alpha(x).unwrap();
        }
        let infer_cpu = now(t) / 30.0;
        let t = Instant::now();
        for w in alphas.windows(3) {
            std::hint::black_box(steady3(&w[0], &w[1], &w[2]));
        }
        let smooth = now(t) / (alphas.len() - 2) as f64;
        drop(cpu);
        let t = Instant::now();
        let mut net2 = Modnet::new(&model, &ort, size, true).unwrap();
        let reload_gpu = now(t);
        let t = Instant::now();
        let n = matte_video(&mut net2, &file, &f, (0, secs(1e6)), &dir.join("m.mp4"), &Reporter::silent(), &mut |_| {}).unwrap();
        let whole = now(t);
        println!("{}", serde_json::json!({ "what": "matte", "run": run, "size": size, "load_gpu_first": load_gpu, "load_cpu": load_cpu, "reload_gpu": reload_gpu, "decode_per_frame": decode / frames.len() as f64, "infer_gpu_per_frame": infer_gpu, "infer_cpu_per_frame": infer_cpu, "steady3_per_frame": smooth, "matte_video_total": whole, "matte_video_frames": n }));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore]
fn face_split() {
    let Some(file) = video() else { return };
    let (Some(ort), Some(yunet), Some(mesh_model)) = (env("YUNXIN_ORT"), env("YUNXIN_YUNET"), env("YUNXIN_MESH")) else { return eprintln!("没给 YUNXIN_ORT / YUNXIN_YUNET / YUNXIN_MESH，跳过") };
    let f = facts(&file).unwrap();
    let (w, h) = look_size(f.w, f.h);
    let sample = 150;
    let total = Frames::video(&file, 0, None, &f, 16, 16, "gray").unwrap().count();
    let length = secs(total as f64 / f.fps);
    for run in 0..runs() {
        let t = Instant::now();
        let mut det = YuNet::new(&yunet, &ort).unwrap();
        let load_yunet = now(t);
        let t = Instant::now();
        let mut mesh = FaceMesh::new(&mesh_model, &ort).unwrap();
        let load_mesh = now(t);
        let (frames, decode) = decode_all(&file, &f, w as u32, h as u32, "bgr24", sample);
        let _ = det.marks(&frames[0], w, h).unwrap();
        let t = Instant::now();
        let found: Vec<_> = frames.iter().map(|x| PointDetector::marks(&mut det, x, w, h).unwrap()).collect();
        let yunet_per_frame = now(t) / frames.len() as f64;
        let t = Instant::now();
        let mut faces = 0;
        for (x, l) in frames.iter().zip(&found) {
            for m in l {
                faces += 1;
                std::hint::black_box(mesh.mesh(x, w, h, m).unwrap());
            }
        }
        let mesh_per_face = now(t) / faces.max(1) as f64;
        let t = Instant::now();
        let five = track_points(&file, 0, length, &mut det, None, &Reporter::silent()).unwrap();
        let five_total = now(t);
        let t = Instant::now();
        let dense = track_points(&file, 0, length, &mut det, Some(&mut mesh as &mut dyn MeshDetector), &Reporter::silent()).unwrap();
        let dense_total = now(t);
        println!("{}", serde_json::json!({ "what": "face", "run": run, "size": [w, h], "frames": dense.count, "faces_in_sample": faces, "load_yunet": load_yunet, "load_mesh": load_mesh, "decode_per_frame": decode / frames.len() as f64, "yunet_per_frame": yunet_per_frame, "mesh_per_face": mesh_per_face, "track_5_total": five_total, "track_5_frames": five.count, "track_478_total": dense_total }));
    }
}

#[test]
#[ignore]
fn frames_parallel() {
    let Some(file) = video() else { return };
    let Some(ort) = env("YUNXIN_ORT") else { return eprintln!("没给 YUNXIN_ORT，跳过") };
    let f = facts(&file).unwrap();
    let workers: Vec<usize> = std::env::var("YX_WORKERS").unwrap_or_else(|_| "1,2,4".into()).split(',').filter_map(|s| s.parse().ok()).collect();
    let sample = 120;
    if let (Some(yunet), Some(mesh_model)) = (env("YUNXIN_YUNET"), env("YUNXIN_MESH")) {
        let (w, h) = look_size(f.w, f.h);
        let (frames, _) = decode_all(&file, &f, w as u32, h as u32, "bgr24", sample);
        let mut want: Option<Vec<usize>> = None;
        for &n in &workers {
            for run in 0..runs() {
                let mut sets: Vec<(YuNet, FaceMesh)> = (0..n).map(|_| (YuNet::with_sessions(&yunet, &ort, 2, 1, true).unwrap(), FaceMesh::new(&mesh_model, &ort).unwrap())).collect();
                for (d, _) in &sets {
                    d.marks(&frames[0], w, h).unwrap();
                }
                let t = Instant::now();
                let got: Vec<(usize, usize)> = std::thread::scope(|s| {
                    let hs: Vec<_> = sets
                        .iter_mut()
                        .enumerate()
                        .map(|(k, (d, m))| {
                            let frames = &frames;
                            s.spawn(move || {
                                let mut out = vec![];
                                for i in (k..frames.len()).step_by(n) {
                                    let found = d.marks(&frames[i], w, h).unwrap();
                                    let pts = found.iter().filter_map(|x| m.mesh(&frames[i], w, h, x).unwrap()).count();
                                    out.push((i, found.len() * 1000 + pts));
                                }
                                out
                            })
                        })
                        .collect();
                    hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
                });
                let secs = now(t);
                let mut got = got;
                got.sort();
                let shape: Vec<usize> = got.iter().map(|x| x.1).collect();
                let same = *want.get_or_insert_with(|| shape.clone()) == shape;
                println!("{}", serde_json::json!({ "what": "face_parallel", "workers": n, "run": run, "frames": frames.len(), "secs": secs, "fps": frames.len() as f64 / secs, "same_faces_as_1_worker": same }));
            }
        }
    }
    if let Some(model) = env("YUNXIN_MODNET") {
        let size = work_size(f.w, f.h);
        let (frames, _) = decode_all(&file, &f, size.0, size.1, "rgb24", sample);
        let mut want: Option<Vec<Vec<u8>>> = None;
        for &n in &workers {
            for run in 0..runs() {
                let mut nets: Vec<Modnet> = (0..n).map(|_| Modnet::new(&model, &ort, size, true).unwrap()).collect();
                for net in &mut nets {
                    net.alpha(&frames[0]).unwrap();
                }
                let t = Instant::now();
                let mut got: Vec<(usize, Vec<u8>)> = std::thread::scope(|s| {
                    let hs: Vec<_> = nets
                        .iter_mut()
                        .enumerate()
                        .map(|(k, net)| {
                            let frames = &frames;
                            s.spawn(move || (k..frames.len()).step_by(n).map(|i| (i, net.alpha(&frames[i]).unwrap())).collect::<Vec<_>>())
                        })
                        .collect();
                    hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
                });
                let secs = now(t);
                got.sort_by_key(|x| x.0);
                let alphas: Vec<Vec<u8>> = got.into_iter().map(|x| x.1).collect();
                let w0 = want.get_or_insert_with(|| alphas.clone());
                let worst = w0.iter().zip(&alphas).flat_map(|(a, b)| a.iter().zip(b).map(|(p, q)| p.abs_diff(*q))).max().unwrap_or(0);
                println!("{}", serde_json::json!({ "what": "matte_parallel", "workers": n, "run": run, "frames": frames.len(), "secs": secs, "fps": frames.len() as f64 / secs, "max_alpha_diff_vs_1_worker": worst }));
            }
        }
    }
}

#[test]
#[ignore]
fn separate_split() {
    let Some(file) = video() else { return };
    let (Some(bin), Some(model)) = (env("YX_SEP_BIN"), env("YX_SEP_DIR")) else { return eprintln!("没给 YX_SEP_BIN / YX_SEP_DIR，跳过") };
    let sep = separate::Separator::new(&bin, &model).unwrap();
    let list = std::env::var("YX_SEP_THREADS").unwrap_or_else(|_| "4".into());
    let dir = tmp("sep");
    for th in list.split(',').filter_map(|s| s.parse::<usize>().ok()) {
        for run in 0..runs() {
            let marks: Arc<Mutex<Vec<(u64, f64)>>> = Arc::default();
            let t0 = Instant::now();
            let m = marks.clone();
            let r = Reporter::new(move |p| m.lock().unwrap().push((p.done, t0.elapsed().as_secs_f64())));
            let out = dir.join(format!("{th}-{run}"));
            sep.split(&file, 0, &out, th, &r).unwrap();
            let total = now(t0);
            let l = marks.lock().unwrap();
            let at = |d: u64| l.iter().find(|x| x.0 == d).map_or(f64::NAN, |x| x.1);
            println!("{}", serde_json::json!({ "what": "separate", "threads": th, "run": run, "total": total, "read_audio": at(1) - at(0), "split": at(2) - at(1), "after": total - at(2) }));
            std::fs::remove_dir_all(&out).unwrap();
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore]
fn interp_split() {
    let Some(file) = video() else { return };
    let p: Vec<f64> = std::env::var("YX_INTERP").unwrap_or_else(|_| "5,4,0.5".into()).split(',').map(|s| s.parse().unwrap()).collect();
    let f = facts(&file).unwrap();
    let rate = interp::target_rate(f.fps, p[2]);
    let dir = tmp("interp");
    for mode in [interp::Smooth::Blend, interp::Smooth::Flow] {
        eprintln!("{mode:?} 滤镜：{}", interp::filter(&f, mode, rate));
        for run in 0..runs() {
            let t = Instant::now();
            interp::interpolate(&file, secs(p[0]), secs(p[1]), p[2], mode, &dir.join(format!("{mode:?}-{run}.mp4")), &interp::default_codec(), &Reporter::silent()).unwrap();
            let total = now(t);
            println!("{}", serde_json::json!({ "what": "interp", "mode": format!("{mode:?}"), "run": run, "source_secs": p[1], "speed": p[2], "out_fps": rate, "out_frames": (p[1] * rate).round(), "total": total }));
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
