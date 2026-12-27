use crate::error::{CmdError, Res};
use crate::media::{expand_folder_checked, is_media, MediaItem};
use crate::projects::{ProjectInfo, PROJECT_FILE};
use crate::App;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use crate::media::visible_path;
use yunxin_ai::tts::{self, SayTts, Speech, Tts, VoiceRequest};
use yunxin_core::{self as core, secs, to_secs, Clip, Id, Op, Source, TrackKind, Us, SECOND};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum BatchTemplate {
    Car,
    Shop,
    Product,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BatchSpec {
    name: String,
    paths: Vec<String>,
    seconds: u32,
    template: BatchTemplate,
    #[serde(default)]
    keep_frame: bool,
    shop: String,
    contact: String,
    music: String,
    script: String,
    voice: bool,
    voice_id: String,
    #[serde(default)]
    logo: String,
    #[serde(default)]
    intro: String,
    #[serde(default)]
    outro: String,
    #[serde(default)]
    font: String,
    #[serde(default)]
    color: String,
    #[serde(default)]
    subtitle_style: String,
}

fn media_file(path: &Path, audio: bool) -> Option<PathBuf> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let sound = matches!(ext.as_str(), "mp3" | "wav" | "m4a" | "aac" | "flac" | "ogg" | "aif" | "aiff" | "caf" | "opus" | "oga" | "weba" | "qta");
    if !is_media(path) || sound != audio { return None; }
    visible_path(path).filter(|real| real.is_file())
}

pub(crate) fn folder(path: &str) -> Res<Vec<String>> {
    let dir = Path::new(path);
    let root = visible_path(dir).filter(|real| real.is_dir() && real.parent().is_some())
        .ok_or_else(|| CmdError::invalid("请选择可读取的本地文件夹，不能选择隐藏目录或符号链接"))?;
    let (files, warning, truncated) = expand_folder_checked(dir);
    if truncated {
        return Err(CmdError::invalid("目录层级过深或素材过多，未导入这批画面。请拆分文件夹或分批导入，避免与表格错配"));
    }
    let selected: Vec<_> = files.into_iter()
        .filter(|file| media_file(file, false).is_some_and(|real| real.starts_with(&root)))
        .filter_map(|file| file.into_os_string().into_string().ok()).collect();
    if selected.is_empty() {
        return Err(CmdError::invalid(warning.unwrap_or_else(|| "这个文件夹里没有可用的照片或视频".into())));
    }
    Ok(selected)
}

impl BatchSpec {
    fn brand_applied(&self) -> bool {
        [&self.logo, &self.intro, &self.outro, &self.font, &self.color, &self.subtitle_style]
            .iter().any(|v| !v.is_empty())
    }

    fn validate(&self) -> Res<()> {
        if self.name.trim().is_empty() || self.name.chars().any(char::is_control) || self.name.chars().count() > 80
            || self.shop.chars().count() > 64 || self.contact.chars().count() > 80
            || !(10..=120).contains(&self.seconds) || self.script.chars().count() > 600
            || !(1..=tts::MAX_SENTENCES).contains(&tts::sentences(&self.script).len())
            || self.voice_id.len() > 256 || (!self.voice_id.is_empty() && !self.voice_id.starts_with("say:"))
        {
            return Err(CmdError::invalid("请检查标题、门店、时长和话术，配音只支持本机声音"));
        }
        if !(1..=100).contains(&self.paths.len()) {
            return Err(CmdError::invalid("每组请选择 1–100 个画面素材"));
        }
        if [&self.intro, &self.outro].iter().any(|s| s.chars().count() > 80 || s.chars().any(char::is_control))
            || self.font.chars().count() > 160 || self.font.contains(['/', '\\', ':']) || self.font.chars().any(char::is_control)
            || (!self.color.is_empty() && (self.color.len() != 7 || core::Color::parse(&self.color).is_none()))
            || (!self.subtitle_style.is_empty() && yunxin_render_text::presets::caption_look(&self.subtitle_style).is_none()) {
            return Err(CmdError::invalid("请检查品牌片头、片尾、字体、文字颜色和字幕样式"));
        }
        self.validate_paths()
    }

    fn validate_paths(&self) -> Res<()> {
        if !self.logo.is_empty() {
            let logo = Path::new(&self.logo);
            let ext = logo.extension().and_then(|x| x.to_str()).unwrap_or_default().to_ascii_lowercase();
            if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "heic" | "bmp" | "tiff" | "avif")
                || media_file(logo, false).is_none() {
                return Err(CmdError::invalid("请检查品牌标志的本地图片，或取消套用品牌"));
            }
        }
        if self.paths.iter().any(|file| media_file(Path::new(file), false).is_none())
            || (!self.music.is_empty() && media_file(Path::new(&self.music), true).is_none()) {
            return Err(CmdError::invalid("请重新选择本地照片、视频或音频，不能使用隐藏文件、符号链接或上级目录路径"));
        }
        Ok(())
    }

    fn files(&self, app: &App) -> Res<Vec<String>> {
        self.validate()?;
        if !self.font.is_empty() && !crate::fonts::list(&crate::models::font_dir(app.models.store())).iter().any(|f| f.family == self.font) {
            return Err(CmdError::invalid("本机没有所选字体，请在品牌库更换字体或取消套用品牌"));
        }
        let mut files = self.paths.clone();
        if !self.logo.is_empty() { files.push(self.logo.clone()); }
        if !self.music.is_empty() { files.push(self.music.clone()); }
        Ok(files)
    }
}

pub(crate) fn preview(app: &App, spec: &BatchSpec) -> Res<String> {
    use base64::Engine as _;
    let files = spec.files(app)?;
    let pv = app.preview.get().ok_or_else(|| CmdError::not_ready("预览还没准备好"))?;
    let items = files.iter().map(|path| app.media.probe(Path::new(path))).collect::<Res<Vec<_>>>()?;
    let mut project = compose(spec, &items, None, &[crate::models::font_dir(app.models.store())])?;
    project.cover = Some(core::Cover { at: Some(SECOND / 2), ..Default::default() });
    let file = tempfile::Builder::new().suffix(".png").tempfile_in(&app.dirs.cache)?;
    pv.cover(&project, &app.dirs.cache, file.path()).map_err(|e| CmdError::new("preview", e))?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(std::fs::read(file.path())?)))
}

pub(crate) fn create(app: &App, spec: &BatchSpec) -> Res<ProjectInfo> {
    let files = spec.files(app)?;
    let speech = if spec.voice {
        let tts = SayTts::new();
        let cancel = yunxin_ai::CancellationToken::new();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let voice = spec.voice_id.strip_prefix("say:").unwrap_or_default();
        let voices = rt.block_on(tts.voices(&cancel)).map_err(|e| CmdError::not_ready(e.message))?;
        if voices.is_empty() || (!voice.is_empty() && !voices.iter().any(|v| v.id == voice)) {
            return Err(CmdError::not_ready("找不到所选中文声音，请改用默认声音或在系统设置中安装中文声音"));
        }
        let req = VoiceRequest { text: spec.script.clone(), voice: voice.to_owned(), ..Default::default() };
        let result = rt.block_on(tts.speak(&req, &|_| {}, &cancel)).map_err(|e| CmdError::not_ready(e.message))?;
        if !result.missed.is_empty() {
            return Err(CmdError::not_ready("有句子没能配音，请检查话术后重试"));
        }
        Some(result)
    } else { None };

    if speech.is_some() { spec.validate_paths()?; }
    let _change = app.store.changing()?;
    let dir = app.store.fresh_dir()?;
    let id = dir.file_name().and_then(|n| n.to_str()).ok_or_else(|| CmdError::invalid("草稿编号无效"))?;
    let result = (|| -> Res<()> {
        let (items, skipped) = app.media.import_with(id, &files, app.settings.load().media.copy_on_import)?;
        if !skipped.is_empty() || items.len() != files.len() {
            return Err(CmdError::invalid("无法完整导入这组素材和配乐，请检查文件和磁盘空间"));
        }
        let project = compose(spec, &items, speech.as_ref(), &[crate::models::font_dir(app.models.store())])?;
        if let Some(voice) = &speech {
            std::fs::create_dir_all(dir.join("assets/云鑫/配音"))?;
            crate::dirs::write_atomic(&dir.join(DUB), &voice.wav)?;
        }
        project.save(dir.join(PROJECT_FILE))?;
        Ok(())
    })();
    if let Err(e) = result {
        if std::fs::remove_dir_all(&dir).is_err() {
            return Err(CmdError::new("io", format!("{e}。未能清理未完成的草稿 {id}")));
        }
        return Err(e);
    }
    app.store.info(id)
}

