
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;
use yunxin_core::Project;
use yunxin_export::{export, ExportJob, ExportOptions, FrameProducer, MediaSources, PixelFormat, ProjectAudio, Reporter, Tools};
use yunxin_render as gfx;
use yunxin_render_text::FontLib;
use yunxin_templates::gpu::TemplateSources;

#[path = "../../test_media.rs"]
mod test_media;

fn fonts() -> FontLib {
    let mut f = FontLib::new();
    f.load_system();
    for dir in std::env::var_os("YUNXIN_FONTS").as_deref().into_iter().flat_map(std::env::split_paths).filter(|p| !p.as_os_str().is_empty()) {
        f.load_dir(dir, true);
    }
    f
}

struct Frames {
    project: Arc<Project>,
    fps: u32,
    out: (u32, u32),
    renderer: gfx::ProjectRenderer,
    sources: TemplateSources<MediaSources>,
}

impl FrameProducer for Frames {
    fn format(&self) -> PixelFormat {
        PixelFormat::Nv12
    }
    fn frame(&mut self, index: u64, out: &mut [u8]) -> std::io::Result<()> {
        let t = (index as i128 * 1_000_000 / self.fps as i128) as i64;
        self.renderer.render_at(&self.project, t, self.out, &mut self.sources).map_err(|e| std::io::Error::other(e.0))?;
        self.sources.inner.end_frame();
        if let Some(e) = self.sources.error.take().or_else(|| self.sources.inner.error.take()) {
            return Err(std::io::Error::other(format!("第 {index} 帧：{e}")));
        }
        let nv12 = self.renderer.compositor().read_nv12().map_err(|e| std::io::Error::other(e.0))?;
        out.copy_from_slice(&nv12);
        Ok(())
    }
}

fn ffmpeg(args: &[&str]) {
    let ok = Command::new("ffmpeg").args(["-y", "-v", "error"]).args(args).status().map(|s| s.success()).unwrap_or(false);
    assert!(ok, "ffmpeg 失败：{args:?}");
}

struct Case {
    name: &'static str,
    template: String,
    params: serde_json::Value,
    files: Vec<(PathBuf, String)>,
    music_from: Option<f64>,
    secs: f64,
    old: Option<PathBuf>,
    checks: Vec<f64>,
}

fn shelf_case(id: &'static str, video: Option<&str>) -> Case {
    let t = yunxin_templates::templates().into_iter().find(|t| t.id == id).unwrap();
    let mut files = Vec::new();
    let mut media = Vec::new();
    for (i, p) in t.samples.iter().enumerate() {
        let name = format!("assets/{i}-{p}.jpg");
        files.push((test_media::photo(i), name.clone()));
        media.push(serde_json::json!({ "path": name }));
    }
    let mut secs = t.beats * t.music.beat;
    if let Some(v) = video {
        media = vec![serde_json::json!({ "path": v, "video": true, "secs": 20.0 })];
        secs = 20.0;
    }
    let cover = t.cover * t.music.beat * secs / (t.beats * t.music.beat);
    Case {
        name: id,
        template: id.to_string(),
        params: serde_json::json!({ "fill": { "media": media } }),
        files,
        music_from: Some(t.music.from),
        secs,
        old: Some(test_media::reference(id, false)),
        checks: vec![cover, secs * 0.25, secs * 0.5, secs * 0.75],
    }
}

