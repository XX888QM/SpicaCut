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