const DUB: &str = "assets/云鑫/配音/旁白.wav";

fn track(ops: &mut Vec<Op>, kind: TrackKind, key: &str, name: &str) -> Id {
    let id = Id(key.into());
    ops.push(Op::AddTrack { kind, at: None, name: name.into(), id: Some(id.clone()) });
    id
}

fn motion(clip: &mut Clip, prop: core::Prop, from: f64, to: f64, len: Us) {
    clip.keyframes.insert(prop, vec![
        core::Keyframe { at: clip.src_in, value: from, ease: core::Ease::EaseInOut },
        core::Keyframe { at: clip.src_in + len, value: to, ..Default::default() },
    ]);
}

pub(crate) const AUTO_FRAME: &str = "yx-batch-";

fn frame(clip: &mut Clip, spec: &BatchSpec, forward: bool, range: (f64, f64)) {
    if spec.keep_frame { return; }
    template_motion(clip, spec.template, forward, range);
}

fn template_motion(clip: &mut Clip, template: BatchTemplate, forward: bool, range: (f64, f64)) {
    let len = clip.src_out - clip.src_in;
    let mut animate = |prop, from: f64, to: f64| {
        let sample = |t: f64| from + (to - from) * if forward { t } else { 1.0 - t };
        motion(clip, prop, sample(range.0), sample(range.1), len);
    };
    let zoom = match template {
        BatchTemplate::Car => { animate(core::Prop::X, -46.0, 46.0); (1.11, 1.17) }
        BatchTemplate::Shop => (1.16, 1.0),
        BatchTemplate::Product => { animate(core::Prop::Y, -24.0, -85.0); (0.80, 0.92) }
    };
    for prop in [core::Prop::ScaleX, core::Prop::ScaleY] { animate(prop, zoom.0, zoom.1); }
    if matches!(template, BatchTemplate::Product) { clip.visual.corner_radius = 0.035; }
}

pub(crate) fn matches_motion(clips: &[Clip], index: usize) -> bool {
    let c = &clips[index];
    let Some(tag) = c.id.0.strip_prefix(AUTO_FRAME) else { return false };
    let number = tag.strip_suffix('h').unwrap_or(tag);
    let Ok(slot) = number.parse::<usize>() else { return false };
    let range = if number != tag {
        let Some(prev) = index.checked_sub(1).map(|i| &clips[i]) else { return false };
        if prev.id.0 != format!("{AUTO_FRAME}{slot}") || prev.end() != c.start { return false; }
        (prev.len() as f64 / (prev.len() + c.len()) as f64, 1.0)
    } else if let Some(hold) = clips.get(index + 1).filter(|h| h.id.0 == format!("{}h", c.id.0) && h.start == c.end()) {
        (0.0, c.len() as f64 / (c.len() + hold.len()) as f64)
    } else {
        (0.0, 1.0)
    };
    [BatchTemplate::Car, BatchTemplate::Shop, BatchTemplate::Product].into_iter().any(|template| {
        let mut expected = Clip { src_in: c.src_in, src_out: c.src_out, ..Default::default() };
        template_motion(&mut expected, template, slot % 2 == 0, range);
        expected.keyframes == c.keyframes && expected.visual.corner_radius == c.visual.corner_radius
    })
}

fn lettering(spec: &BatchSpec) -> Res<core::TextStyle> {
    let preset: &str = if !spec.subtitle_style.is_empty() { &spec.subtitle_style } else { match spec.template {
        BatchTemplate::Car => "bold", BatchTemplate::Shop => "cinema", BatchTemplate::Product => "bar",
    }};
    let look = yunxin_render_text::presets::caption_look(preset).ok_or_else(|| CmdError::invalid("找不到这个字幕样式"))?;
    let paint = |p: yunxin_render_text::Paint| match p {
        yunxin_render_text::Paint::Solid(c) => core::Paint::Solid(core::Color(c.0)),
        yunxin_render_text::Paint::Linear { angle, stops } => core::Paint::Linear {
            angle: angle.into(), stops: stops.into_iter().map(|(x, c)| (x.into(), core::Color(c.0))).collect(),
        },
    };
    Ok(core::TextStyle {
        font: if spec.font.is_empty() { look.families.first().cloned().unwrap_or_default() } else { spec.font.clone() },
        size: 54.0, weight: look.weight, letter_spacing: look.letter_spacing.into(), line_height: look.line_height.into(),
        fill: core::Color::parse(&spec.color).map(core::Paint::Solid).unwrap_or_else(|| paint(look.fill)),
        strokes: look.strokes.into_iter().map(|s| core::Stroke { color: core::Color(s.color.0), width: s.width.into() }).collect(),
        shadows: look.shadows.into_iter().map(|s| core::Shadow {
            color: core::Color(s.color.0), x: s.x.into(), y: s.y.into(), blur: s.blur.into(),
        }).collect(),
        background: look.background.map(|b| core::TextBox {
            paint: paint(b.paint), opacity: b.opacity.into(), radius: b.radius.into(), pad_x: b.pad_x.into(), pad_y: b.pad_y.into(),
        }),
        ..Default::default()
    })
}

fn titles(spec: &BatchSpec, total: Us, ops: &mut Vec<Op>) -> Res<()> {
    let opening = if spec.intro.trim().is_empty() { spec.name.trim() } else { spec.intro.trim() };
    let mut end = Vec::new();
    for s in [spec.shop.trim(), spec.outro.trim(), spec.contact.trim()] {
        if !s.is_empty() && !end.contains(&s) { end.push(s); }
    }
    let track = track(ops, TrackKind::Text, if spec.brand_applied() { "yx-brand-shop" } else { "shop" }, "标题与门店");
    let duration = (total / 4).min(3 * SECOND);
    for (first, text) in [(true, opening.to_owned()), (false, end.join("\n"))] {
        if text.is_empty() { continue; }
        let mut style = lettering(spec)?;
        let (size, y) = match spec.template {
            BatchTemplate::Car => { style.italic = first; (86.0_f64, -410.0) }
            BatchTemplate::Shop => (76.0, -350.0),
            BatchTemplate::Product => (68.0, -450.0),
        };
        style.weight = if first { 800 } else { 650 };
        style.size = (if first { size } else { 50.0 }).min(430.0 / (text.chars().count() as f64).sqrt());
        style.line_height = 1.15;
        let source = Source::Text(Box::new(core::TextContent { text, style, max_width: Some(0.70), ..Default::default() }));
        let mut clip = Clip::new(Id::default(), source, if first { 100_000 } else { total - duration }, 0, duration);
        clip.visual.transform.y = if first { y } else { -390.0 };
        clip.visual.transform.x = -60.0;
        motion(&mut clip, core::Prop::Opacity, 0.0, 1.0, 210_000);
        if first {
            match spec.template {
                BatchTemplate::Car => motion(&mut clip, core::Prop::X, -82.0, -55.0, 360_000),
                BatchTemplate::Shop => motion(&mut clip, core::Prop::Y, y + 40.0, y, 390_000),
                BatchTemplate::Product => for prop in [core::Prop::ScaleX, core::Prop::ScaleY] {
                    motion(&mut clip, prop, 0.85, 1.0, 290_000);
                },
            }
        }
        ops.push(Op::AddClip { track: track.clone(), clip });
    }
    Ok(())
}