fn main() {
    let out_dir = PathBuf::from(std::env::args().nth(1).expect("要给输出文件夹"));
    std::fs::create_dir_all(&out_dir).unwrap();
    let tools = Tools::locate(None).expect("要有 ffmpeg");
    let gpu = gfx::Gpu::new().expect("要有显卡");

    let mut cases = if std::env::var("YX_ONLY").is_ok() { vec![] } else { vec![shelf_case("road", None), shelf_case("spring", None), shelf_case("talk", Some("assets/talk.mp4"))] };
    let photos: Vec<serde_json::Value> = ["car_front", "car_side", "car_key"].iter().map(|p| serde_json::json!({ "path": format!("assets/{p}.jpg"), "video": false, "secs": 0.0, "width": 240, "height": 426 })).collect();
    let input = serde_json::json!({ "texts": { "name": "汉兰达 2026 款", "slogan": "七座大空间", "price": "268", "note": "押金可免", "brand": "星河租车", "phone": "138 0000 0000" }, "photos": photos, "points": ["七座大空间|一家人坐得下", "省油|百公里六个油", "手续全|随时看车"] });
    let made = yunxin_templates::make::make("car", "blue", &serde_json::from_value(input.clone()).unwrap()).expect("车辆介绍排不出来");
    let secs = made.template.beats * made.template.music.beat;
    cases.push(Case {
        name: "make-car",
        template: "make:car".into(),
        params: serde_json::json!({ "make": { "set": "car", "theme": "blue", "input": input } }),
        files: ["car_front", "car_side", "car_key"].iter().enumerate().map(|(i, p)| (test_media::photo(i), format!("assets/{p}.jpg"))).collect(),
        music_from: None,
        secs,
        old: None,
        checks: vec![1.5, secs * 0.4, secs * 0.6, secs - 1.0],
    });

    let mut report = String::new();
    for c in &cases {
        let dir = out_dir.join(c.name);
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        for (from, to) in &c.files {
            std::fs::copy(from, dir.join(to)).unwrap();
        }
        if c.name == "talk" && !dir.join("assets/talk.mp4").exists() {
            let jpg = test_media::photo(3);
            ffmpeg(&["-loop", "1", "-i", jpg.to_str().unwrap(), "-t", "20", "-vf", "scale=2160:-2,zoompan=z=1.06+0.05*sin(on/60):x=iw/2-iw/zoom/2:y=ih/3-ih/zoom/3:d=1:s=720x1280:fps=30", "-pix_fmt", "yuv420p", dir.join("assets/talk.mp4").to_str().unwrap()]);
        }
        let us = (c.secs * 1e6).round() as i64;
        let mut tracks = vec![serde_json::json!({ "id": "t1", "kind": "video", "main": true, "clips": [{ "id": "c1", "start": 0, "src_in": 0, "src_out": us,
            "source": { "type": "template", "template": c.template, "params": c.params, "duration": us } }] })];
        if let Some(from) = c.music_from {
            test_media::tone(&tools.ffmpeg, &dir.join("music.m4a"), from + c.secs);
            let f = (from * 1e6) as i64;
            tracks.push(serde_json::json!({ "id": "t2", "kind": "audio", "clips": [{ "id": "c2", "start": 0, "src_in": f, "src_out": f + us, "source": { "type": "audio", "path": "music.m4a" } }] }));
        }
        let project: Project = Project::from_json(&serde_json::json!({ "version": 1, "stage": { "width": 1080, "height": 1920, "fps": { "num": 30, "den": 1 } }, "tracks": tracks }).to_string()).unwrap_or_else(|e| panic!("草稿不对：{e}"));
        let out = dir.join("out.mp4");
        let video = ExportOptions::new(&out).video_settings(&project);
        let job = ExportJob { out: out.clone(), video: video.clone(), frames: (c.secs * video.fps.as_f64()).round() as u64, audio: Some(Default::default()), key: format!("a16-{}", c.name), workers: 0 };
        let shared = Arc::new(project);
        let dir2 = dir.clone();
        let make = || -> std::io::Result<Box<dyn FrameProducer>> {
            let o = (video.width, video.height);
            let media = MediaSources::new(&tools, &dir2, o);
            Ok(Box::new(Frames { project: shared.clone(), fps: video.fps.num, out: o, renderer: gfx::ProjectRenderer::new(&gpu, fonts()), sources: TemplateSources::new(media, &gpu, fonts(), &dir2, o) }))
        };
        let mut audio = ProjectAudio::new(&tools, shared.clone(), &dir);
        let _ = std::fs::remove_file(&out);
        let t0 = Instant::now();
        let sum = export(&tools, &job, &make, Some(&mut audio), &Reporter::silent()).unwrap_or_else(|e| panic!("{} 导出失败：{e}", c.name));
        let el = t0.elapsed().as_secs_f64();
        let line = format!("{}：{} 帧 {}×{}，{:.1} 秒，{:.1} fps（{} 个线程，编码器 {}）", c.name, job.frames, video.width, video.height, el, job.frames as f64 / el, sum.workers, sum.encoder);
        println!("{line}");
        report += &line;
        report.push('\n');
        let mut tiles = Vec::new();
        for (i, at) in c.checks.iter().enumerate() {
            let at = at.clamp(0.0, c.secs - 0.05);
            let new = dir.join(format!("new-{i}.png"));
            ffmpeg(&["-ss", &format!("{at:.3}"), "-i", out.to_str().unwrap(), "-frames:v", "1", "-vf", "scale=360:640", new.to_str().unwrap()]);
            if let Some(old) = &c.old {
                let o = dir.join(format!("old-{i}.png"));
                ffmpeg(&["-ss", &format!("{at:.3}"), "-i", old.to_str().unwrap(), "-frames:v", "1", "-vf", "scale=360:640", o.to_str().unwrap()]);
                tiles.push(o);
            }
            tiles.push(new);
        }
        let n = tiles.len();
        let mut args: Vec<String> = Vec::new();
        for t in &tiles {
            args.push("-i".into());
            args.push(t.to_string_lossy().into_owned());
        }
        args.push("-filter_complex".into());
        args.push(format!("hstack=inputs={n}"));
        args.push(out_dir.join(format!("对照-{}.png", c.name)).to_string_lossy().into_owned());
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        ffmpeg(&refs);
    }
    std::fs::write(out_dir.join("帧率.txt"), report).unwrap();
}
