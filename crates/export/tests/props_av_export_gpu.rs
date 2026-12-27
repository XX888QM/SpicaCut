
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use yunxin_core::Project;
use yunxin_export::*;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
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
    fn range(&mut self, a: i64, b: i64) -> i64 {
        a + self.below((b - a + 1) as u64) as i64
    }
    fn pick<T: Clone>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize].clone()
    }
}

const S: i64 = 1_000_000;

fn tools() -> Tools {
    Tools::locate(None).expect("要装 ffmpeg（YUNXIN_FFMPEG_DIR 指过去）")
}

fn gpu() -> Option<yunxin_render::Gpu> {
    yunxin_render::Gpu::new().map_err(|e| println!("没有显卡，跳过：{e}")).ok()
}

fn draft(t: &Tools, name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-gpu-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    for (args, file) in [
        (vec!["-f", "lavfi", "-i", "testsrc2=size=64x64", "-frames:v", "1"], "a.png"),
        (vec!["-f", "lavfi", "-i", "color=white:s=64x64", "-frames:v", "1"], "m.png"),
        (vec!["-f", "lavfi", "-i", "sine=f=440:r=48000:d=2", "-ac", "2"], "a.wav"),
    ] {
        let ok = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(d.join(file)).status().unwrap();
        assert!(ok.success());
    }
    d
}

fn project(stage: (u32, u32), fps: u32, tracks: Value, extra_stage: Value) -> Project {
    let mut st = json!({"width":stage.0,"height":stage.1,"fps":{"num":fps,"den":1}});
    st.as_object_mut().unwrap().extend(extra_stage.as_object().cloned().unwrap_or_default());
    Project::from_json(&json!({"version":1,"stage":st,"tracks":tracks}).to_string()).unwrap_or_else(|e| panic!("草稿不对：{}", e.message))
}

fn settings(w: u32, h: u32, fps: u32) -> VideoSettings {
    let mut v = VideoSettings::preset(Resolution::P480, w, h, fps);
    (v.width, v.height) = (w, h);
    v
}

fn draw(t: &Tools, g: &yunxin_render::Gpu, p: &Project, d: &Path, v: &VideoSettings, index: u64) -> (std::result::Result<Vec<u8>, String>, Vec<String>) {
    let mut f = ProjectFrames::new(t, g, Arc::new(p.clone()), d, v, &[]);
    let mut out = vec![0u8; f.format().frame_len(v.width, v.height)];
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f.frame(index, &mut out)));
    let r = match r {
        Ok(Ok(())) => Ok(out),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("panic".into()),
    };
    (r, f.warnings())
}


