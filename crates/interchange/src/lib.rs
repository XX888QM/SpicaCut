
mod fcpxml;
pub mod media;
mod otio;
mod plan;
mod xmeml;

pub use media::{Folder, MANIFEST};
pub use plan::Rate;

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use yunxin_core::{Error, ErrorCode, Project, Reporter, Result, Us};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Premiere,
    Fcpxml,
    Otio,
}

impl Format {
    pub fn parse(s: &str) -> Option<Format> {
        match s {
            "premiere" | "resolve" | "davinci" | "xml" => Some(Format::Premiere),
            "fcpxml" | "finalcut" | "fcp" => Some(Format::Fcpxml),
            "otio" => Some(Format::Otio),
            _ => None,
        }
    }
    pub fn ext(self) -> &'static str {
        match self {
            Format::Premiere => "xml",
            Format::Fcpxml => "fcpxml",
            Format::Otio => "otio",
        }
    }
    pub fn app(self) -> &'static str {
        match self {
            Format::Premiere => "Premiere / 达芬奇",
            Format::Fcpxml => "Final Cut Pro",
            Format::Otio => "OpenTimelineIO",
        }
    }
    pub fn how_to_open(self) -> &'static str {
        match self {
            Format::Premiere => "Premiere Pro：文件 › 导入，选这个 .xml；达芬奇：文件 › 导入 › 时间线，选这个 .xml。素材找不到时在那边“重新链接”",
            Format::Fcpxml => "Final Cut Pro：文件 › 导入 › XML，选这个 .fcpxml。素材找不到时在那边“重新链接文件”",
            Format::Otio => "Kdenlive（25.04 以上）：文件 › 导入 › OpenTimelineIO，选这个 .otio；别的软件要装 OpenTimelineIO 插件",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub file: PathBuf,
    pub subtitles: Option<PathBuf>,
    pub left_out: Vec<String>,
    pub changed: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct Extras {
    pub render: bool,
    pub collect: bool,
    pub font_dirs: Vec<PathBuf>,
    pub fps: Option<yunxin_core::Fps>,
    pub stems: bool,
    pub timelines: bool,
    pub png: bool,
    pub masks_ok: bool,
}

pub fn media_dir(out: &Path) -> PathBuf {
    let stem = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    out.with_file_name(format!("{stem} 素材"))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Built {
    pub doc: String,
    pub srt: Option<String>,
    pub left_out: Vec<String>,
    pub changed: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub size: Option<(u32, u32)>,
    pub duration: Option<Us>,
    pub audio: Option<(u32, u32)>,
    pub fps: Option<f64>,
    pub alpha: bool,
}

pub fn export_premiere_xml(project: &Project, project_dir: &Path, out: &Path, ffmpeg_dir: Option<&Path>) -> Result<Report> {
    export(Format::Premiere, project, project_dir, out, ffmpeg_dir)
}

pub fn export_fcpxml(project: &Project, project_dir: &Path, out: &Path, ffmpeg_dir: Option<&Path>) -> Result<Report> {
    export(Format::Fcpxml, project, project_dir, out, ffmpeg_dir)
}

pub fn export_otio(project: &Project, project_dir: &Path, out: &Path, ffmpeg_dir: Option<&Path>) -> Result<Report> {
    export(Format::Otio, project, project_dir, out, ffmpeg_dir)
}

pub fn export(format: Format, project: &Project, project_dir: &Path, out: &Path, ffmpeg_dir: Option<&Path>) -> Result<Report> {
    export_with(format, project, project_dir, out, ffmpeg_dir, &Extras::default(), &Reporter::silent())
}

pub fn export_with(format: Format, project: &Project, project_dir: &Path, out: &Path, ffmpeg_dir: Option<&Path>, extras: &Extras, r: &Reporter) -> Result<Report> {
    let io = |what: &str, p: &Path, e: std::io::Error| Error::new(ErrorCode::Io, format!("{what}失败：{}（{e}）", p.display()));
    let out = std::path::absolute(out).map_err(|e| io("找导出位置", out, e))?;
    let project_dir = std::path::absolute(project_dir).map_err(|e| io("找草稿文件夹", project_dir, e))?;
    if !out.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(format.ext())) {
        return Err(Error::invalid(format!("{} 工程的文件名要以 .{} 结尾：{}", format.app(), format.ext(), out.display())));
    }
    r.check()?;
    if extras.timelines && format == Format::Otio {
        return Err(Error::invalid("OpenTimelineIO 只导当前时间线"));
    }
    if let Some(fps) = extras.fps {
        if fps.num == 0 || fps.den == 0 || !(1.0..=120.0).contains(&fps.as_f64()) {
            return Err(Error::invalid("工程帧率要在 1–120 之间"));
        }
    }
    let taken = |p: &Path| Error::invalid(format!("{} 已经有了，换个名字再导，免得把原来的盖掉", p.display()));
    if out.exists() {
        return Err(taken(&out));
    }
    let media = (extras.render || extras.collect || extras.stems).then(|| media_dir(&out));
    if let Some(m) = media.as_ref().filter(|m| !media::usable(m)) {
        return Err(Error::invalid(format!("「{}」已经有了，里面的东西不是SpicaCut放的，不碰它：换个工程名再导，或者把它挪走", m.display())));
    }

    let tools = yunxin_media::Tools::locate(ffmpeg_dir).ok();
    let mut facts = |p: &Path| probe(tools.as_ref(), p);
    let several = extras.timelines && project.timelines.len() > 1;
    let count = if several { project.timelines.len() } else { 1 };
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| io("建文件夹", dir, e))?;
    }
    let mut folder = media.as_deref().map(Folder::open).transpose()?;
    let mut written = Vec::new();
    let mut report = Report { file: out.clone(), media: media.clone(), ..Default::default() };
    let made = (|| -> Result<()> {
        let mut plans = Vec::with_capacity(count);
        for i in 0..count {
            r.check()?;
            let mut p = if several {
                let t = &project.timelines[i];
                let mut line = project.timeline_project(&t.id)?;
                line.name.clone_from(&t.name);
                std::borrow::Cow::Owned(line)
            } else {
                std::borrow::Cow::Borrowed(project)
            };
            if let Some(fps) = extras.fps {
                p.to_mut().stage.fps = fps;
            }
            let (mut plan, mut notes) = plan::plan(&p, &project_dir, &mut facts, media.as_deref().filter(|_| extras.render), extras.stems);
            if format == Format::Otio {
                plan.base = media.as_ref().and(out.parent().map(Path::to_path_buf));
            }
            if let Some(f) = folder.as_mut() {
                if extras.collect {
                    collect(&mut plan, f, r)?;
                }
                if !plan.overlays.is_empty() {
                    let targets = plan.overlays.iter().map(|o| f.place_drawn(o.clip.as_str(), &o.path)).collect::<Result<Vec<_>>>()?;
                    render(&p, &project_dir, &plan, &targets, extras, r)?;
                }
                if extras.stems {
                    let stems = f.mix_stems(&p, &project_dir, several.then_some(i + 1), r)?;
                    if !stems.is_empty() {
                        notes.change("声音按轨混好了，每轨一条，不能再单独调每段声音", "");
                    }
                    plan.add_stems(stems);
                }
            }
            if several {
                plan.number(i + 1);
            }
            let b = describe(format, &p, &plan, notes);
            let tag = |line: String| if several { format!("「{}」{line}", plan.name) } else { line };
            report.left_out.extend(b.left_out.into_iter().map(tag));
            report.changed.extend(b.changed.into_iter().map(tag));
            if let Some(srt) = b.srt {
                let path = if several {
                    let stem = out.file_stem().unwrap_or_default().to_string_lossy();
                    let name = plan.name.replace(['/', '\\', ':', '\0'], "-");
                    out.with_file_name(format!("{stem} - {} {name}.srt", i + 1))
                } else {
                    out.with_extension("srt")
                };
                if path.exists() {
                    if !std::fs::read_to_string(&path).is_ok_and(|old| old == srt) {
                        return Err(Error::invalid(format!("{} 已经有了、跟这次的字幕不一样，换个名字再导，免得把原来的盖掉", path.display())));
                    }
                } else {
                    write_new(&path, &srt)?;
                    written.push(path.clone());
                }
                if several {
                    report.changed.push(format!("「{}」的字幕另存为 {}", plan.name, file_name(&path)));
                }
                report.subtitles.get_or_insert(path);
            }
            plans.push(plan);
        }
        if tools.is_none() {
            report.changed.insert(0, "没找到 ffprobe，素材的宽高、长度、帧率没读到：那边画面的位置大小可能不对".into());
        }
        if let Some(f) = folder.as_ref().filter(|_| extras.collect) {
            report.changed.push(format!(
                "素材（{} 个）在旁边的「{}」文件夹里（这次新拷 {} 个，上次拷好、没变的直接用 {} 个），工程指着那里：原来的素材挪了也打得开，搬工程要连这个文件夹一起搬",
                f.copied + f.reused, file_name(&f.dir), f.copied, f.reused
            ));
        }
        if several {
            report.changed.push(format!("{count} 条时间线都在同一个工程里"));
        }
        let doc = document(format, &plans, &project.name);
        r.check()?;
        write_new(&out, &doc)?;
        written.push(out.clone());
        if let Some(f) = folder.take() {
            f.commit()?;
        }
        Ok(())
    })();
    if let Err(e) = made {
        for path in written {
            let _ = std::fs::remove_file(path);
        }
        if let Some(f) = folder {
            f.abort();
        }
        return Err(e);
    }
    Ok(report)
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn collect(plan: &mut plan::Plan, into: &mut media::Folder, r: &Reporter) -> Result<()> {
    let drawn: Vec<PathBuf> = plan.overlays.iter().map(|o| o.path.clone()).collect();
    for f in plan.files.iter_mut().filter(|f| !drawn.contains(&f.path)) {
        r.check()?;
        if let Some(at) = into.place_copy(&f.path)? {
            f.path = at;
        }
    }
    Ok(())
}

