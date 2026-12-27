
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use yunxin_core::Project;
use yunxin_export::*;

fn ff(t: &Tools, args: &[&str], out: &Path) {
    let ok = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(out).status().unwrap();
    assert!(ok.success());
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-export-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

const W: usize = 360;
const H: usize = 640;

fn rgba_at(t: &Tools, f: &Path, n: u32, vp9: bool) -> Vec<u8> {
    let mut c = Command::new(&t.ffmpeg);
    c.args(["-hide_banner", "-loglevel", "error"]);
    if vp9 {
        c.args(["-c:v", "libvpx-vp9"]);
    }
    let o = c.arg("-i").arg(f).args(["-vf", &format!("select=eq(n\\,{n})"), "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"]).output().unwrap();
    assert_eq!(o.stdout.len(), W * H * 4, "{}：{}", f.display(), String::from_utf8_lossy(&o.stderr));
    o.stdout
}

fn probe_line(t: &Tools, f: &Path, what: &str) -> String {
    let o = Command::new(&t.ffprobe).args(["-v", "error", "-show_entries", what, "-of", "csv=p=0"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn video_facts(t: &Tools, f: &Path) -> String {
    let o = Command::new(&t.ffprobe).args(["-v", "error", "-count_packets", "-select_streams", "v:0", "-show_entries", "stream=nb_read_packets,r_frame_rate", "-of", "csv=p=0"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn rms(t: &Tools, f: &Path) -> f64 {
    let o = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-i"]).arg(f).args(["-vn", "-f", "f32le", "-ac", "1", "-ar", "48000", "-"]).output().unwrap();
    let x: Vec<f32> = o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn over(px: &[u8], bg: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
    let mut out = Vec::with_capacity(W * H * 3);
    for (i, p) in px.chunks_exact(4).enumerate() {
        let (a, b) = (p[3] as f64 / 255.0, bg(i % W, i / W));
        out.extend((0..3).map(|k| (p[k] as f64 * a + b[k] as f64 * (1.0 - a)).round() as u8));
    }
    out
}

fn write_png(t: &Tools, rgb: &[u8], w: usize, h: usize, out: &Path) {
    use std::io::Write;
    let mut p = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{w}x{h}"), "-i", "-"])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(rgb).unwrap();
    assert!(p.wait().unwrap().success());
}

#[test]
fn transparent_exports_keep_alpha_straight_and_sound() {
    let t = Tools::locate(None).unwrap();
    let d = dir("alpha");
    ff(
        &t,
        &["-f", "lavfi", "-i", "color=c=0x00ff00:s=360x640:r=30:d=2,drawbox=x=120:y=60:w=120:h=160:color=0xff8000:t=fill", "-f", "lavfi", "-i", "sine=f=440:r=48000:d=2"],
        &d.join("fg.mp4"),
    );
    ff(&t, &["-f", "lavfi", "-i", "color=c=0xff8000:s=360x640:r=30:d=2", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv444p"], &d.join("orange.mp4"));
    ff(
        &t,
        &["-f", "lavfi", "-i", "color=c=black:s=360x640:r=30:d=2", "-vf", "drawbox=x=60:y=430:w=240:h=90:color=white:t=fill,gblur=sigma=6,format=gray,scale=in_range=pc:out_range=tv,format=yuv420p", "-c:v", "libx264", "-qp", "0"],
        &d.join("matte.mp4"),
    );
    let p = Project::from_json(
        r#"{"version":1,"stage":{"width":360,"height":640,"fps":{"num":30,"den":1}},"tracks":[
            {"id":"t1","kind":"video","main":true,"clips":[{"id":"c1","start":0,"src_in":0,"src_out":2000000,"source":{"type":"video","path":"fg.mp4","duration":2000000},
              "visual":{"effects":[{"name":"chroma_key","params":{"color_rgb":65280,"tolerance":0.5,"softness":0.3,"spill":0.8}}]}}]},
            {"id":"t3","kind":"video","clips":[{"id":"c3","start":0,"src_in":0,"src_out":2000000,"source":{"type":"video","path":"orange.mp4","duration":2000000},
              "matte":[{"from":0,"to":2000000,"file":"matte.mp4"}],"visual":{"effects":[{"name":"cutout","params":{"softness":0.3}}]}}]},
            {"id":"tx","kind":"text","clips":[{"id":"c2","start":0,"src_in":0,"src_out":2000000,"source":{"type":"text","text":"云鑫","style":{"size":120}}}]}]}"#,
    )
    .unwrap_or_else(|e| panic!("{}", e.message));
    let sw = EncoderChoice::Software;
    let mut formats = vec![(Codec::ProRes4444, Container::Mov, "prores.mov", EncoderChoice::Auto), (Codec::Vp9, Container::Webm, "vp9.webm", sw), (Codec::ProRes4444, Container::Mov, "prores-ks.mov", sw)];
    if cfg!(target_os = "macos") {
        formats.insert(1, (Codec::HevcAlpha, Container::Mov, "hevc.mov", EncoderChoice::Auto));
    }
    let mut sheet = Vec::new();
    for (codec, container, name, encoder) in formats {
        let out = d.join(name);
        let mut o = ExportOptions::new(&out);
        (o.codec, o.container, o.encoder) = (codec, container, encoder);
        let got = export_project_full(&p, &d, &o, &Reporter::silent()).unwrap_or_else(|e| panic!("{codec:?}: {e}"));
        assert!(got.warnings.is_empty(), "{:?}", got.warnings);
        let vp9 = codec == Codec::Vp9;
        let px = rgba_at(&t, &out, 15, vp9);
        let at = |x: usize, y: usize| &px[(y * W + x) * 4..(y * W + x) * 4 + 4];

        let bg_max = (560..H).flat_map(|y| (0..W).map(move |x| (x, y))).map(|(x, y)| at(x, y)[3]).max().unwrap();
        assert!(bg_max <= 2, "{codec:?} 背景的 alpha 最大 {bg_max}");
        for (x, y) in [(150, 90), (180, 140), (220, 200)] {
            let c = at(x, y);
            assert!(c[3] >= 253 && c[0] >= 235 && (100..=150).contains(&c[1]) && c[2] <= 25, "{codec:?} 方块里 ({x},{y}) = {c:?}");
        }
        let text: Vec<&[u8]> = (240..420).flat_map(|y| (0..W).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect();
        let solid: Vec<&&[u8]> = text.iter().filter(|c| c[3] >= 250).collect();
        assert!(solid.len() > 500 && solid.iter().all(|c| c[0].min(c[1]).min(c[2]) >= 225), "{codec:?} 字的实心处 {} 个", solid.len());
        let edge: Vec<&&[u8]> = text.iter().filter(|c| (40..=215).contains(&c[3])).collect();
        let mean = |v: &[&&[u8]], f: &dyn Fn(&[u8]) -> f64| v.iter().map(|c| f(c)).sum::<f64>() / v.len().max(1) as f64;
        let (edge_white, edge_alpha) = (mean(&edge, &|c| c[0].min(c[1]).min(c[2]) as f64), mean(&edge, &|c| c[3] as f64));
        println!("{codec:?}：背景 alpha ≤ {bg_max}，字实心 {} 个，字边 {} 个，字边颜色最暗通道平均 {edge_white:.0}（alpha 平均 {edge_alpha:.0}）", solid.len(), edge.len());
        assert!(edge.len() > 50 && edge_white >= 200.0, "{codec:?} 字边发暗：{edge_white:.0}（{} 个）", edge.len());
        let soft: Vec<&[u8]> = (400..552).flat_map(|y| (0..W).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect();
        let inside = at(180, 475);
        assert!(inside[3] >= 253 && inside[0] >= 240 && (110..=145).contains(&inside[1]), "{codec:?} 遮罩里面 {inside:?}");
        let fringe: Vec<&[u8]> = soft.into_iter().filter(|c| (40..=215).contains(&c[3])).collect();
        let avg = |k: usize| fringe.iter().map(|c| c[k] as f64).sum::<f64>() / fringe.len().max(1) as f64;
        println!("{codec:?}：遮罩软边 {} 个，平均颜色 ({:.0}, {:.0}, {:.0})，alpha 平均 {:.0}", fringe.len(), avg(0), avg(1), avg(2), avg(3));
        assert!(fringe.len() > 500 && avg(0) >= 230.0 && (105.0..=150.0).contains(&avg(1)), "{codec:?} 遮罩软边发暗或变色");

        let v = probe_line(&t, &out, "stream=codec_name,profile:stream_tags=alpha_mode");
        match codec {
            Codec::ProRes4444 => assert!(v.contains("prores") && v.contains("4444"), "{v}"),
            Codec::HevcAlpha => {
                assert!(v.contains("hevc"), "{v}");
                let bytes = std::fs::read(&out).unwrap();
                let i = bytes.windows(6).position(|w| w == [0x00, 0x09, 0x4e, 0x01, 0xa5, 0x04]).expect("有透明度说明");
                assert_eq!(bytes[i + 6], 0, "透明度说明还是预乘");
            }
            _ => assert!(v.contains("vp9") && v.contains("1"), "{v}"),
        }
        let audio = probe_line(&t, &out, "stream=codec_type,codec_name");
        assert!(audio.contains("audio") && audio.contains(if vp9 { "opus" } else { "aac" }), "{codec:?} 声音：{audio}");
        let loud = rms(&t, &out);
        assert!(loud > 0.05, "{codec:?} 声音太小：{loud}");
        assert_eq!(video_facts(&t, &out), "30/1,60", "{codec:?}");

        let checker = over(&px, |x, y| if (x / 20 + y / 20) % 2 == 0 { [235, 235, 235] } else { [150, 150, 150] });
        let red = over(&px, |_, _| [220, 30, 30]);
        for row in 0..H {
            sheet.extend_from_slice(&checker[row * W * 3..(row + 1) * W * 3]);
            sheet.extend_from_slice(&red[row * W * 3..(row + 1) * W * 3]);
        }
    }
    if let Some(shots) = std::env::var_os("YUNXIN_SHOTS") {
        std::fs::create_dir_all(&shots).unwrap();
        write_png(&t, &sheet, W * 2, sheet.len() / (W * 2 * 3), &Path::new(&shots).join("alpha-sheet.png"));
    }
    let mut o = ExportOptions::new(d.join("x.mp4"));
    o.codec = Codec::Vp9;
    assert!(matches!(export_project(&p, &d, &o, &Reporter::silent()), Err(ExportError::Invalid(_))));
    let _ = std::fs::remove_dir_all(&d);
}

fn lumas(t: &Tools, f: &Path) -> Vec<f64> {
    let o = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-i"]).arg(f).args(["-vf", "extractplanes=y", "-f", "rawvideo", "-"]).output().unwrap();
    o.stdout.chunks_exact(64 * 64).map(|p| p.iter().map(|&v| v as f64).sum::<f64>() / p.len() as f64).collect()
}

fn ramp(t: &Tools, d: &Path, name: &str, rate: u32) {
    let src = format!("nullsrc=s=64x64:r={rate},geq=lum='40+mod(N*6,180)':cb=128:cr=128");
    ff(t, &["-f", "lavfi", "-i", &src, "-f", "lavfi", "-i", "sine=f=330:r=48000", "-t", "3", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv420p", "-c:a", "aac", "-ac", "2"], &d.join(name));
}

fn ramp_project(name: &str, fps: (u32, u32)) -> Project {
    Project::from_json(&format!(
        r#"{{"version":1,"stage":{{"width":64,"height":64,"fps":{{"num":{},"den":{}}}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
            {{"id":"c1","start":0,"src_in":0,"src_out":3000000,"source":{{"type":"video","path":"{name}","duration":3000000}}}}]}}]}}"#,
        fps.0, fps.1
    ))
    .unwrap_or_else(|e| panic!("{}", e.message))
}

#[test]
fn rates_up_to_120_and_ntsc_are_frame_exact() {
    let t = Tools::locate(None).unwrap();
    let d = dir("fps120");
    ramp(&t, &d, "r120.mp4", 120);
    ramp(&t, &d, "r30.mp4", 30);
    let level = |k: usize| 40.0 + ((k * 6) % 180) as f64;

    let out = d.join("120.mp4");
    let o = ExportOptions::new(&out);
    export_project(&ramp_project("r120.mp4", (120, 1)), &d, &o, &Reporter::silent()).unwrap();
    let y = lumas(&t, &out);
    assert_eq!(y.len(), 360);
    for (i, v) in y.iter().enumerate() {
        assert!((v - level(i)).abs() <= 2.5, "120→120 第 {i} 帧亮度 {v:.1}，应为 {}", level(i));
    }
    assert_eq!(verify(&t, &out, &Expect { frames: 360, fps: Fps::new(120, 1), width: 64, height: 64, audio: true }).unwrap(), Vec::<String>::new());

    let out = d.join("30to120.mp4");
    let mut o = ExportOptions::new(&out);
    o.fps = Some(Fps::new(120, 1));
    export_project(&ramp_project("r30.mp4", (30, 1)), &d, &o, &Reporter::silent()).unwrap();
    let y = lumas(&t, &out);
    assert_eq!(y.len(), 360);
    for (i, v) in y.iter().enumerate() {
        assert!((v - level(i / 4)).abs() <= 2.5, "30→120 第 {i} 帧亮度 {v:.1}，应为素材第 {} 帧的 {}", i / 4, level(i / 4));
    }
    assert_eq!(verify(&t, &out, &Expect { frames: 360, fps: Fps::new(120, 1), width: 64, height: 64, audio: true }).unwrap(), Vec::<String>::new());

    let out = d.join("ntsc.mp4");
    export_project(&ramp_project("r30.mp4", (30000, 1001)), &d, &ExportOptions::new(&out), &Reporter::silent()).unwrap();
    assert_eq!(verify(&t, &out, &Expect { frames: 90, fps: Fps::new(30000, 1001), width: 64, height: 64, audio: true }).unwrap(), Vec::<String>::new());
    assert_eq!(video_facts(&t, &out), "30000/1001,90");

    let out = d.join("30to60.mp4");
    let mut o = ExportOptions::new(&out);
    (o.fps, o.audio) = (Some(Fps::new(60, 1)), None);
    export_project(&ramp_project("r30.mp4", (30, 1)), &d, &o, &Reporter::silent()).unwrap();
    let y = lumas(&t, &out);
    assert_eq!(y.len(), 180);
    assert!(y.iter().enumerate().all(|(i, v)| (v - level(i / 2)).abs() <= 2.5), "30→60 不是每帧停 2 帧");
    let _ = std::fs::remove_dir_all(&d);
}