fn luminance(color: core::Color) -> f64 {
    let [r, g, b, _] = color.0.map(|v| {
        let x = v as f64 / 255.;
        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn protect_box_text(style: &mut core::TextStyle, stage: core::Color) {
    let core::Paint::Solid(ink) = style.fill else { return };
    let Some(core::TextBox { paint: core::Paint::Solid(panel), opacity, .. }) = &style.background else { return };
    if !style.strokes.is_empty() { return; }
    let alpha = opacity * panel.0[3] as f64 / 255.;
    let fg = luminance(ink);
    let bg = luminance(core::Color(std::array::from_fn(|i| {
        (panel.0[i] as f64 * alpha + stage.0[i] as f64 * (1. - alpha)).round() as u8
    })));
    let (low, high) = (fg.min(bg) + 0.05, fg.max(bg) + 0.05);
    if high / low < 3. {
        let color = if low / 0.05 >= 1.05 / high { core::Color::BLACK } else { core::Color::WHITE };
        style.strokes.push(core::Stroke { color, width: 0.055 });
    }
}

fn poster_layout(p: &mut core::Project, images: &[MediaItem], font_dirs: &[PathBuf]) -> Res<()> {
    use yunxin_render_text::{core_style::text_style, layout::layout, Fit};

    let Some(idx) = p.tracks.iter().position(|t| t.kind == TrackKind::Caption && !t.hidden) else { return Ok(()) };
    let captions = &p.tracks[idx];
    let Some(mut style) = captions.caption_style.clone() else { return Ok(()) };
    let mut lines = captions.clips.iter().filter_map(|c| match &c.source {
        Source::Cue(q) if !c.disabled && !q.text.trim().is_empty() => Some(q.text.as_str()),
        _ => None,
    }).peekable();
    if lines.peek().is_none() { return Ok(()); }
    let light = core::Color([240, 237, 229, 255]);
    let dark = core::Color([19, 25, 31, 255]);
    let background = match style.text.fill {
        core::Paint::Solid(c) if (luminance(c) + 0.05).powi(2) < (luminance(light) + 0.05) * (luminance(dark) + 0.05) => light,
        _ => dark,
    };
    protect_box_text(&mut style.text, background);
    let (w, h) = (p.stage.width as f64, p.stage.height as f64);
    let mut fonts = yunxin_engine::cover::fonts_of(font_dirs);
    let mut measure = |text: &str, style: &core::TextStyle, width: Option<f64>, balance| {
        let s = text_style(style, None, 1.);
        let block = layout(&mut fonts, text, &s, Fit { max: width.map(|v| (v * w) as f32), balance });
        let stroke = s.strokes.iter().map(|s| s.width).fold(0., f32::max);
        let (x, y) = s.background.as_ref().map_or((0., 0.), |b| (b.pad_x, b.pad_y));
        (block.width as f64 + 2. * style.size * x.max(stroke) as f64,
         block.height as f64 + 2. * style.size * y.max(stroke) as f64)
    };
    style.max_width = Some(1.);
    let (cw, ch) = lines.map(|line| measure(line, &style.text, style.max_width, style.balance))
        .fold((1_f64, 1_f64), |(x, y), (a, b)| (x.max(a), y.max(b)));
    let scale = (0.70 * w / cw).min(0.065 * h / ch).min(1.);
    let has_logo = p.tracks.iter().any(|t| t.id.0 == "yx-brand-logo");
    let width = if has_logo { 0.59 } else { 0.70 };
    let title_row = h * 0.048;
    let mut heading = title_row;
    let readable = w * 0.027;
    for clip in p.tracks.iter_mut().filter(|t| t.kind == TrackKind::Text).flat_map(|t| &mut t.clips) {
        let Source::Text(t) = &mut clip.source else { continue };
        protect_box_text(&mut t.style, background);
        let (tw, th) = measure(&t.text, &t.style, t.max_width, false);
        let mut k = (width * w / tw).min(title_row / th).min(1.);
        if t.style.size * k < readable {
            t.style.size = readable;
            let pad = t.style.background.as_ref().map_or(0., |b| b.pad_x);
            let edge = t.style.strokes.iter().map(|s| s.width).fold(pad, f64::max);
            t.max_width = Some(width - 2. * edge * readable / w);
            let (tw, th) = measure(&t.text, &t.style, t.max_width, false);
            k = (width * w / tw).min(1.);
            heading = heading.max(th * k);
        }
        clip.keyframes.retain(|prop, _| *prop == core::Prop::Opacity);
        clip.visual.transform = core::Transform { x: (0.095 + width / 2. - 0.5) * w, scale_x: k, scale_y: k, ..Default::default() };
    }
    if heading > h * 0.4 { return Err(CmdError::invalid("门店文字换行过多，请精简后再试")); }
    let gap = h * 0.006;
    let title_y = -h * 0.40 + heading / 2.;
    let caption_y = title_y + heading / 2. + gap + ch * scale / 2.;
    style.transform = core::Transform { x: -0.055 * w, y: caption_y, scale_x: scale, scale_y: scale, ..Default::default() };
    p.tracks[idx].caption_style = Some(style);
    p.stage.background = core::Background::Color { color: background };
    let above = -(caption_y + ch * scale / 2. + gap);
    let shortest = w.min(h);
    for track in &mut p.tracks {
        for (i, clip) in track.clips.iter_mut().enumerate() {
            let (x, y, k) = if track.main {
                let item = &images[i % images.len()];
                let height = match (item.width, item.height) {
                    (Some(iw), Some(ih)) if iw > 0 && ih > 0 => h.min(w * ih as f64 / iw as f64),
                    _ => h,
                };
                let k = ((2. * above + shortest) / (height + shortest)).min(1.);
                if k == 1. { clip.visual.fill = Some(core::ClipFill::Color { color: background }); }
                (0., shortest * (1. - k) / 2., k)
            } else if track.kind == TrackKind::Text {
                clip.visual.transform.y = title_y;
                continue;
            } else if track.id.0 == "yx-brand-logo" {
                (0.26 * w, title_y, title_row / h)
            } else { continue };
            clip.visual.transform = core::Transform { x, y, scale_x: k, scale_y: k, ..Default::default() };
        }
    }
    Ok(())
}

fn compose(spec: &BatchSpec, items: &[MediaItem], speech: Option<&Speech>, font_dirs: &[PathBuf]) -> Res<core::Project> {
    let total = Us::from(spec.seconds) * SECOND;
    let mut p = core::Project::new(1080, 1920, core::Fps::new(30, 1));
    p.name = spec.name.trim().into();
    p.stage.background = match spec.template {
        BatchTemplate::Car => core::Background::Color { color: core::Color([19, 25, 31, 255]) },
        BatchTemplate::Shop => core::Background::Blur { amount: 0.65 },
        BatchTemplate::Product => core::Background::Color { color: core::Color([240, 237, 229, 255]) },
    };
    p.cover = Some(core::Cover {
        at: Some(0), text: Some(p.name.clone()), sub: Some(spec.shop.clone()),
        ..Default::default()
    });
    let mut ops = vec![];
    let inputs = spec.paths.len();
    let pace = match spec.template { BatchTemplate::Car => 5, BatchTemplate::Shop => 6, BatchTemplate::Product => 3 };
    let rounds = (spec.seconds as usize).div_ceil(inputs * pace);
    let count = (inputs * rounds) as Us;
    for (i, item) in items[..inputs].iter().cycle().take(count as usize).enumerate() {
        let path = item.path.clone();
        let mut start = i as Us * total / count;
        let end = (i as Us + 1) * total / count;
        let source = match (item.kind.as_str(), item.duration) {
            ("image", _) => Source::Image { path },
            ("video", Some(d)) if d > 0 => Source::Video { path, duration: Some(d) },
            _ => return Err(CmdError::invalid(format!("第 {} 个素材需要是照片或有时长的视频", i + 1))),
        };
        let slot = end - start;
        let available = source.duration().unwrap_or(slot);
        let len = slot.min(available);
        let offset = if rounds > 1 { (available - len) / (rounds as Us - 1) * (i / inputs) as Us } else { 0 };
        let mut clip = Clip::new(Id(format!("{AUTO_FRAME}{i}")), source, start, offset, offset + len);
        clip.audio.muted = true;
        if len < slot {
            clip.speed = core::Speed::Constant((len as f64 / slot as f64).max(0.67));
        }
        let used = clip.len();
        let fraction = used as f64 / slot as f64;
        frame(&mut clip, spec, i % 2 == 0, (0.0, fraction));
        ops.push(Op::AddClip { track: p.tracks[0].id.clone(), clip });
        start += used;
        if start < end {
            let source = Source::Freeze { path: item.path.clone(), at: (offset + len - 50_000).max(0) };
            let mut hold = Clip::new(Id(format!("{AUTO_FRAME}{i}h")), source, start, 0, end - start);
            frame(&mut hold, spec, i % 2 == 0, (fraction, 1.0));
            ops.push(Op::AddClip { track: p.tracks[0].id.clone(), clip: hold });
        }
    }
    titles(spec, total, &mut ops)?;
    if !spec.logo.is_empty() {
        let logo = &items[inputs];
        if logo.kind != "image" { return Err(CmdError::invalid("品牌标志须为本地图片")); }
        let id = track(&mut ops, TrackKind::Video, "yx-brand-logo", "品牌标志");
        let mut clip = Clip::new(Id::default(), Source::Image { path: logo.path.clone() }, 0, 0, total);
        let scale = 0.095;
        clip.visual.transform = core::Transform { x: 275.0, y: -664.0, scale_x: scale, scale_y: scale, ..Default::default() };
        ops.push(Op::AddClip { track: id, clip });
    }
    if let Some(item) = items.get(inputs + usize::from(!spec.logo.is_empty())) {
        let Some(len) = item.duration.filter(|d| *d >= SECOND && item.kind == "audio") else {
            return Err(CmdError::invalid("配乐要选至少一秒的音频文件"));
        };
        let bed = track(&mut ops, TrackKind::Audio, if spec.brand_applied() { "yx-brand-bed" } else { "bed" }, "配乐");
        let mut start = 0;
        while start < total {
            let part = (total - start).min(len);
            let src = Source::Audio { path: item.path.clone(), duration: Some(len), stream: None };
            let mut clip = Clip::new(Id::default(), src, start, 0, part);
            clip.audio.volume = if spec.voice { 0.13 } else { 0.34 };
            if start == 0 { clip.audio.fade_in = 300_000; }
            if start + part == total { clip.audio.fade_out = part.min(800_000); }
            ops.push(Op::AddClip { track: bed.clone(), clip });
            start += part;
        }
    }
    add_script(spec, total, speech, &mut ops)?;
    let mut project = core::apply(&p, &ops)?.project;
    if spec.keep_frame && items[..inputs].iter().all(|item| item.kind == "image") {
        poster_layout(&mut project, &items[..inputs], font_dirs)?;
    }
    if core::duration(&project) != total {
        return Err(CmdError::invalid("画面和目标时长不一致，请调整素材"));
    }
    Ok(project)
}

fn add_script(spec: &BatchSpec, total: Us, speech: Option<&Speech>, ops: &mut Vec<Op>) -> Res<()> {
    let caps = track(ops, TrackKind::Caption, "captions", "字幕");
    let mut style = core::CaptionStyle::default();
    style.transform.x = -60.0;
    style.transform.y = match spec.template { BatchTemplate::Car => 350.0, BatchTemplate::Shop => 330.0, BatchTemplate::Product => 380.0 };
    style.max_width = Some(0.70);
    style.text = lettering(spec)?;
    ops.push(Op::SetTrack { track: caps.clone(), path: "/caption_style".into(), value: serde_json::to_value(style)? });
    let dub = speech.map(|_| track(ops, TrackKind::Audio, "voice", "配音"));
    let lines = speech.map_or_else(|| {
        let lines = tts::sentences(&spec.script);
        let n = lines.len() as f64;
        let slot = to_secs(total - SECOND) / n;
        lines.into_iter().enumerate().map(|(i, text)| tts::Cue {
            from: slot * i as f64, to: slot * (i + 1) as f64, text,
        }).collect::<Vec<_>>()
    }, |s| s.sentences.clone());
    let duration = secs(lines.last().ok_or_else(|| CmdError::invalid("请填写话术"))?.to);
    let spare = total - SECOND - duration;
    if spare < 0 {
        return Err(CmdError::invalid(format!("配音需要至少 {} 秒，请延长片长或精简话术", (duration + 2 * SECOND - 1) / SECOND)));
    }
    for (i, line) in lines.iter().enumerate() {
        let offset = SECOND / 2 + spare * i as Us / (lines.len() as Us - 1).max(1);
        if let Some(id) = &dub {
            let src = Source::Audio { path: DUB.into(), duration: Some(duration), stream: None };
            let clip = Clip::new(Id::default(), src, offset + secs(line.from), secs(line.from), secs(line.to));
            ops.push(Op::AddClip { track: id.clone(), clip });
        }
        for c in tts::caption_lines(line) {
            let cue = core::CueInput { start: offset + secs(c.from), end: offset + secs(c.to), text: c.text, ..Default::default() };
            ops.push(Op::AddCue { track: caps.clone(), cue, id: None });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assets() -> tempfile::TempDir {
        tempfile::Builder::new().prefix("batch-").tempdir().unwrap()
    }

    #[test]
    fn truncated_folder_never_returns_partial_groups() {
        let temp = assets();
        let root = temp.path();
        let deep = root.join("deep");
        let sixth = deep.join("1/2/3/4/5");
        std::fs::create_dir_all(&sixth).unwrap();
        std::fs::write(sixth.join("ok.png"), []).unwrap();
        assert_eq!(folder(deep.to_str().unwrap()).unwrap().len(), 1);
        std::fs::create_dir(sixth.join("6")).unwrap();
        std::fs::write(sixth.join("6/extra.png"), []).unwrap();
        assert!(folder(deep.to_str().unwrap()).is_err());
        let many = root.join("many");
        std::fs::create_dir(&many).unwrap();
        for i in 0..1000 {
            std::fs::write(many.join(format!("{i}.jpg")), []).unwrap();
        }
        assert_eq!(folder(many.to_str().unwrap()).unwrap().len(), 1000);
        std::fs::write(many.join("extra.jpg"), []).unwrap();
        assert!(folder(many.to_str().unwrap()).is_err());
        for dir in [deep, many] {
            let (kept, warning) = crate::media::expand_folder(&dir);
            assert!(!kept.is_empty() && warning.is_some());
        }
    }

    fn fixture(root: &Path) -> (App, BatchSpec) {
        let dirs = crate::dirs::Dirs::new(root.join("data"), root.join("cache"), &root.join("movies"));
        let app = App::new(dirs, Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries"), false, None, std::sync::Arc::new(|_, _| {})).unwrap();
        let clip = root.join("clip.mp4");
        let photo = root.join("photo.png");
        let music = root.join("music.wav");
        for (source, file) in [
            ("color=size=96x64:duration=1", &clip),
            ("color=size=64x96:duration=0.04", &photo),
            ("sine=duration=4", &music),
        ] {
            assert!(std::process::Command::new(&app.media.tools().unwrap().ffmpeg)
                .args(["-v", "error", "-f", "lavfi", "-i", source]).arg(file).status().unwrap().success());
        }
        (app, BatchSpec {
            name: "样车".into(), paths: vec![clip.display().to_string(), photo.display().to_string()],
            seconds: 30, template: BatchTemplate::Car, shop: "测试门店".into(), contact: String::new(),
            music: music.display().to_string(), script: "今天来看这台样车。车内空间宽敞。价格八万元。".into(),
            voice: false, voice_id: String::new(), keep_frame: false,
            logo: String::new(), intro: String::new(), outro: String::new(),
            font: String::new(), color: String::new(), subtitle_style: String::new(),
        })
    }

    #[test]
    fn keep_frame_preserves_all_source_edges_without_changing_overlays() {
        let temp = assets();
        let (app, sample) = fixture(temp.path());
        let mut request = serde_json::json!({
            "name": sample.name, "paths": sample.paths, "seconds": 30, "template": "car",
            "shop": sample.shop, "contact": "", "music": sample.music, "script": sample.script,
            "voice": false, "voiceId": "", "logo": sample.paths[1],
        });
        let old: BatchSpec = serde_json::from_value(request.clone()).unwrap();
        assert!(!old.keep_frame);
        request["keepFrame"] = true.into();
        let mut spec: BatchSpec = serde_json::from_value(request).unwrap();
        assert!(spec.keep_frame);
        let items = spec.files(&app).unwrap().iter().map(|p| app.media.probe(Path::new(p)).unwrap()).collect::<Vec<_>>();
        for template in [BatchTemplate::Car, BatchTemplate::Shop, BatchTemplate::Product] {
            spec.template = template;
            spec.keep_frame = false;
            let moving = core::Project::from_json(&compose(&spec, &items, None, &[]).unwrap().to_json()).unwrap();
            assert!(!moving.tracks[0].clips[0].keyframes.is_empty());
            spec.keep_frame = true;
            let draft = create(&app, &spec).unwrap();
            let kept = core::Project::load(Path::new(&draft.dir).join(PROJECT_FILE)).unwrap();
            let clips = &kept.tracks[0].clips;
            assert!(clips.iter().any(|c| matches!(c.source, Source::Video { .. })));
            assert!(clips.iter().any(|c| matches!(c.source, Source::Image { .. })));
            assert!(clips.iter().any(|c| matches!(c.source, Source::Freeze { .. })));
            assert!(clips.iter().all(|c| c.keyframes.is_empty() && c.visual == core::Visual::default()));
            assert_eq!(kept.tracks[1..], moving.tracks[1..]);
        }
    }

    #[test]
    fn every_automatic_push_in_clip_carries_the_marker_platforms_look_for() {
        let temp = assets();
        let (app, mut spec) = fixture(temp.path());
        let items = spec.files(&app).unwrap().iter().map(|p| app.media.probe(Path::new(p)).unwrap()).collect::<Vec<_>>();
        for template in [BatchTemplate::Car, BatchTemplate::Shop, BatchTemplate::Product] {
            spec.template = template;
            let p = core::Project::from_json(&compose(&spec, &items, None, &[]).unwrap().to_json()).unwrap();
            let moving: Vec<_> = p.tracks[0].clips.iter().filter(|c| !c.keyframes.is_empty()).collect();
            assert!(!moving.is_empty() && moving.iter().all(|c| c.id.0.starts_with(AUTO_FRAME)));
            for (i, c) in p.tracks[0].clips.iter().enumerate() {
                assert!(matches_motion(&p.tracks[0].clips, i), "{}", c.id.0);
                let mut clips = p.tracks[0].clips.clone();
                clips[i].visual.corner_radius += 0.01;
                assert!(!matches_motion(&clips, i));
                for prop in c.keyframes.keys() {
                    let mut clips = p.tracks[0].clips.clone();
                    clips[i].keyframes.get_mut(prop).unwrap()[0].value += 0.01;
                    assert!(!matches_motion(&clips, i));
                    let mut clips = p.tracks[0].clips.clone();
                    clips[i].keyframes.get_mut(prop).unwrap()[0].ease = core::Ease::Linear;
                    assert!(!matches_motion(&clips, i));
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn selected_folder_and_direct_import_exclude_hidden_paths_links_and_traversal() {
        use std::os::unix::fs::symlink;
        let temp = assets();
        let root = temp.path();
        let (_, mut spec) = fixture(root);
        let dir = root.join("selected");
        let hidden = dir.join(".hidden");
        let sub = dir.join("01");
        std::fs::create_dir_all(&hidden).unwrap();
        std::fs::create_dir_all(&sub).unwrap();
        let shot = sub.join("a.PNG");
        std::fs::copy(&spec.paths[1], &shot).unwrap();
        for bad in [dir.join(".secret.png"), hidden.join("a.jpg"), dir.join("a.txt"), dir.join("sound.wav")] {
            std::fs::write(&bad, b"skip").unwrap();
        }
        symlink(&spec.paths[0], dir.join("link.mp4")).unwrap();
        symlink(root, dir.join("alias")).unwrap();
        #[cfg(target_os = "macos")]
        {
            let flagged = dir.join("private.png");
            std::fs::write(&flagged, b"skip").unwrap();
            assert!(std::process::Command::new("/usr/bin/chflags").arg("hidden").arg(&flagged).status().unwrap().success());
            assert!(media_file(&flagged, false).is_none());
        }
        assert_eq!(folder(dir.to_str().unwrap()).unwrap(), vec![shot.to_str().unwrap()]);
        for path in [hidden, dir.join("alias"), dir.join("../selected"), dir.join("alias/selected")] {
            assert!(folder(path.to_str().unwrap()).is_err());
        }
        assert!(spec.validate().is_ok());
        for path in [dir.join("link.mp4"), dir.join("alias/clip.mp4"), dir.join(".hidden/a.jpg"),
            dir.join(".secret.png"), dir.join("../clip.mp4"), dir.join("a.txt"), dir.join("sound.wav")] {
            spec.paths[0] = path.display().to_string();
            assert!(spec.validate().is_err());
        }
        spec.paths[0] = shot.display().to_string();
        spec.music = dir.join("alias/music.wav").display().to_string();
        assert!(spec.validate().is_err());
    }

    #[test]
    fn new_editable_draft_and_failed_import_leave_original_intact() {
        let temp = assets();
        let (app, mut spec) = fixture(temp.path());
        let original = app.store.create(Some(&spec.name), crate::new_project).unwrap();
        app.sessions.open(&original.id).unwrap();
        let before = app.store.read(&original.id).unwrap();
        let draft = create(&app, &spec).unwrap();
        assert_ne!(draft.id, original.id);
        assert_eq!(app.sessions.current().as_deref(), Some(original.id.as_str()));
        let p = core::Project::load(Path::new(&draft.dir).join(PROJECT_FILE)).unwrap();
        assert_eq!(core::duration(&p), 30 * SECOND);
        assert_eq!(p.cover.unwrap().text, Some(spec.name.clone()));
        assert!(matches!(p.tracks[0].clips[1].source, Source::Freeze { .. }));
        for clip in &p.tracks[0].clips {
            assert!(clip.len() <= 5 * SECOND);
            for prop in [core::Prop::ScaleX, core::Prop::ScaleY, core::Prop::X] {
                assert_eq!(clip.keyframes[&prop].len(), 2);
            }
        }
        assert_eq!(p.tracks.iter().find(|t| t.id.0 == "bed").unwrap().clips.last().unwrap().end(), 30 * SECOND);
        assert!(p.tracks.iter().any(|t| t.id.0 == "shop"));
        assert_eq!(app.media.list(&draft.id).unwrap().len(), 3);
        let edit = Op::SetTrack { track: Id("bed".into()), path: "/muted".into(), value: true.into() };
        let changed = app.sessions.apply(&draft.id, &[edit], crate::editor::By::Ui).unwrap();
        assert!(changed.project.tracks.iter().any(|t| t.id.0 == "bed" && t.muted));
        let restored = app.sessions.undo(&draft.id, crate::editor::By::Ui).unwrap();
        assert_eq!(restored.project.tracks, p.tracks);
        let misplaced = temp.path().join("misplaced.mp4");
        std::fs::copy(&spec.music, &misplaced).unwrap();
        spec.paths[0] = misplaced.display().to_string();
        assert!(spec.validate().is_ok());
        assert!(create(&app, &spec).is_err());
        assert_eq!(std::fs::read_dir(app.store.root()).unwrap().count(), 2);
        assert_eq!(app.store.read(&original.id).unwrap(), before);
        assert!(Path::new(&spec.music).exists());
        spec.voice_id = "cloud:paid".into();
        assert!(spec.validate().is_err());
        spec.voice_id.clear();
        spec.paths[0] = "https://example.invalid/a.mp4".into();
        assert!(spec.validate().is_err());
    }

    #[test]
    fn brand_and_templates_are_composed_without_extra_drafts_or_duplicated_tracks() {
        let temp = assets();
        let (app, mut spec) = fixture(temp.path());
        spec.logo = spec.paths.pop().unwrap();
        spec.intro = "本周亮相".into();
        spec.outro = "到店预约".into();
        spec.contact = "展厅一层".into();
        spec.subtitle_style = "not-installed".into();
        assert!(create(&app, &spec).is_err());
        spec.subtitle_style = "soft-box".into();
        spec.color = "#abc".into();
        assert!(create(&app, &spec).is_err());
        spec.color = "#ACE810".into();
        spec.font = "../invalid".into();
        assert!(create(&app, &spec).is_err());
        spec.font = if cfg!(target_os = "macos") { "PingFang SC".into() } else { String::new() };
        assert!(app.store.list().is_empty());
        let mut layouts = vec![];
        for template in [BatchTemplate::Car, BatchTemplate::Shop, BatchTemplate::Product] {
            spec.template = template;
            let draft = create(&app, &spec).unwrap();
            let p = core::Project::load(Path::new(&draft.dir).join(PROJECT_FILE)).unwrap();
            assert_eq!(core::duration(&p), 30 * SECOND);
            assert_eq!(p.tracks.iter().filter(|t| t.kind == TrackKind::Audio).count(), 1);
            assert_eq!(p.tracks.iter().filter(|t| t.kind == TrackKind::Caption).count(), 1);
            let logo = p.tracks.iter().find(|t| t.id.0 == "yx-brand-logo").unwrap();
            let transform = &logo.clips[0].visual.transform;
            assert!(transform.x + transform.scale_x * 540.0 <= 345.6);
            assert!(transform.y - transform.scale_y * 960.0 >= -768.0);
            assert!(p.tracks.iter().any(|t| t.id.0 == "yx-brand-bed"));
            assert!(matches!(&logo.clips[0].source, Source::Image { path } if path == &spec.logo));
            let titles = &p.tracks.iter().find(|t| t.id.0 == "yx-brand-shop").unwrap().clips;
            assert_eq!(titles.len(), 2);
            assert!(matches!(&titles[0].source, Source::Text(s) if s.text == spec.intro));
            assert!(matches!(&titles[1].source, Source::Text(s) if s.text.contains(&spec.outro) && s.text.contains(&spec.contact)));
            let style = &p.tracks.iter().find_map(|t| t.caption_style.as_ref()).unwrap().text;
            assert!(style.background.is_some());
            assert_eq!(style.fill, core::Paint::Solid(core::Color::parse(&spec.color).unwrap()));
            if !spec.font.is_empty() { assert_eq!(style.font, spec.font); }
            let layout = (p.tracks[0].clips[0].keyframes.clone(), titles[0].visual.transform.y);
            assert!(layouts.iter().all(|(keys, y)| *keys != layout.0 && *y != layout.1));
            layouts.push(layout);
        }
        assert_eq!(app.store.list().len(), 3);
    }

    #[test]
    #[ignore = "需 GPU 和 ffmpeg"]
    fn render_preview_does_not_create_drafts() {
        let temp = assets();
        let (app, mut spec) = fixture(temp.path());
        let renderer = crate::preview::Preview::new(app.emit.clone(), app.media.tools().unwrap().clone(), &[]).unwrap();
        assert!(app.preview.set(std::sync::Arc::new(renderer)).is_ok());
        let first = preview(&app, &spec).unwrap();
        assert!(first.starts_with("data:image/png;base64,iVBOR"));
        spec.template = BatchTemplate::Shop;
        let shop = preview(&app, &spec).unwrap();
        spec.template = BatchTemplate::Product;
        let product = preview(&app, &spec).unwrap();
        assert!(shop != first && product != first && product != shop);
        spec.logo = spec.paths[1].clone();
        spec.intro = "品牌预览".into();
        assert!(preview(&app, &spec).unwrap() != product);
        assert!(app.store.list().is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "需安装系统中文声音和 ffmpeg"]
    fn system_narration_and_last_price_are_synced() {
        let temp = assets();
        let (app, mut spec) = fixture(temp.path());
        spec.voice = true;
        let draft = create(&app, &spec).unwrap();
        let dir = Path::new(&draft.dir);
        let p = core::Project::load(dir.join(PROJECT_FILE)).unwrap();
        let dub = p.tracks.iter().find(|t| t.id.0 == "voice").unwrap();
        let last = p.tracks.iter().find(|t| t.id.0 == "captions").unwrap().clips.last().unwrap();
        assert!(dir.join(DUB).metadata().unwrap().len() > 1024);
        assert!(matches!(&last.source, Source::Cue(c) if c.text.contains("八万元")));
        assert!(last.start > 24 * SECOND);
        assert_eq!(last.start, dub.clips.last().unwrap().start);
        assert_eq!(last.end(), secs(29.5));
    }
}

#[cfg(test)]
mod props_shell_data {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn new(seed: u64) -> Rng {
            Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
        }
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
        fn range(&mut self, lo: i64, hi: i64) -> i64 {
            lo + self.below((hi - lo + 1) as u64) as i64
        }
    }

    fn item(path: &str, kind: &str, duration: Option<i64>) -> MediaItem {
        MediaItem {
            path: path.into(), name: path.into(), kind: kind.into(), duration, width: Some(1080), height: Some(1920), fps: None,
            has_audio: false, audio_streams: 0, size: 1, added_at: 1, modified_at: None, from: None, missing: false, mark_in: None, mark_out: None,
        }
    }

    #[test]
    fn poster_text_is_visible_on_the_actual_brand_box() {
        let mut renderer = yunxin_render_text::TextEngine::new(yunxin_engine::cover::fonts_of(&[]));
        for (look, color, protect) in [
            ("yellow-box", "#FFD400", true), ("white-box", "#FFFFFF", true),
            ("type", "#141414", true), ("news", "#D81F2A", true),
            ("yellow-box", "#111111", false), ("white-box", "#111111", false),
            ("soft-box", "#111111", false), ("bar", "#FFFFFF", false), ("news", "#FFFFFF", false),
            ("clean", "#00FF00", false),
        ] {
            let spec: BatchSpec = serde_json::from_value(serde_json::json!({
                "name": "本周试驾", "paths": ["/a.jpg"], "seconds": 30, "template": "product", "keepFrame": true,
                "shop": "试驾中心", "contact": "", "music": "", "voice": false, "voiceId": "",
                "script": "价格是201元。", "font": "PingFang SC", "color": color, "subtitleStyle": look,
            })).unwrap();
            let p = compose(&spec, &[item("/a.jpg", "image", None)], None, &[]).unwrap();
            let original = lettering(&spec).unwrap();
            let core::Background::Color { color: stage } = p.stage.background else { panic!() };
            if color == "#00FF00" { assert!(stage.0[1] < 60); }
            let mut checked = 0;
            for at in [SECOND, 29 * SECOND] {
                for layer in core::layers_at(&p, at) {
                    let Some(drawn) = renderer.draw_layer(&layer, (1080, 1920), 2. / 3.) else { continue };
                    let style = layer.text_style.as_ref().unwrap();
                    assert_eq!(style.fill, original.fill);
                    assert_eq!(style.font, original.font);
                    assert_eq!(style.background, original.background);
                    if !protect { assert_eq!(style.strokes, original.strokes); }
                    let mut values = Vec::new();
                    for (i, px) in drawn.image.pixels().iter().enumerate() {
                        let w = drawn.image.width() as usize;
                        if ((i % w) as f32 - drawn.anchor.0).abs() > drawn.size.0 * 0.45
                            || ((i / w) as f32 - drawn.anchor.1).abs() > drawn.size.1 * 0.45 { continue; }
                        let rgb = [px.red(), px.green(), px.blue()];
                        let mix = |i: usize| rgb[i] as f64 + stage.0[i] as f64 * (1. - px.alpha() as f64 / 255.);
                        values.push((0.299 * mix(0) + 0.587 * mix(1) + 0.114 * mix(2)) as u8);
                    }
                    values.sort_unstable();
                    let edge = values.len() / 50;
                    assert!(values[values.len() - 1 - edge] - values[edge] > 95, "{look} {color} {}", layer.track.0);
                    checked += 1;
                }
            }
            assert_eq!(checked, 4);
        }
    }

    #[test]
    fn full_poster_long_titles_wrap_in_readable_rows_without_losing_text() {
        let mut renderer = yunxin_render_text::TextEngine::new(yunxin_engine::cover::fonts_of(&[]));
        let photos = [item("/photo.jpg", "image", None), item("/logo.png", "image", None)];
        for n in [1, 9, 10] {
            let spec: BatchSpec = serde_json::from_value(serde_json::json!({
                "name": "门店", "paths": ["/photo.jpg"], "seconds": 30, "template": "car", "keepFrame": true,
                "shop": "本周试驾".repeat(if n == 10 { 16 } else { 1 }),
                "contact": if n == 10 { "到店联系门店服务专员".repeat(8) } else { "029-88888888".to_string() },
                "intro": "车辆展示门店信息".repeat(n), "outro": "欢迎大家预约试驾".repeat(if n == 10 { 10 } else { 1 }),
                "music": "", "voice": false, "voiceId": "", "script": "价格是201元。", "color": "#00FF00",
                "subtitleStyle": "clean", "logo": "/logo.png"
            })).unwrap();
            let p = compose(&spec, &photos, None, &[]).unwrap();
            let photo = &p.tracks[0].clips[0].visual.transform;
            if n == 1 { assert!(photo.scale_y > 0.73); }
            let closing = format!("{}\n{}\n{}", spec.shop, spec.outro, spec.contact);
            for (at, expected) in [(SECOND, &spec.intro), (29 * SECOND, &closing)] {
                let layers = core::layers_at(&p, at);
                let title = layers.iter().find(|l| l.track_kind == TrackKind::Text).unwrap();
                let cap = layers.iter().find(|l| l.track_kind == TrackKind::Caption).unwrap();
                let Source::Text(t) = &title.source else { panic!() };
                assert_eq!(&t.text, expected);
                let tr = &title.visual.transform;
                let drawn = renderer.draw_layer(title, (1080, 1920), 2. / 3.).unwrap();
                let style = yunxin_render_text::core_style::text_style(&t.style, None, 2. / 3.);
                let fit = yunxin_render_text::Fit { max: t.max_width.map(|w| 720. * w as f32), balance: false };
                let layout = renderer.layout(&t.text, &style, fit);
                for line in &layout.lines {
                    let start = (drawn.anchor.1 - layout.height / 2. + line.y).round() as usize;
                    let rows = drawn.image.pixels().chunks(drawn.image.width() as usize)
                        .skip(start).take(line.h.round() as usize).filter(|row| row.iter().any(|px| px.green() > 128)).count();
                    assert!(rows as f64 * tr.scale_y >= 13., "{n} {at}: {rows} {}", tr.scale_y);
                }
                let cap_block = renderer.draw_layer(cap, (1080, 1920), 2. / 3.).unwrap();
                let ct = &cap.visual.transform;
                let cap_half = cap_block.size.1 as f64 * 0.75 * ct.scale_y;
                assert!(tr.y + drawn.size.1 as f64 * 0.75 * tr.scale_y < ct.y - cap_half);
                assert!(ct.y + cap_half < photo.y - 960. * photo.scale_y);
                assert!(photo.y + 960. * photo.scale_y <= 960.);
            }
        }
    }

    #[test]
    fn full_posters_fit_below_rendered_captions_and_branding() {
        let sizes = [(9, 16), (16, 9), (1, 1), (3, 4), (1, 3)];
        let mut images: Vec<_> = sizes.iter().enumerate().map(|(i, &(w, h))| MediaItem {
            width: Some(w * 100), height: Some(h * 100), ..item(&format!("/{i}.jpg"), "image", None)
        }).collect();
        let paths: Vec<_> = images.iter().map(|m| m.path.clone()).collect();
        images.push(item("/logo.png", "image", None));
        let mut renderer = yunxin_render_text::TextEngine::new(yunxin_engine::cover::fonts_of(&[]));
        for (template, color, look) in [("car", "#FFFFFF", "outline"), ("product", "#FEFEFE", "clean"),
            ("shop", "#151515", "clean"), ("product", "", "")] {
            let spec: BatchSpec = serde_json::from_value(serde_json::json!({
                "name": "门店", "paths": paths, "seconds": 30, "template": template, "keepFrame": true,
                "shop": "试驾中心", "contact": "高新区一号展厅", "music": "", "voice": false, "voiceId": "",
                "script": "今天一起看一看这台车的内部空间吧。价格是201元。", "intro": "完整展示门店信息".repeat(9),
                "outro": "欢迎预约", "color": color, "subtitleStyle": look, "logo": "/logo.png"
            })).unwrap();
            let p = core::Project::from_json(&compose(&spec, &images, None, &[]).unwrap().to_json()).unwrap();
            let caps = p.tracks.iter().find(|t| t.kind == TrackKind::Caption).unwrap();
            let style = &caps.caption_style.as_ref().unwrap().text;
            assert_eq!(style, &lettering(&spec).unwrap());
            let core::Background::Color { color: bg } = p.stage.background else { panic!() };
            if let core::Paint::Solid(fg) = style.fill {
                assert_ne!(yunxin_render_text::Rgba(fg.0).readable_on(), yunxin_render_text::Rgba(bg.0).readable_on());
            }
            let logo = &p.tracks.iter().find(|t| t.id.0 == "yx-brand-logo").unwrap().clips[0].visual.transform;
            let mut title_end = logo.y + 960. * logo.scale_y;
            let mut top = 0_f64;
            let mut bottom = -960_f64;
            for c in p.tracks.iter().filter(|t| matches!(t.kind, TrackKind::Caption | TrackKind::Text)).flat_map(|t| &t.clips) {
                let layer = core::layers_at(&p, c.start + c.len() / 2).into_iter().find(|l| l.clip == c.id).unwrap();
                let tr = &layer.visual.transform;
                let drawn = renderer.draw_layer(&layer, (1080, 1920), 2. / 3.).unwrap();
                let (dx, dy) = (drawn.size.0 as f64 * 0.75 * tr.scale_x, drawn.size.1 as f64 * 0.75 * tr.scale_y);
                assert!(tr.x - dx >= -464.4 && tr.x + dx <= 345.6 && tr.y - dy >= -768.1);
                if layer.track_kind == TrackKind::Caption {
                    top = top.min(tr.y - dy);
                    bottom = bottom.max(tr.y + dy);
                } else {
                    assert!(tr.x + dx < logo.x - 540. * logo.scale_x);
                    let text = layer.text_style.as_ref().unwrap();
                    assert!(text.size * tr.scale_y * 2. / 3. >= 18.5, "{look} {} {}", c.id.0, text.size * tr.scale_y);
                    title_end = title_end.max(tr.y + dy);
                }
            }
            assert!(title_end < top && top < bottom);
            for (i, c) in p.tracks[0].clips.iter().enumerate() {
                let (iw, ih) = sizes[i % sizes.len()];
                let tr = &c.visual.transform;
                assert_eq!(tr.scale_x, tr.scale_y);
                assert!(tr.scale_x > 0.70 && tr.scale_x <= 1. && tr.x == 0., "{template} {look} {} {title_end} {top} {bottom}", tr.scale_x);
                assert!(c.keyframes.is_empty() && c.visual.crop == core::Crop::default() && c.visual.fill != Some(core::ClipFill::Cover));
                for (w, h) in [(1080_f64, 1920_f64), (1080., 1440.), (1920., 1080.)] {
                    let half = h.min(w * ih as f64 / iw as f64) * tr.scale_y / 2.;
                    assert!(tr.y.abs() + half <= h / 2. + 0.001);
                    if h == 1920. { assert!(tr.y - half > bottom); }
                }
            }
            for disabled in [true, false] {
                let mut hidden = p.clone();
                let track = hidden.tracks.iter_mut().find(|t| t.kind == TrackKind::Caption).unwrap();
                track.hidden = !disabled;
                for c in &mut track.clips { c.disabled = disabled; }
                hidden.tracks[0].clips[0].visual.transform = core::Transform::default();
                let before = hidden.clone();
                poster_layout(&mut hidden, &images[..paths.len()], &[]).unwrap();
                assert_eq!(hidden, before);
            }
        }
    }

    #[test]
    fn composed_batch_drafts_tile_the_main_track_and_mark_every_push_in() {
        let seed = 683;
        let mut r = Rng::new(seed);
        let lines = ["今天来看这台车", "空间很大", "油耗很低", "价格八万元", "欢迎到店试驾", "周末有活动", "支持分期", "电话预约"];
        let mut composed = 0;
        for case in 0..600 {
            let seconds = r.range(10, 120) as u32;
            let n = r.range(1, 30) as usize;
            let template = [BatchTemplate::Car, BatchTemplate::Shop, BatchTemplate::Product][r.below(3) as usize];
            let mut items: Vec<MediaItem> = (0..n)
                .map(|i| {
                    if r.below(2) == 0 {
                        item(&format!("/素材/{i}.jpg"), "image", None)
                    } else {
                        let d = match r.below(4) {
                            0 => r.range(33_334, 200_000),
                            1 => r.range(200_000, 3_000_000),
                            2 => r.range(3_000_000, 30_000_000),
                            _ => r.range(30_000_000, 400_000_000),
                        };
                        item(&format!("/素材/{i}.mp4"), "video", Some(d))
                    }
                })
                .collect();
            let logo = r.below(3) == 0;
            let music = r.below(2) == 0;
            if logo {
                items.push(item("/素材/标志.png", "image", None));
            }
            if music {
                items.push(item("/素材/配乐.mp3", "audio", Some(r.range(1_000_000, 200_000_000))));
            }
            let script: String = (0..r.range(1, 8) as usize).map(|i| format!("{}。", lines[i % lines.len()])).collect();
            let spec = BatchSpec {
                name: "批量".into(), paths: (0..n).map(|i| items[i].path.clone()).collect(), seconds, template,
                keep_frame: r.below(4) == 0, shop: "门店".into(), contact: String::new(),
                music: if music { "/素材/配乐.mp3".into() } else { String::new() }, script, voice: false, voice_id: String::new(),
                logo: if logo { "/素材/标志.png".into() } else { String::new() },
                intro: String::new(), outro: String::new(), font: String::new(), color: String::new(), subtitle_style: String::new(),
            };
            let input = format!("种子 {seed} 第 {case} 组：{seconds} 秒、{n} 个素材 {:?}、模板 {}、留边 {}、标志 {logo}、配乐 {music}",
                items.iter().take(n).map(|m| m.duration).collect::<Vec<_>>(), ["车", "店", "品"][template as usize], spec.keep_frame);
            let p = compose(&spec, &items, None, &[]).unwrap_or_else(|e| panic!("{input}：排不出来：{}", e.message));
            composed += 1;
            let total = Us::from(seconds) * SECOND;
            assert_eq!(core::duration(&p), total, "{input}");
            let main = p.tracks.iter().find(|t| t.main).unwrap();
            let mut at = 0;
            for (i, c) in main.clips.iter().enumerate() {
                assert_eq!(c.start, at, "{input}：片段 {} 跟前一段没接上", c.id.0);
                assert!(c.len() > 0, "{input}");
                at = c.end();
                if let Source::Video { duration: Some(d), .. } = &c.source {
                    assert!(0 <= c.src_in && c.src_in < c.src_out && c.src_out <= *d, "{input}：{} 入出点 {}..{} 超出素材 {d}", c.id.0, c.src_in, c.src_out);
                }
                if !c.keyframes.is_empty() {
                    assert!(matches_motion(&main.clips, i), "{input}：{}", c.id.0);
                    assert!(!spec.keep_frame, "{input}：留边却加了关键帧");
                    assert!(c.id.0.starts_with(AUTO_FRAME), "{input}：{} 带关键帧却没有批量标记", c.id.0);
                    assert!(c.keyframes.keys().all(|p| matches!(p, core::Prop::X | core::Prop::Y | core::Prop::ScaleX | core::Prop::ScaleY)), "{input}");
                    let t = &c.visual.transform;
                    assert!(c.visual.crop == core::Crop::default() && c.visual.mask.is_none() && c.visual.fill.is_none()
                        && (t.x, t.y, t.scale_x, t.scale_y, t.rotation) == (0., 0., 1., 1., 0.), "{input}：{} 自动推拉之外还动了别的", c.id.0);
                }
            }
            assert_eq!(at, total, "{input}：主轨没铺满");
            for t in p.tracks.iter().filter(|t| t.kind == TrackKind::Caption) {
                for c in &t.clips {
                    assert!(c.start >= 0 && c.end() <= total, "{input}：字幕 {}..{} 出了片子", c.start, c.end());
                }
            }
        }
        assert!(composed >= 500);
    }
}

#[cfg(test)]
mod props_shell_jobs {
    use super::*;

    fn spec(photo: &Path) -> BatchSpec {
        BatchSpec {
            name: "样车".into(), paths: vec![photo.display().to_string()], seconds: 30, template: BatchTemplate::Car, keep_frame: false,
            shop: String::new(), contact: String::new(), music: String::new(), script: "今天来看车。".into(), voice: false,
            voice_id: String::new(), logo: String::new(), intro: String::new(), outro: String::new(), font: String::new(),
            color: String::new(), subtitle_style: String::new(),
        }
    }

    #[test]
    fn every_limit_is_exact() {
        let dir = tempfile::Builder::new().prefix("batch-").tempdir().unwrap();
        let photo = dir.path().join("a.png");
        std::fs::write(&photo, b"").unwrap();
        let ok = spec(&photo);
        assert!(ok.validate().is_ok());
        let check = |what: &str, want: bool, s: &BatchSpec| assert_eq!(s.validate().is_ok(), want, "{what}");
        for secs in (0..=300u32).chain([u32::MAX]) {
            check(&format!("片长 {secs}"), (10..=120).contains(&secs), &BatchSpec { seconds: secs, ..spec(&photo) });
        }
        for n in 0..=100usize {
            check(&format!("标题 {n} 字"), (1..=80).contains(&n), &BatchSpec { name: "名".repeat(n), ..spec(&photo) });
            check(&format!("门店 {n} 字"), n <= 64, &BatchSpec { shop: "店".repeat(n), ..spec(&photo) });
            check(&format!("联系 {n} 字"), n <= 80, &BatchSpec { contact: "电".repeat(n), ..spec(&photo) });
        }
        for bad in ["   ", "名\n字", "\t", "a\u{7}"] {
            check(&format!("标题 {bad:?}"), false, &BatchSpec { name: bad.into(), ..spec(&photo) });
        }
        for n in 0..=62usize {
            check(&format!("话术 {n} 句"), (1..=yunxin_ai::tts::MAX_SENTENCES).contains(&n), &BatchSpec { script: "好。".repeat(n), ..spec(&photo) });
        }
        for n in [599usize, 600, 601] {
            check(&format!("话术 {n} 字"), n <= 600, &BatchSpec { script: format!("{}。", "车".repeat(n - 1)), ..spec(&photo) });
        }
        for n in 0..=101usize {
            check(&format!("素材 {n} 个"), (1..=100).contains(&n), &BatchSpec { paths: vec![photo.display().to_string(); n], ..spec(&photo) });
        }
        for (v, want) in [("", true), ("say:", true), ("say:Tingting", true), ("cloud:x", false), ("Say:x", false), (" say:x", false)] {
            check(&format!("配音 {v:?}"), want, &BatchSpec { voice_id: v.into(), ..spec(&photo) });
        }
        for n in [255usize, 256, 257] {
            check(&format!("配音 {n} 字节"), n <= 256, &BatchSpec { voice_id: format!("say:{}", "v".repeat(n - 4)), ..spec(&photo) });
        }
        for (c, want) in [("", true), ("#ACE810", true), ("#abc", false), ("ACE810", false), ("#ACE81", false), ("#ACE8100", false), ("#GGGGGG", false)] {
            check(&format!("颜色 {c:?}"), want, &BatchSpec { color: c.into(), ..spec(&photo) });
        }
    }

    #[test]
    fn misspelled_fields_are_refused() {
        let good = serde_json::json!({ "name": "样车", "paths": ["/a.png"], "seconds": 30, "template": "car", "keepFrame": false, "shop": "", "contact": "",
            "music": "", "script": "好。", "voice": false, "voiceId": "", "logo": "", "intro": "", "outro": "", "font": "", "color": "", "subtitleStyle": "" });
        assert!(serde_json::from_value::<BatchSpec>(good.clone()).is_ok());
        let keys: Vec<String> = good.as_object().unwrap().keys().cloned().collect();
        let mut n = 0;
        for k in &keys {
            let snake: String = k.chars().flat_map(|c| if c.is_uppercase() { vec!['_', c.to_ascii_lowercase()] } else { vec![c] }).collect();
            for bad in [k.to_uppercase(), snake, format!("{k}s"), k[..k.len() - 1].to_string(), format!(" {k}")] {
                if keys.contains(&bad) {
                    continue;
                }
                let mut v = good.clone();
                let val = v.as_object_mut().unwrap().remove(k).unwrap();
                v[&bad] = val.clone();
                assert!(serde_json::from_value::<BatchSpec>(v).is_err(), "{k} 写成 {bad:?} 也收了");
                let mut extra = good.clone();
                extra[&bad] = val;
                assert!(serde_json::from_value::<BatchSpec>(extra).is_err(), "多了个 {bad:?} 也收了");
                n += 1;
            }
        }
        for t in ["Car", "CAR", "cars", "", "shop ", "store"] {
            let mut v = good.clone();
            v["template"] = t.into();
            assert!(serde_json::from_value::<BatchSpec>(v).is_err(), "模板 {t:?} 也收了");
        }
        assert!(n >= 60, "{n}");
    }
}