fn render(project: &Project, project_dir: &Path, plan: &plan::Plan, targets: &[PathBuf], extras: &Extras, r: &Reporter) -> Result<()> {
    let fps = yunxin_core::Fps::new(plan.rate.num() as u32, plan.rate.den() as u32);
    let items: Vec<Drawn> = plan
        .overlays
        .iter()
        .zip(targets)
        .map(|(o, target)| Drawn { track: o.track, clip: o.clip.clone(), start: fps.time_of(o.start), end: fps.time_of(o.end), target: target.clone() })
        .collect();
    let codec = if extras.png { yunxin_export::Codec::Png } else { yunxin_export::Codec::ProRes4444 };
    draw_layers(project, project_dir, &items, fps, codec, &extras.font_dirs, r)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub track: usize,
    pub clip: yunxin_core::Id,
    pub start: Us,
    pub end: Us,
    pub target: PathBuf,
}

pub fn draw_layers(project: &Project, project_dir: &Path, items: &[Drawn], fps: yunxin_core::Fps, codec: yunxin_export::Codec, font_dirs: &[PathBuf], r: &Reporter) -> Result<()> {
    let frames = |o: &Drawn| fps.frame_of(o.end) - fps.frame_of(o.start);
    let total: i64 = items.iter().map(frames).sum();
    let mut done = 0;
    for o in items {
        r.check()?;
        let mut sub = project.clone();
        sub.timelines.clear();
        let ids: Vec<&yunxin_core::Id> = items.iter().filter(|x| x.track == o.track).map(|x| &x.clip).collect();
        let mut t = sub.tracks[o.track].clone();
        t.hidden = false;
        t.clips.retain(|c| ids.contains(&&c.id));
        t.clips.iter_mut().for_each(|c| c.disabled = false);
        let caption = t.kind == yunxin_core::TrackKind::Caption;
        sub.tracks = vec![t];
        if caption {
            let len = yunxin_core::Clip { id: yunxin_core::Id("length".into()), source: yunxin_core::Source::Solid { color: yunxin_core::Color([0, 0, 0, 0]) }, start: 0, src_in: 0, src_out: o.end, ..Default::default() };
            sub.tracks.push(yunxin_core::Track { id: yunxin_core::Id("length".into()), kind: yunxin_core::TrackKind::Video, hidden: true, clips: vec![len], ..Default::default() });
        }
        let target = &o.target;
        let mut e = yunxin_export::ExportOptions::new(target);
        (e.codec, e.container, e.audio, e.fps) = (codec, yunxin_export::Container::Mov, None, Some(fps));
        e.range = Some((o.start, o.end));
        e.font_dirs = font_dirs.to_vec();
        let before = done;
        let (outer, total) = (r.clone(), total.max(1) as u64);
        let inner = Reporter::new(move |p| outer.report("画接不住的层", before + p.done.min(p.total), total, &p.message));
        let watch = (r.clone(), inner.clone());
        let stop = std::sync::atomic::AtomicBool::new(false);
        let res = std::thread::scope(|s| {
            s.spawn(|| {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    if watch.0.is_cancelled() {
                        watch.1.cancel();
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            });
            let res = yunxin_export::export_project(&sub, project_dir, &e, &inner);
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            res
        });
        res.map_err(|err| match err {
            yunxin_export::ExportError::Cancelled => Error::new(ErrorCode::Cancelled, "已停止"),
            err => Error::new(ErrorCode::Io, format!("「{}」没画出来：{err}", target.display())),
        })?;
        done += frames(o) as u64;
    }
    r.report("画接不住的层", done, total.max(1) as u64, "");
    Ok(())
}

pub fn free_path(dir: &Path, stem: &str, format: Format) -> PathBuf {
    let stem: String = stem.trim().chars().map(|c| if matches!(c, '/' | '\\' | ':' | '\0') { '-' } else { c }).collect();
    let stem = if stem.is_empty() { "SpicaCut".to_string() } else { stem };
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{stem}.{}", format.ext()) } else { format!("{stem} ({n}).{}", format.ext()) }))
        .find(|p| !p.exists() && media::usable(&media_dir(p)) && (format == Format::Fcpxml || !p.with_extension("srt").exists()))
        .unwrap_or_default()
}

pub fn build(format: Format, project: &Project, project_dir: &Path, facts: &mut dyn FnMut(&Path) -> Option<Facts>) -> Built {
    let (plan, notes) = plan::plan(project, project_dir, facts, None, false);
    let mut built = describe(format, project, &plan, notes);
    built.doc = document(format, &[plan], &project.name);
    built
}

fn describe(format: Format, project: &Project, plan: &plan::Plan, mut notes: Notes) -> Built {
    let n = project.markers.len();
    if n > 0 && format != Format::Otio {
        notes.lose(format!("时间线上的标记（{n} 个）"), "");
    }
    let mut srt = None;
    if !plan.cues.is_empty() {
        if format == Format::Fcpxml {
            notes.change("字幕：用的是 Final Cut 自己的基本字幕条，样式是默认的白字黑边，要在那边改", "");
        } else {
            notes.change("字幕（工程里没有地方放）：另存成了旁边同名的 .srt，在那边导入字幕文件就行", "");
            srt = Some(srt_text(plan));
        }
    }
    for t in &plan.texts {
        if format == Format::Fcpxml {
            notes.change("文字：用的是 Final Cut 的基本字幕条（字、位置、大小带过去了），字体、颜色、描边、花字、动画要在那边改", &t.at);
        } else {
            notes.lose("文字（标题、花字），要在那边重新加", &t.at);
        }
    }
    let clips = || plan.video.iter().chain(&plan.audio).flat_map(|t| &t.clips);
    if format == Format::Otio {
        if plan.video.iter().flat_map(|t| &t.clips).any(|c| c.motion.is_some()) {
            notes.change("画面的位置、大小：OTIO 里没有这一项，记在 metadata 里，Kdenlive 按素材原样摆", "");
        }
        if clips().any(|c| c.speed.is_some()) {
            notes.change("变速：写成了 OTIO 的变速，但 Kdenlive 现在不认，那边按原速放，要自己再设", "");
        }
        if plan.audio.iter().flat_map(|t| &t.clips).any(|c| c.gain.is_some() || !c.levels.is_empty()) {
            notes.change("音量、淡入淡出：OTIO 里没有这一项，记在 metadata 里，那边是原音量", "");
        }
    }
    let (left_out, changed) = notes.into_lines();
    Built { doc: String::new(), srt, left_out, changed }
}

fn document(format: Format, plans: &[plan::Plan], title: &str) -> String {
    let name = if plans.len() > 1 { title } else { &plans[0].name };
    match format {
        Format::Premiere => xmeml::document(plans, name),
        Format::Fcpxml => fcpxml::document(plans, name),
        Format::Otio => format!("{}\n", serde_json::to_string_pretty(&otio::document(&plans[0])).unwrap_or_default()),
    }
}

fn srt_text(plan: &plan::Plan) -> String {
    let stamp = |us: Us| {
        let ms = (us.max(0) + 500) / 1000;
        format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
    };
    let mut out = String::new();
    for (i, c) in plan.cues.iter().enumerate() {
        out += &format!("{}\n{} --> {}\n{}\n\n", i + 1, stamp(c.start_us), stamp(c.end_us), c.text.trim());
    }
    out
}

fn write_new(p: &Path, body: &str) -> Result<()> {
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(p).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            Error::invalid(format!("{} 已经有了，换个名字再导，免得把原来的盖掉", p.display()))
        } else {
            Error::new(ErrorCode::Io, format!("写不了 {}（{e}）", p.display()))
        }
    })?;
    if let Err(e) = f.write_all(body.as_bytes()).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = std::fs::remove_file(p);
        return Err(Error::new(ErrorCode::Io, format!("写 {} 失败（{e}）", p.display())));
    }
    Ok(())
}