#[test]
fn missing_side_data_never_fails_a_frame() {
    let t = tools();
    let Some(g) = gpu() else { return };
    let d = draft(&t, "side");
    let seed = 0xB045;
    let mut rng = Rng::new(seed);
    for case in 0..14 {
        let mut tracks = Vec::new();
        let mut want = BTreeSet::new();
        let mut media_lost = false;
        for i in 0..rng.range(1, 3) {
            let kind = rng.below(6);
            let name: String = rng.pick(&["口播", "", "片段 2", "😀"]).into();
            let shown = if name.is_empty() { if kind == 5 { "没有.png".to_string() } else { "a.png".to_string() } } else { name.clone() };
            let mut clip = json!({"id": format!("c{i}"), "name": name, "start": 0, "src_in": 0, "src_out": S / 2,
                "source": {"type": "image", "path": if kind == 5 { "没有.png" } else { "a.png" }}});
            let o = clip.as_object_mut().unwrap();
            match kind {
                1 | 2 => {
                    let ext = if kind == 1 { "mp4" } else { "png" };
                    o.insert("matte".into(), json!([{"from": 0, "to": S / 2, "file": format!(".yunxin/matte/丢了{i}.{ext}")}]));
                    o.insert("visual".into(), json!({"effects": [{"name": "cutout", "params": {"softness": 0.3}}]}));
                    want.insert(format!("『{shown}』的抠像数据找不到了，这次没抠"));
                }
                3 => {
                    o.insert("matte".into(), json!([{"from": 0, "to": S / 2, "file": "m.png"}]));
                    o.insert("visual".into(), json!({"effects": [{"name": "cutout", "params": {"softness": 0.3}}]}));
                }
                4 => {
                    o.insert("face_points".into(), json!(format!(".yunxin/faces/丢了{i}.json")));
                    o.insert("visual".into(), json!({"effects": [{"name": "reshape", "params": {"slim": 0.4, "eyes": 0.3}}]}));
                    want.insert(format!("『{shown}』的人脸数据找不到了，这次没做美型"));
                }
                5 => media_lost = true,
                _ => {}
            }
            tracks.push(json!({"id": format!("t{i}"), "kind": "video", "main": i == 0, "clips": [clip]}));
        }
        let p = project((64, 64), 30, Value::Array(tracks), json!({}));
        let index = rng.range(0, 14) as u64;
        let (r, warnings) = draw(&t, &g, &p, &d, &settings(64, 64, 30), index);
        let input = format!("种子 {seed:#x} 第 {case} 组 第 {index} 帧：{} → {:?} {warnings:?}", p.to_json(), r.as_ref().err());
        if media_lost {
            assert!(r.as_ref().is_err_and(|e| e.contains("画不出来")), "{input}：素材丢了没报错");
            continue;
        }
        assert!(r.is_ok(), "{input}：数据丢了这一帧就画不出来");
        let got: BTreeSet<String> = warnings.iter().cloned().collect();
        assert_eq!(got.len(), warnings.len(), "{input}：提醒重复了");
        assert_eq!(got, want, "{input}：提醒不对");
    }
    let p = project((64, 64), 30, json!([{"id":"t1","kind":"video","main":true,"clips":[{"id":"c1","name":"口播","start":0,"src_in":0,"src_out":S / 2,
        "source":{"type":"image","path":"a.png"},"matte":[{"from":0,"to":S / 2,"file":".yunxin/matte/没了.mp4"}],
        "visual":{"effects":[{"name":"cutout","params":{"softness":0.3}}]}}]}]), json!({}));
    let mut o = ExportOptions::new(d.join("成片.mp4"));
    (o.audio, o.workers) = (None, 4);
    let done = export_project_full(&p, &d, &o, &Reporter::silent()).unwrap();
    assert!(done.file.exists());
    assert_eq!(done.warnings, ["『口播』的抠像数据找不到了，这次没抠"]);
    let _ = std::fs::remove_dir_all(&d);
}


fn moving(fps: u32) -> Project {
    project(
        (320, 180),
        fps,
        json!([{"id":"t1","kind":"video","main":true,"clips":[{"id":"c1","start":0,"src_in":0,"src_out":2 * S,"source":{"type":"solid","color":"#ffffff"},
            "visual":{"transform":{"scale_x":0.125,"scale_y":0.2222222}},
            "keyframes":{"x":[{"at":0,"value":-300},{"at":2 * S,"value":300}]}}]}]),
        json!({"motion_blur":{"samples":32,"shutter":0.5}}),
    )
}

fn smear(nv12: &[u8]) -> usize {
    nv12[90 * 320..91 * 320].iter().filter(|&&y| (40..=215).contains(&y)).count()
}

#[test]
fn motion_blur_follows_the_export_rate_for_any_pair() {
    let t = tools();
    let Some(g) = gpu() else { return };
    let d = std::env::temp_dir();
    let seed = 0xB084;
    let mut rng = Rng::new(seed);
    let rates = [10u32, 15, 24, 25, 30, 50, 60, 120];
    let mut cases = vec![(60u32, 30u32)];
    while cases.len() < 8 {
        cases.push((rng.pick(&rates), rng.pick(&rates)));
    }
    for (draft_fps, film) in cases {
        let other = rates.iter().copied().find(|&r| r != draft_fps).unwrap();
        let v = settings(320, 180, film);
        let a = smear(&draw(&t, &g, &moving(draft_fps), &d, &v, film as u64).0.unwrap());
        let b = smear(&draw(&t, &g, &moving(other), &d, &v, film as u64).0.unwrap());
        let want = 0.8 * 300.0 / film as f64;
        let input = format!("种子 {seed:#x}：草稿 {draft_fps} 帧（另一个 {other} 帧）按 {film} 帧导：影子 {a}、{b}，应约 {want:.1}");
        assert!(a.abs_diff(b) <= 1, "{input}：影子跟着草稿帧率变了");
        assert!((a as f64 - want).abs() <= 3.0, "{input}：影子长度不对");
    }
}


