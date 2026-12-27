
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_core::Project;
use yunxin_export::*;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-delivery-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn ff(t: &Tools, args: &[&str]) {
    let ok = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).status().unwrap();
    assert!(ok.success(), "{args:?}");
}

fn probe(t: &Tools, f: &Path, what: &str, stream: &str) -> String {
    let o = Command::new(&t.ffprobe).args(["-v", "error", "-select_streams", stream, "-show_entries", what, "-of", "csv=p=0"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn rgb_at(t: &Tools, f: &Path, at: f64) -> (usize, usize, Vec<u8>) {
    let wh = probe(t, f, "stream=width,height", "v:0");
    let (w, h) = wh.split_once(',').map(|(a, b)| (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap())).unwrap();
    let o = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{at:.3}"), "-i"]).arg(f).args(["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]).output().unwrap();
    assert_eq!(o.stdout.len(), w * h * 3, "{}", String::from_utf8_lossy(&o.stderr));
    (w, h, o.stdout)
}

fn px(img: &(usize, usize, Vec<u8>), x: usize, y: usize) -> [u8; 3] {
    let i = (y * img.0 + x) * 3;
    [img.2[i], img.2[i + 1], img.2[i + 2]]
}

fn export(p: &Project, d: &Path, name: &str, f: impl FnOnce(&mut ExportOptions)) -> Option<PathBuf> {
    let out = d.join(name);
    let mut o = ExportOptions::new(&out);
    f(&mut o);
    match export_project(p, d, &o, &Reporter::silent()) {
        Ok(f) => Some(f),
        Err(ExportError::Invalid(m)) if m.contains("显卡") => None,
        Err(e) => panic!("{e}"),
    }
}

fn red_blue() -> Project {
    Project::from_json(
        r##"{"version":1,"stage":{"width":180,"height":320,"fps":{"num":30,"den":1}},"tracks":[{"id":"t1","kind":"video","main":true,"clips":[
        {"id":"r","start":0,"src_in":0,"src_out":2000000,"source":{"type":"solid","color":"#ff0000"}},
        {"id":"b","start":2000000,"src_in":0,"src_out":2000000,"source":{"type":"solid","color":"#0000ff"}}]}]}"##,
    )
    .unwrap()
}

fn reddish(c: [u8; 3]) -> bool {
    c[0] > 200 && c[1] < 60 && c[2] < 60
}
fn bluish(c: [u8; 3]) -> bool {
    c[2] > 200 && c[0] < 60 && c[1] < 60
}
fn black(c: [u8; 3]) -> bool {
    c.iter().all(|&v| v < 30)
}

#[test]
fn another_ratio_letterboxes_or_fills() {
    let t = Tools::locate(None).unwrap();
    let d = dir("ratio");
    let p = red_blue();
    let Some(f) = export(&p, &d, "contain.mp4", |o| o.frame = Some((16, 9))) else { return };
    let img = rgb_at(&t, &f, 1.0);
    assert_eq!((img.0, img.1), (320, 180), "比例换成 16:9");
    assert!(reddish(px(&img, 160, 90)), "中间是片子：{:?}", px(&img, 160, 90));
    assert!(black(px(&img, 10, 90)) && black(px(&img, 310, 90)), "两边是黑边：{:?} {:?}", px(&img, 10, 90), px(&img, 310, 90));
    let f = export(&p, &d, "cover.mp4", |o| (o.frame, o.fill) = (Some((16, 9)), Fill::Cover)).unwrap();
    let img = rgb_at(&t, &f, 3.0);
    assert_eq!((img.0, img.1), (320, 180));
    for (x, y) in [(4, 4), (160, 90), (316, 176)] {
        assert!(bluish(px(&img, x, y)), "铺满：({x},{y}) {:?}", px(&img, x, y));
    }
    let f = export(&p, &d, "720.mp4", |o| (o.frame, o.resolution) = (Some((16, 9)), Some(Resolution::P720))).unwrap();
    assert_eq!(probe(&t, &f, "stream=width,height", "v:0"), "1280,720");
    let f = export(&p, &d, "alpha.mov", |o| (o.frame, o.codec, o.container, o.audio) = (Some((1, 1)), Codec::ProRes4444, Container::Mov, None)).unwrap();
    let o = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-ss", "1", "-i"]).arg(&f).args(["-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"]).output().unwrap();
    assert_eq!(o.stdout.len(), 180 * 180 * 4);
    assert_eq!(o.stdout[(90 * 180 + 2) * 4 + 3], 0, "透明视频留的边是透明的");
    assert_eq!(o.stdout[(90 * 180 + 90) * 4 + 3], 255, "片子不透明");
    let _ = std::fs::remove_dir_all(&d);
}

