
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;
use yunxin_core::Project;
use yunxin_export::*;

fn main() {
    let t = Tools::locate(None).unwrap();
    let dir = PathBuf::from(std::env::args().nth(1).expect("给一个文件夹"));
    let keep = std::env::args().nth(2).as_deref() == Some("keep");
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("green.mp4");
    if !src.exists() {
        let ok = Command::new(&t.ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=c=0x00c000:s=1080x1920:r=30:d=20", "-f", "lavfi", "-i", "testsrc2=s=640x900:r=30:d=20,noise=alls=10:allf=t"])
            .args(["-f", "lavfi", "-i", "sine=f=440:r=48000:d=20", "-filter_complex", "[0][1]overlay=x='220+100*sin(t)':y=400[v]", "-map", "[v]", "-map", "2:a"])
            .args(["-c:v", "h264_videotoolbox", "-b:v", "16M", "-c:a", "aac", "-t", "20"])
            .arg(&src)
            .status()
            .unwrap();
        assert!(ok.success());
    }
    let p = Project::from_json(
        r#"{"version":1,"stage":{"width":1080,"height":1920,"fps":{"num":30,"den":1}},"tracks":[
            {"id":"t1","kind":"video","main":true,"clips":[{"id":"c1","start":0,"src_in":0,"src_out":20000000,"source":{"type":"video","path":"green.mp4","duration":20000000},
              "visual":{"effects":[{"name":"chroma_key","params":{"color_rgb":49152,"tolerance":0.5,"softness":0.3,"spill":0.8}}]}}]},
            {"id":"tx","kind":"text","clips":[{"id":"c2","start":0,"src_in":0,"src_out":20000000,"source":{"type":"text","text":"SpicaCut 透明视频","style":{"size":110}}}]}]}"#,
    )
    .unwrap();
    let cases: [(&str, Codec, Container, u32, &str); 7] = [
        ("普通 H.264 30 帧", Codec::H264, Container::Mp4, 30, "h264-30.mp4"),
        ("ProRes 4444 30 帧", Codec::ProRes4444, Container::Mov, 30, "prores-30.mov"),
        ("HEVC 带透明 30 帧", Codec::HevcAlpha, Container::Mov, 30, "hevc-alpha-30.mov"),
        ("VP9 带透明 30 帧", Codec::Vp9, Container::Webm, 30, "vp9-30.webm"),
        ("普通 H.264 120 帧", Codec::H264, Container::Mp4, 120, "h264-120.mp4"),
        ("普通 HEVC 120 帧", Codec::Hevc, Container::Mp4, 120, "hevc-120.mp4"),
        ("ProRes 4444 120 帧", Codec::ProRes4444, Container::Mov, 120, "prores-120.mov"),
    ];
    for (name, codec, container, fps, file) in cases {
        let out = dir.join(file);
        let _ = std::fs::remove_file(&out);
        let mut o = ExportOptions::new(&out);
        (o.codec, o.container, o.fps) = (codec, container, Some(Fps::new(fps, 1)));
        let s = Instant::now();
        export_project_full(&p, &dir, &o, &Reporter::silent()).unwrap_or_else(|e| panic!("{name}：{e}"));
        let el = s.elapsed().as_secs_f64();
        let mb = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0) as f64 / 1e6;
        println!("{name}：{el:.1} 秒（{:.0} 帧/秒），{mb:.0} MB", 20.0 * fps as f64 / el);
        if !keep {
            let _ = std::fs::remove_file(&out);
        }
    }
}