#[test]
fn audio_only_file_on_a_picture_clip_is_an_error_not_a_panic() {
    let t = tools();
    let Some(g) = gpu() else { return };
    let d = draft(&t, "noimage");
    let seed = 0xB116;
    let mut rng = Rng::new(seed);
    for case in 0..12 {
        let kind = rng.below(5);
        let source = match kind {
            0 => json!({"type":"video","path":"a.wav","duration":2 * S}),
            1 => json!({"type":"freeze","path":"a.wav","at":rng.range(0, S)}),
            2 => json!({"type":"image","path":"a.wav"}),
            3 => json!({"type":"freeze","path":"a.wav","at":0}),
            _ => json!({"type":"image","path":"a.png"}),
        };
        let mut clip = json!({"id":"c1","name":"口播","start":0,"src_in":0,"src_out":S,"source":source});
        if kind == 4 {
            let o = clip.as_object_mut().unwrap();
            o.insert("matte".into(), json!([{"from":0,"to":S,"file":"a.wav"}]));
            o.insert("visual".into(), json!({"effects":[{"name":"cutout","params":{"softness":0.3}}]}));
        }
        let p = project((64, 64), 30, json!([{"id":"t1","kind":"video","main":true,"clips":[clip]}]), json!({}));
        let index = rng.range(0, 29) as u64;
        let (r, warnings) = draw(&t, &g, &p, &d, &settings(64, 64, 30), index);
        let input = format!("种子 {seed:#x} 第 {case} 组（种类 {kind}）第 {index} 帧 → {:?} {warnings:?}", r.as_ref().err());
        assert!(r.as_ref().err().is_none_or(|e| e.as_str() != "panic"), "{input}：崩了");
        if kind == 4 {
            assert!(r.is_ok(), "{input}：遮罩不对就画不出来");
            assert_eq!(warnings, ["『口播』的抠像数据找不到了，这次没抠"], "{input}");
        } else {
            assert!(r.as_ref().is_err_and(|e| e.contains("没有画面")), "{input}：该报没有画面");
            let cover = std::panic::catch_unwind(|| export_cover_full(&p, &d, 0, "", &d.join("封面.jpg"), &[], None));
            assert!(matches!(cover, Ok(Err(_))), "{input}：封面没报错或崩了");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}


#[test]
fn gif_with_a_custom_ratio_exports() {
    let t = tools();
    let Some(_g) = gpu() else { return };
    let d = draft(&t, "gif-ratio");
    let p = project((1080, 1920), 30, json!([{"id":"t1","kind":"video","main":true,"clips":[{"id":"c1","start":0,"src_in":0,"src_out":S / 2,"source":{"type":"solid","color":"#ff0000"}}]}]), json!({}));
    let o = GifOptions { long: Some(320), fps: Some(10), frame: Some((4, 1)), fill: Fill::Contain };
    let file = d.join("a.gif");
    export_gif_with(&p, &d, 0, S / 2, &file, &[], &o, &Reporter::silent()).unwrap();
    let info = probe(&t, &file).unwrap();
    let video = info.stream("video").unwrap();
    assert_eq!((video.width, video.height, video.packets), (320, 80, 5));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn extreme_aspect_ratio_keeps_picture_and_frame_count() {
    let t = tools();
    let Some(_g) = gpu() else { return };
    let d = draft(&t, "extreme-ratio");
    let p = project((1540, 68), 10, json!([{"id":"t1","kind":"video","main":true,"clips":[{"id":"c1","start":0,"src_in":0,"src_out":S / 2,"source":{"type":"solid","color":"#ff0000"}}]}]), json!({}));
    let file = d.join("wide#?.mp4");
    let mut o = ExportOptions::new(&file);
    o.dimensions = Some((68, 208));
    o.encoder = EncoderChoice::Software;
    export_project(&p, &d, &o, &Reporter::silent()).unwrap();
    let info = probe(&t, &file).unwrap();
    let video = info.stream("video").unwrap();
    assert_eq!((video.width, video.height, video.packets), (68, 208, 5));
    let src = yunxin_media::Source::open(&t, &file).unwrap();
    let frames = src.frames(0.0, 0.5, &yunxin_media::FrameOpts::rgba(68, 208)).unwrap();
    let center = (104 * 68 + 34) * 4;
    assert_eq!(frames.map(|f| f.unwrap().data).filter(|p| p[0] < 20 && p[center] > 150 && p[center + 1] < 80).count(), 5);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn hdr_and_proxy_upload_limited_bt709() {
    use yunxin_render::{Compositor, Frame, ImageKind, Layer, Source, Sources, YuvMatrix};
    let t = tools();
    let Some(g) = gpu() else { return };
    let d = draft(&t, "hdr-upload");
    let hdr = d.join("hdr.mp4");
    let ok = Command::new(&t.ffmpeg)
        .args(["-v", "error", "-f", "lavfi", "-i", "color=c=0xe06020:s=128x64:r=20:d=0.2", "-c:v", "libx265", "-pix_fmt", "yuv420p10le"])
        .args(["-x265-params", "log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc:range=full", "-tag:v", "hvc1"])
        .arg(&hdr)
        .status()
        .unwrap();
    assert!(ok.success());
    let original = yunxin_media::Source::open(&t, &hdr).unwrap();
    assert!(original.color().tonemapped);
    let tags = &original.info().video.as_ref().unwrap().color;
    assert_eq!((tags.space.as_deref(), tags.range.as_deref()), (Some("bt2020nc"), Some("pc")));
    let opts = yunxin_media::ProxyOpts { short_side: 64, kbps: 4000 };
    yunxin_media::make_proxy(&t, &hdr, &d.join("proxy.mp4"), &opts, &false.into(), |_| {}).unwrap();
    let mut sources = MediaSources::new(&t, &d, (128, 64));
    let mut comp = Compositor::new(&g);
    let [a, b] = ["hdr.mp4", "proxy.mp4"].map(|name| {
        let source = yunxin_core::Source::Video { path: name.into(), duration: Some(200_000) };
        let img = sources.frame(&g, &yunxin_core::Layer { source, ..Default::default() }).unwrap();
        assert_eq!(img.kind, ImageKind::Nv12 { matrix: YuvMatrix::Bt709, full_range: false });
        comp.render(&Frame::new(128, 64).with(Layer::new(Source::Image(&img), [128.0, 64.0], [64.0, 32.0]))).unwrap();
        comp.read_rgba().unwrap()
    });
    let i = (32 * 128 + 64) * 4;
    assert!(a[i].saturating_sub(a[i + 2]) > 50 && b[i].saturating_sub(b[i + 2]) > 50);
    assert!((i..i + 3).all(|k| a[k].abs_diff(b[k]) <= 8), "{:?} {:?}", &a[i..i + 3], &b[i..i + 3]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn gif_rounding_keeps_the_edges_of_the_composition() {
    let t = tools();
    let Some(_g) = gpu() else { return };
    let d = draft(&t, "gif-edges");
    for (stage, long, frame, fill, w, h) in [
        ((320, 1000), 320, (4, 1), Fill::Contain, 320, 80),
        ((1012, 1000), 64, (1, 1), Fill::Cover, 64, 64),
    ] {
        let p = project(stage, 10, json!([
            {"id":"t1","kind":"video","main":true,"clips":[{"id":"red","start":0,"src_in":0,"src_out":S / 2,"source":{"type":"solid","color":"#ff0000"}}]},
            {"id":"t2","kind":"video","clips":[{"id":"blue","start":0,"src_in":0,"src_out":S / 2,"source":{"type":"solid","color":"#0000ff"},"visual":{"transform":{"scale_x":0.75,"scale_y":0.75}}}]}
        ]), json!({}));
        let o = GifOptions { long: Some(long), fps: Some(10), frame: Some(frame), fill };
        let file = d.join(format!("{long}.gif"));
        export_gif_with(&p, &d, 0, S / 2, &file, &[], &o, &Reporter::silent()).unwrap();
        let info = probe(&t, &file).unwrap();
        let video = info.stream("video").unwrap();
        assert_eq!((video.width, video.height, video.packets), (w, h, 5));
        let src = yunxin_media::Source::open(&t, &file).unwrap();
        let pixels = src.frame_at(0.0, &yunxin_media::FrameOpts::rgba(w, h)).unwrap().data;
        let pixel = |x, y| {
            let i = ((y * w + x) * 4u32) as usize;
            &pixels[i..i + 3]
        };
        assert!(pixel(w / 2, h / 2)[2] > 180);
        let (left, right) = if fill == Fill::Contain {
            assert!(pixel(142, 40).iter().chain(pixel(176, 40)).all(|&c| c < 30));
            (147, 170)
        } else {
            (1, w - 2)
        };
        for (x, y) in [(w / 2, 1), (w / 2, h - 2), (left, h / 2), (right, h / 2)] {
            assert!(pixel(x, y)[0] > 160, "{fill:?} ({x},{y}): {:?}", pixel(x, y));
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}