fn with_tone(t: &Tools, d: &Path) -> Project {
    let wav = d.join("tone.wav");
    ff(t, &["-f", "lavfi", "-i", "sine=f=1000:r=48000:d=4", "-af", "volume=0.05", "-ac", "2", wav.to_str().unwrap()]);
    Project::from_json(&format!(
        r##"{{"version":1,"stage":{{"width":180,"height":320,"fps":{{"num":30,"den":1}}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
        {{"id":"r","start":0,"src_in":0,"src_out":4000000,"source":{{"type":"solid","color":"#ff0000"}}}}]}},
        {{"id":"a1","kind":"audio","clips":[{{"id":"s","start":0,"src_in":0,"src_out":4000000,"source":{{"type":"audio","path":"{}"}}}}]}}]}}"##,
        wav.display()
    ))
    .unwrap()
}

fn lufs(t: &Tools, f: &Path) -> f64 {
    let o = Command::new(&t.ffmpeg).args(["-hide_banner", "-nostats", "-i"]).arg(f).args(["-vn", "-af", "ebur128", "-f", "null", "-"]).output().unwrap();
    let e = String::from_utf8_lossy(&o.stderr);
    let tail = &e[e.rfind("Integrated loudness").expect("ebur128 没出结果")..];
    tail.split_once("I:").unwrap().1.trim_start().split_whitespace().next().unwrap().parse().unwrap()
}

#[test]
fn no_sound_and_loudness() {
    let t = Tools::locate(None).unwrap();
    let d = dir("loud");
    let p = with_tone(&t, &d);
    let Some(plain) = export(&p, &d, "plain.mp4", |_| {}) else { return };
    let before = lufs(&t, &plain);
    let f = export(&p, &d, "loud.mp4", |o| o.audio = Some(AudioSettings { loudness: Some(-14.0), ..AudioSettings::default() })).unwrap();
    let after = lufs(&t, &f);
    println!("响度：原样 {before:.1} LUFS → 统一到 -14：{after:.1}");
    assert!(before < -25.0, "原来偏小：{before}");
    assert!((after + 14.0).abs() < 1.0, "统一到 -14 LUFS：{after}");
    let f = export(&p, &d, "quiet.mp4", |o| o.audio = None).unwrap();
    assert_eq!(probe(&t, &f, "stream=codec_type", "a"), "", "不带声音：没有声音轨");
    assert_eq!(probe(&t, &f, "stream=codec_type", "v"), "video");
    let m4a = d.join("only.m4a");
    export_project_audio_with(&p, &d, AudioFormat::M4a, &m4a, Some(-16.0), &Reporter::silent()).unwrap();
    let only = lufs(&t, &m4a);
    assert!((only + 16.0).abs() < 1.0, "只导声音统一到 -16：{only}");
    let _ = std::fs::remove_dir_all(&d);
}

fn busy(t: &Tools, d: &Path) -> Project {
    let src = d.join("busy.mp4");
    ff(t, &["-f", "lavfi", "-i", "testsrc2=size=720x1280:rate=30,noise=alls=25:allf=t", "-t", "4", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-qp", "10", src.to_str().unwrap()]);
    Project::from_json(&format!(
        r#"{{"version":1,"stage":{{"width":720,"height":1280,"fps":{{"num":30,"den":1}}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
        {{"id":"v","start":0,"src_in":0,"src_out":4000000,"source":{{"type":"video","path":"{}"}}}}]}}]}}"#,
        src.display()
    ))
    .unwrap()
}

fn video_bps(t: &Tools, f: &Path) -> f64 {
    let bytes = std::fs::metadata(f).unwrap().len() as f64;
    let secs: f64 = probe(t, f, "format=duration", "v:0").parse().unwrap();
    bytes * 8.0 / secs
}