fn probe(tools: Option<&yunxin_media::Tools>, path: &Path) -> Option<Facts> {
    let info = yunxin_media::probe(tools?, path).ok()?;
    let v = info.video.as_ref();
    Some(Facts {
        size: v.map(|v| v.display_size()),
        duration: (info.duration > 0.0).then(|| yunxin_core::secs(info.duration)),
        audio: info.audio.as_ref().map(|a| (a.channels.max(1), if a.sample_rate > 0 { a.sample_rate } else { 48_000 })),
        fps: v.map(|v| v.fps).filter(|f| *f > 0.0 && *f < 500.0),
        alpha: v.is_some_and(|v| ["yuva", "rgba", "bgra", "argb", "abgr", "gbrap", "ya"].iter().any(|p| v.pix_fmt.starts_with(p))),
    })
}

#[derive(Default)]
pub(crate) struct Notes {
    lost: Vec<(String, Vec<String>)>,
    changed: Vec<(String, Vec<String>)>,
}

impl Notes {
    pub(crate) fn lose(&mut self, what: impl Into<String>, at: &str) {
        add(&mut self.lost, what.into(), at)
    }
    pub(crate) fn change(&mut self, what: impl Into<String>, at: &str) {
        add(&mut self.changed, what.into(), at)
    }
    fn into_lines(self) -> (Vec<String>, Vec<String>) {
        (lines(self.lost), lines(self.changed))
    }
}

fn add(list: &mut Vec<(String, Vec<String>)>, what: String, at: &str) {
    let i = match list.iter().position(|(w, _)| *w == what) {
        Some(i) => i,
        None => {
            list.push((what, Vec::new()));
            list.len() - 1
        }
    };
    if !at.is_empty() && !list[i].1.iter().any(|a| a == at) {
        list[i].1.push(at.to_string());
    }
}

fn lines(list: Vec<(String, Vec<String>)>) -> Vec<String> {
    list.into_iter()
        .map(|(what, at)| match at.len() {
            0 => what,
            1..=5 => format!("{what}：{}", at.join("、")),
            n => format!("{what}：{} 等 {n} 处", at[..5].join("、")),
        })
        .collect()
}


pub(crate) fn xml_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            c => o.push(c),
        }
    }
    o
}

pub(crate) fn file_url(path: &Path) -> String {
    let mut o = String::from("file://");
    for b in path.to_string_lossy().bytes() {
        if b.is_ascii_graphic() && !br##""#%<>?[\]^`{|}~"##.contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

pub(crate) fn num(n: f64) -> String {
    format!("{}", plan::round6(n))
}