#[test]
fn master_custom_and_size_capped_bitrates() {
    let t = Tools::locate(None).unwrap();
    let d = dir("rate");
    let p = busy(&t, &d);
    let rate = |bitrate| move |o: &mut ExportOptions| {
        (o.bitrate, o.audio, o.encoder) = (bitrate, None, EncoderChoice::Software);
    };
    let mut video = ExportOptions::new(d.join("rate.mp4")).video_settings(&p);
    let target = video.bitrate_bps();
    for (level, factor) in [(Bitrate::Higher, 1.6), (Bitrate::Master, 2.8)] {
        video.bitrate = level;
        let kbps = (target as f64 * factor / 1000.0).round() as u64;
        assert!(video_args("h264_videotoolbox", &video).windows(2).any(|pair| pair[0] == "-b:v" && pair[1] == format!("{kbps}k")));
    }
    let Some(high) = export(&p, &d, "high.mp4", rate(Bitrate::Higher)) else { return };
    let master = export(&p, &d, "master.mp4", rate(Bitrate::Master)).unwrap();
    let (h, m) = (video_bps(&t, &high), video_bps(&t, &master));
    let rec = video_bps(&t, &export(&p, &d, "rec.mp4", rate(Bitrate::Recommended)).unwrap());
    println!("推荐 {:.2}、更高 {:.2}、母版 {:.2} Mbps", rec / 1e6, h / 1e6, m / 1e6);
    assert!(m > h * 1.3, "母版比更高明显大：{m} vs {h}");
    let c = export(&p, &d, "custom.mp4", rate(Bitrate::Custom(1500))).unwrap();
    let cb = video_bps(&t, &c);
    println!("指定 1.5 Mb/s：{:.2} Mbps", cb / 1e6);
    assert!(cb < rec, "指定的 1.5 Mb/s 比推荐档小：{cb} vs {rec}");
    let cap = export(&p, &d, "cap.mp4", |o| (o.bitrate, o.audio) = (Bitrate::Cap(1500), None)).unwrap();
    let size = std::fs::metadata(&cap).unwrap().len();
    println!("卡死 1.5 Mb/s：{size} 字节（{:.2} Mbps）", size as f64 * 8.0 / 4.0 / 1e6);
    assert!(size <= 1500 * 1000 / 8 * 4 * 105 / 100, "文件超了：{size}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn joined_ranges_play_in_the_order_given() {
    let t = Tools::locate(None).unwrap();
    let d = dir("ranges");
    let p = red_blue();
    let q = join_ranges(&p, &[(2_500_000, 3_000_000), (500_000, 1_000_000)]).unwrap();
    assert!(join_ranges(&p, &[(3, 1)]).is_err() && join_ranges(&p, &[]).is_err());
    assert!(join_ranges(&p, &vec![(0, 1); RANGES_MAX + 1]).is_err());
    let Some(f) = export(&q, &d, "joined.mp4", |_| {}) else { return };
    let secs: f64 = probe(&t, &f, "format=duration", "v:0").parse().unwrap();
    assert!((secs - 1.0).abs() < 0.07, "两段各 0.5 秒：{secs}");
    assert!(bluish(px(&rgb_at(&t, &f, 0.25), 90, 160)), "先放的是蓝那段");
    assert!(reddish(px(&rgb_at(&t, &f, 0.75), 90, 160)), "后放的是红那段");
    let mut cap = p.clone();
    cap.tracks.push(serde_json::from_value(serde_json::json!({ "id": "c", "kind": "caption", "clips": [
        { "id": "q1", "start": 0, "src_in": 0, "src_out": 1_000_000, "source": { "type": "cue", "text": "第一句" } },
        { "id": "q2", "start": 2_800_000, "src_in": 0, "src_out": 1_000_000, "source": { "type": "cue", "text": "第二句" } }
    ] })).unwrap());
    let cues = cues_in(&cap, &[(2_500_000, 3_000_000), (500_000, 1_000_000)]);
    assert_eq!(cues.iter().map(|c| (c.start, c.end, c.text.as_str())).collect::<Vec<_>>(), [(300_000, 500_000, "第二句"), (500_000, 1_000_000, "第一句")]);
    assert_eq!(transcript(&cues), "第二句\n第一句\n");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn stems_split_footage_voice_sfx_music() {
    let t = Tools::locate(None).unwrap();
    let d = dir("stems");
    std::fs::create_dir_all(d.join("lib/music")).unwrap();
    std::fs::create_dir_all(d.join("lib/sfx")).unwrap();
    let tone = |f: &str, hz: u32| ff(&t, &["-f", "lavfi", "-i", &format!("sine=f={hz}:r=48000:d=2"), "-ac", "2", d.join(f).to_str().unwrap()]);
    tone("voice.wav", 300);
    tone("lib/music/song.wav", 600);
    let p = Project::from_json(&format!(
        r##"{{"version":1,"stage":{{"width":180,"height":320,"fps":{{"num":30,"den":1}}}},"tracks":[{{"id":"t1","kind":"video","main":true,"clips":[
        {{"id":"r","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"solid","color":"#ff0000"}}}}]}},
        {{"id":"a1","kind":"audio","clips":[{{"id":"v","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"audio","path":"voice.wav"}}}}]}},
        {{"id":"a2","kind":"audio","clips":[{{"id":"m","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"audio","path":"{}"}}}}]}}]}}"##,
        d.join("lib/music/song.wav").display()
    ))
    .unwrap();
    let stems = audio_stems(&p);
    assert_eq!(stems.iter().map(|s| s.0).collect::<Vec<_>>(), ["人声", "配乐"], "没有声音的轨不出");
    for (name, q) in &stems {
        let out = d.join(format!("{name}.wav"));
        export_project_audio(q, &d, AudioFormat::Wav, &out, &Reporter::silent()).unwrap();
        let o = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-i"]).arg(&out).args(["-f", "f32le", "-ac", "1", "-"]).output().unwrap();
        let x: Vec<f32> = o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let crossings = x.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count() as f64 / (x.len() as f64 / 48000.0) / 2.0;
        let want = if *name == "人声" { 300.0 } else { 600.0 };
        assert!((crossings - want).abs() < 30.0, "{name}：量出 {crossings:.0} Hz，要 {want}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

fn moving(fps: u32) -> Project {
    Project::from_json(&format!(
        r##"{{"version":1,"stage":{{"width":320,"height":180,"fps":{{"num":{fps},"den":1}},"motion_blur":{{"samples":32,"shutter":0.5}}}},"tracks":[
        {{"id":"t1","kind":"video","main":true,"clips":[{{"id":"c1","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"solid","color":"#ffffff"}},
          "visual":{{"transform":{{"scale_x":0.125,"scale_y":0.2222222}}}},
          "keyframes":{{"x":[{{"at":0,"value":-300}},{{"at":2000000,"value":300}}]}}}}]}}]}}"##
    ))
    .unwrap()
}

fn smear(t: &Tools, f: &Path, at: f64) -> usize {
    let img = rgb_at(t, f, at);
    (0..img.0).filter(|&x| (40..=215).contains(&px(&img, x, img.1 / 2)[0])).count()
}

#[test]
fn motion_blur_follows_the_export_rate() {
    let t = Tools::locate(None).unwrap();
    let d = dir("blur");
    let p = moving(60);
    let Some(at60) = export(&p, &d, "60.mp4", |o| (o.fps, o.bitrate) = (Some(Fps::new(60, 1)), Bitrate::Custom(20_000))) else { return };
    let at30 = export(&p, &d, "30.mp4", |o| (o.fps, o.bitrate) = (Some(Fps::new(30, 1)), Bitrate::Custom(20_000))).unwrap();
    let (s60, s30) = (smear(&t, &at60, 1.0), smear(&t, &at30, 1.0));
    println!("影子（中间一行半亮的点）：按 60 帧导 {s60}，按 30 帧导 {s30}");
    assert!(s30 >= s60 + 3, "30 帧导的影子要比 60 帧的长（一帧挪得多一倍）：30 帧 {s30}，60 帧 {s60}");
    assert!((7..=16).contains(&s30), "30 帧：两条边各约 5 像素：{s30}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn first_frame_replaces_only_frame_zero() {
    let Ok(t) = Tools::locate(None) else { return };
    let d = dir("cover");
    let cover = d.join("cover.png");
    ff(&t, &["-f", "lavfi", "-i", "color=blue:s=180x320", "-frames:v", "1", cover.to_str().unwrap()]);
    let Some(out) = export(&red_blue(), &d, "video.mp4", |o| {
        o.first_frame = Some(cover);
        o.range = Some((300_000, 800_000));
        o.audio = None;
    }) else { return };
    assert_eq!(probe(&t, &out, "stream=nb_frames", "v:0"), "15");
    assert!(bluish(px(&rgb_at(&t, &out, 0.0), 90, 160)));
    assert!(reddish(px(&rgb_at(&t, &out, 0.04), 90, 160)));
    let _ = std::fs::remove_dir_all(&d);
}
