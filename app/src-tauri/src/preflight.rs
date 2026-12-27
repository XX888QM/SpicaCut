use crate::error::{CmdError, Res};
use crate::App;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use unicode_normalization::UnicodeNormalization;
use yunxin_ai::CancellationToken;
use yunxin_core::{duration, Clip, Project, Source, Track, TrackKind, Us, SECOND};
use yunxin_export::{Codec, FrameProducer, ProjectFrames, Resolution, Tools, VideoSettings};
use yunxin_render_text::{core_style, Fit, TextEngine};

mod output;
pub use output::scan_output;
#[cfg(test)]
mod tests;
#[cfg(target_os = "macos")]
mod vision;

static RUNNING: Mutex<()> = Mutex::new(());
static STOPPED: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static CHECKING_TEXT: LazyLock<Mutex<HashMap<String, CancellationToken>>> = LazyLock::new(Default::default);

pub fn cancel(run: &str) {
    if crate::projects::check_id(run).is_ok() {
        let mut stopped = STOPPED.lock().unwrap_or_else(|e| e.into_inner());
        stopped.push_front(run.into());
        stopped.truncate(32);
        drop(stopped);
        if let Some(token) = CHECKING_TEXT.lock().unwrap_or_else(|e| e.into_inner()).get(run) {
            token.cancel();
        }
    }
}

pub fn with_typo_cancel<T>(run: Option<&str>, work: impl FnOnce(CancellationToken) -> Res<T>) -> Res<T> {
    let token = CancellationToken::new();
    let Some(run) = run else { return work(token) };
    crate::projects::check_id(run)?;
    {
        let mut jobs = CHECKING_TEXT.lock().unwrap_or_else(|e| e.into_inner());
        check(run)?;
        if jobs.contains_key(run) {
            return Err(CmdError::busy("正在检查错别字"));
        }
        jobs.insert(run.to_owned(), token.clone());
    }
    let result = work(token);
    CHECKING_TEXT.lock().unwrap_or_else(|e| e.into_inner()).remove(run);
    check(run)?;
    result
}

fn check(run: &str) -> Res<()> {
    if STOPPED.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|s| s == run) {
        return Err(CmdError::new("cancelled", "已停止检查"));
    }
    Ok(())
}

#[derive(Debug, Serialize)]
struct Issue {
    kind: &'static str,
    at: Us,
    #[serde(skip_serializing_if = "Option::is_none")]
    end: Option<Us>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    boxes: Vec<[f64; 4]>,
}

#[derive(Default)]
struct Report {
    issues: Vec<Issue>,
    samples: usize,
    vision: usize,
    text_seen: bool,
    frame_text: String,
    quotes: HashMap<&'static str, (f64, Us)>,
}

impl Report {
    fn flag(&mut self, kind: &'static str, at: Us) {
        self.issues.push(Issue { kind, at, end: None, boxes: Vec::new() });
    }

    fn span(&mut self, kind: &'static str, at: Us, end: Us) {
        if let Some(last) = self.issues.last_mut().filter(|x| x.kind == kind && x.end == Some(at)) {
            last.end = Some(end);
        } else {
            self.issues.push(Issue { kind, at, end: Some(end), boxes: Vec::new() });
        }
    }

    fn finish(&mut self) {
        if self.issues.iter().any(|i| i.kind == "price") {
            self.flag("verifyQuote", 0);
        }
        self.issues.sort_by_key(|x| (x.at, x.kind));
        self.issues.dedup_by(|next, first| {
            if (next.at, next.kind) != (first.at, first.kind) {
                return false;
            }
            first.boxes.append(&mut next.boxes);
            true
        });
    }
}

fn begin(run: &str) -> Res<std::sync::MutexGuard<'static, ()>> {
    crate::projects::check_id(run)?;
    let guard = match RUNNING.try_lock() {
        Ok(g) => g,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(_) => return Err(CmdError::busy("另一项检查正在进行")),
    };
    check(run)?;
    Ok(guard)
}

pub fn scan(app: &App, id: &str, run: &str) -> Res<Value> {
    let _guard = begin(run)?;
    let dir = app.store.dir(id)?;
    let p = Arc::new(app.sessions.snapshot(id)?.project);
    let total = duration(&p);
    let mut report = Report::default();
    let fonts = [crate::models::font_dir(app.models.store())];
    let progress = |fraction: f64| {
        (app.emit)("preflight:progress", json!({"run":run, "progress":fraction}));
    };
    progress(0.01);
    if total > 0 {
        inspect(&mut report, &p, &dir, &fonts, run)?;
        progress(0.1);
        if let Ok(tools) = Tools::locate(Some(&app.exe_dir)) {
            audio(&mut report, &p, &dir, &tools, run, &progress)?;
            progress(0.45);
            frames(&mut report, p, &dir, &tools, &fonts, run, &progress)?;
        } else {
            report.flag("unavailable", 0);
        }
    }
    check(run)?;
    report.finish();
    progress(1.0);
    Ok(json!({"issues":report.issues, "samples":report.samples, "visionSamples":report.vision}))
}

fn caption_key(text: &str) -> String {
    let mut key = String::new();
    let mut chars = text.nfkc().flat_map(char::to_lowercase).peekable();
    while let Some(c) = chars.next() {
        let decimal = c == '.' && key.ends_with(|c: char| c.is_ascii_digit()) && chars.peek().is_some_and(char::is_ascii_digit);
        if c.is_alphanumeric() || "¥$€£".contains(c) || decimal {
            key.push(c);
        }
    }
    key
}

fn quote_flags(text: &str, at: Us, report: &mut Report) {
    static PRICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(concat!(
        r"(?:[¥$€£]|人民币|美元|欧元|英镑|USD|CNY|RMB|EUR|GBP|PRICE(?:IS)?",
        r"|(?:价格|售价|原价|现价|报价|到手价|[日周月年]租[金价]?|租金|租价|押金)(?:是|为)?(?:每[天日周月年])?)",
        r":?[¥$€£]?[0-9]+(?:\.[0-9]+)?[千万亿]?(?:人民币|美元|欧元|英镑|元|块钱?|RMB|CNY|USD|EUR|GBP)?",
        r"|(?:[0-9]+(?:\.[0-9]+)?[千万亿]?|[零〇一二两三四五六七八九十百千万亿]+)(?:人民币|美元|欧元|英镑|元|块钱?|RMB|CNY|USD|EUR|GBP)"
    )).unwrap());
    let priced: String = text.nfkc().filter(|c| !c.is_whitespace() && *c != ',').map(|c| c.to_ascii_uppercase()).collect();
    for price in PRICE.find_iter(&priced) {
        report.flag("price", at);
        let value = price.as_str();
        let currency = if value.contains('$') || value.contains("USD") || value.contains("美元") {
            "USD"
        } else if value.contains('£') || value.contains("GBP") || value.contains("英镑") {
            "GBP"
        } else if value.contains('€') || value.contains("EUR") || value.contains("欧元") {
            "EUR"
        } else {
            "CNY"
        };
        if let Some(amount) = yunxin_ai::facts::numbers(value).first().copied().filter(|n| n.is_finite()) {
            let (first, when) = *report.quotes.entry(currency).or_insert((amount, at));
            if amount != first {
                report.flag("quoteMismatch", when);
                report.flag("quoteMismatch", at);
            }
        }
    }
}

fn text_flags(text: &str, at: Us, report: &mut Report) {
    static PHONE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:^|[^0-9])(?:(?:\+?86)?1[3-9][0-9]{9}|0[0-9]{9,11}|400[0-9]{7}|\+1[0-9]{10})(?:$|[^0-9])").unwrap());
    static PLATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)[京津沪渝冀豫云辽黑湘皖鲁新苏浙赣鄂桂甘晋蒙陕吉闽贵粤青藏川宁琼][A-Z][A-Z0-9]{5,6}(?:$|[^A-Z0-9])").unwrap()
    });
    static CONTACT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)微信|电话|联系|扫码|客服|网址|wechat|https?://|www\.|\S+@\S+\.\S+").unwrap());
    let compact: String = text.nfkc().filter(|c| !c.is_whitespace() && !"-·()（）".contains(*c)).collect();
    if PHONE.is_match(&compact) {
        report.flag("phone", at);
    } else if CONTACT.is_match(&compact) {
        report.flag("contact", at);
    }
    quote_flags(text, at, report);
    if PLATE.is_match(&compact) {
        report.flag("plate", at);
    }
    report.text_seen |= !text.trim().is_empty();
    if text.trim().is_empty()
        || text.contains('\u{fffd}')
        || ["按装", "联糸", "价挌", "因该", "以经", "联络方试", "物美价谦", "欢迊", "优患价", "专属优恵"]
            .iter()
            .any(|term| text.contains(term))
    {
        report.flag("typo", at);
    }
}

fn inspect(report: &mut Report, p: &Project, dir: &Path, fonts: &[PathBuf], run: &str) -> Res<()> {
    let mut engine = None;
    let total = duration(p);
    let mut seen = HashSet::new();
    let mut pictures = Vec::new();
    let mut captions = false;
    for track in p.tracks.iter().filter(|t| !t.hidden) {
        for c in track.clips.iter().filter(|c| !c.disabled) {
            check(run)?;
            let at = c.start;
            if let Source::Cue(q) = &c.source {
                if c.end() > total {
                    report.flag("captionTail", at);
                }
                captions |= at < total && !q.text.trim().is_empty();
            }
            if at >= total {
                continue;
            }
            if track.kind == TrackKind::Audio && (!yunxin_core::query::track_audible(p, track) || c.audio.muted || c.audio.volume <= 0.0) {
                continue;
            }
            if track.kind == TrackKind::Video {
                pictures.push((at, c.end()));
            }
            if let Some(file) = c.source.path() {
                if !dir.join(file).is_file() {
                    report.flag("missing", at);
                }
                let key = (
                    file,
                    c.src_in,
                    c.src_out,
                    c.reverse,
                    match &c.source {
                        Source::Audio { stream, .. } => ("audio", stream.unwrap_or(0) as i64),
                        Source::Freeze { at, .. } => ("freeze", *at),
                        Source::Video { .. } => ("video", 0),
                        _ => ("image", 0),
                    },
                );
                if !seen.insert(key) {
                    report.flag("duplicate", at);
                }
            }
            let text = match &c.source {
                Source::Text(t) => {
                    if !t.text.trim().is_empty() {
                        report.flag("title", at);
                    }
                    &t.text
                }
                Source::Cue(q) => {
                    if let Some(second) = q.second.as_ref().filter(|s| !s.trim().is_empty()) {
                        text_flags(second, at, report);
                    }
                    &q.text
                }
                Source::Compound { .. } => {
                    report.flag("nested", at);
                    continue;
                }
                _ => continue,
            };
            text_flags(text, at, report);
            let layout = engine.get_or_insert_with(|| TextEngine::new(yunxin_engine::cover::fonts_of(fonts)));
            if unsafe_text(layout, p, track, c) {
                report.flag("unsafe", at);
            }
            if !c.keyframes.is_empty() {
                report.flag("moving", at);
            }
        }
    }
    if !captions {
        report.flag("noCaptions", 0);
    }
    if !pictures.is_empty() {
        pictures.sort_unstable();
        let mut covered = 0;
        for (start, end) in pictures.into_iter().chain([(total, total)]) {
            if start - covered >= p.stage.fps.frame_us().max(1) {
                report.span("gap", covered, start);
            }
            covered = covered.max(end);
        }
    }
    Ok(())
}

fn unsafe_text(engine: &mut TextEngine, p: &Project, track: &Track, c: &Clip) -> bool {
    let stage = (p.stage.width, p.stage.height);
    let mut tr = c.visual.transform.clone();
    let (w, h) = match &c.source {
        Source::Text(t) => {
            let mut style = core_style::text_style(&t.style, t.word_art.as_deref(), 1.0);
            style.runs = core_style::runs(&t.runs);
            let l = engine.layout(&t.text, &style, Fit { max: t.max_width.map(|x| x as f32 * stage.0 as f32), balance: false });
            (l.width, l.height)
        }
        Source::Cue(q) => {
            let cs = c.caption_style.as_ref().or(track.caption_style.as_ref()).cloned().unwrap_or_default();
            if tr == Default::default() {
                tr = cs.transform.clone();
            }
            let s = core_style::caption_style(&cs, stage, 1.0);
            let fit = Fit { max: Some(s.max_width * stage.0 as f32), balance: s.balance };
            let l = engine.layout(&q.text, &s.text, fit);
            if let Some(second) = q.second.as_ref().filter(|x| !x.trim().is_empty()) {
                let style = s.second.unwrap_or_else(|| yunxin_render_text::TextStyle { size: s.text.size * 0.6, ..s.text.clone() });
                let sub = engine.layout(second, &style, fit);
                (l.width.max(sub.width), l.height + sub.height + s.text.size * 0.15)
            } else {
                (l.width, l.height)
            }
        }
        _ => return false,
    };
    let (sin, cos) = tr.rotation.to_radians().sin_cos();
    let (x, y) = (w as f64 * tr.scale_x.abs(), h as f64 * tr.scale_y.abs());
    let crop = &c.visual.crop;
    tr.x.abs() + (cos.abs() * x + sin.abs() * y) * 0.5 > stage.0 as f64 * 0.45
        || tr.y.abs() + (sin.abs() * x + cos.abs() * y) * 0.5 > stage.1 as f64 * 0.45
        || crop.left + crop.right + crop.top + crop.bottom > 0.0
}

pub(crate) fn audio_window(p: &Project, from: Us, to: Us) -> Option<Project> {
    let mut q = Project::default();
    q.tracks.clear();
    let mut cost = 0i64;
    for track in p.tracks.iter().filter(|t| matches!(t.kind, TrackKind::Audio | TrackKind::Video) && yunxin_core::query::track_audible(p, t)) {
        let mut out = Track::new(track.id.clone(), track.kind);
        for clip in track
            .clips
            .iter()
            .filter(|c| !c.disabled && c.source.has_audio() && !c.audio.muted && c.audio.volume > 0.0 && c.start < to && c.end() > from)
        {
            let mut c = clip.clone();
            if c.len() > 30 * SECOND
                && c.speed.is_normal()
                && !c.reverse
                && c.audio.fade_in >= 0 && c.audio.fade_out >= 0
                && c.audio.fade_in.saturating_add(c.audio.fade_out) <= c.len()
                && c.audio.voice.is_none()
                && !c.audio.denoise
                && !c.keyframes.contains_key(&yunxin_core::Prop::Volume)
            {
                let head = (from - c.start).min(c.len() - c.audio.fade_out);
                let tail = (c.end() - to).min(c.len() - c.audio.fade_in);
                const STEP: Us = 125;
                if head >= c.audio.fade_in {
                    let head = head / STEP * STEP;
                    c.start += head;
                    c.src_in += head;
                    c.audio.fade_in = 0;
                }
                if tail >= c.audio.fade_out {
                    c.src_out -= tail / STEP * STEP;
                    c.audio.fade_out = 0;
                }
            }
            cost = cost.saturating_add(pcm_cost(&c));
            if cost > 300 * SECOND {
                return None;
            }
            out.clips.push(c);
        }
        if !out.clips.is_empty() {
            q.tracks.push(out);
        }
    }
    Some(q)
}

fn pcm_cost(c: &Clip) -> Us {
    let cost = c.src_len().max(c.len());
    match &c.source {
        Source::Compound { tracks } => {
            tracks.iter().flat_map(|t| &t.clips).filter(|c| c.source.has_audio()).fold(cost, |n, c| n.saturating_add(pcm_cost(c)))
        }
        _ => cost,
    }
}

fn audio(report: &mut Report, p: &Project, dir: &Path, tools: &Tools, run: &str, progress: &dyn Fn(f64)) -> Res<()> {
    let total = duration(p);
    let mut buf = vec![0.0f32; 2 * yunxin_export::SAMPLE_RATE as usize / 20];
    let mut cache = yunxin_export::AudioCache::default();
    let mut from = 0;
    let mut readable = HashMap::new();
    while from < total {
        check(run)?;
        let end = total.min(from + 30 * SECOND);
        let Some((q, mut mix)) =
            audio_window(p, from, end).and_then(|q| yunxin_export::build_mixer_cached(tools, &q, dir, &mut cache).ok().map(|m| (q, m)))
        else {
            report.span("audioFailed", from, end);
            from = end;
            continue;
        };
        let mut skipped = Vec::new();
        if mix.clips.len() < q.tracks.iter().map(|t| t.clips.len()).sum::<usize>() {
            for c in q.tracks.iter().flat_map(|t| &t.clips) {
                check(run)?;
                let Some(file) = c.source.path() else { continue };
                let valid = readable
                    .entry(file.to_owned())
                    .or_insert_with(|| yunxin_media::probe(tools, &dir.join(file)).ok().map(|info| info.audio.is_some()));
                if valid.is_none() || (*valid == Some(false) && matches!(c.source, Source::Audio { .. })) {
                    skipped.push((c.start, c.end()));
                }
            }
        }
        for at in (from..end).step_by(50_000) {
            check(run)?;
            let to = end.min(at + 50_000);
            if skipped.iter().any(|&(a, b)| a < to && b > at) {
                report.span("audioFailed", at, to);
                continue;
            }
            let n = ((to - at) * yunxin_export::SAMPLE_RATE as i64 / SECOND) as usize;
            let slice = &mut buf[..2 * n];
            mix.render(at * yunxin_export::SAMPLE_RATE as i64 / SECOND, slice);
            levels(report, slice, at, to);
        }
        from = end;
        progress(0.1 + 0.35 * from as f64 / total as f64);
    }
    finish_silence(report, total);
    Ok(())
}

fn levels(report: &mut Report, slice: &[f32], at: Us, to: Us) {
    let mut meter = crate::meters::Meter::default();
    meter.feed(slice);
    if let Some(levels) = meter.take() {
        let peak = levels.peak[0].max(levels.peak[1]);
        if peak < 0.001 {
            report.span("silence", at, to);
        }
        if peak >= 1.0 {
            report.span("clipping", at, to);
        }
    }
}

fn finish_silence(report: &mut Report, total: Us) {
    for issue in &mut report.issues {
        if issue.kind == "silence" && issue.at == 0 && issue.end == Some(total) {
            issue.kind = "allSilent";
        }
    }
    report.issues.retain(|x| x.kind != "silence" || x.end.unwrap_or(0) - x.at >= SECOND);
}

fn sample_indices(p: &Project) -> Vec<i64> {
    let fps = p.stage.fps;
    let total = duration(p);
    let mut indices = Vec::new();
    let step = (total / 240).max(250_000);
    for t in (0..total).step_by(step as usize) {
        indices.push(fps.frame_of(t));
    }
    let starts: Vec<_> = p
        .tracks
        .iter()
        .filter(|t| !t.hidden && t.kind == TrackKind::Video)
        .flat_map(|t| &t.clips)
        .filter(|c| !c.disabled)
        .map(|c| c.start)
        .collect();
    for &t in starts.iter().step_by(starts.len().div_ceil(120).max(1)) {
        let frame = fps.frame_of(t);
        let at = if fps.time_of(frame) < t { frame + 1 } else { frame };
        if fps.time_of(at) < total {
            indices.push(at);
        }
    }
    indices.sort_unstable();
    indices.dedup();
    indices
}

fn black(rgba: &[u8]) -> bool {
    let n = rgba.len() / 4;
    let limit = n / 50;
    n > 0 && rgba.chunks_exact(4).filter(|p| p[0].max(p[1]).max(p[2]) > 16).take(limit + 1).count() <= limit
}

fn recognize(image: &yunxin_render_text::Pixmap, at: Us, report: &mut Report) -> bool {
    report.frame_text.clear();
    #[cfg(target_os = "macos")]
    let got = vision::inspect(image, at, report);
    #[cfg(not(target_os = "macos"))]
    let got = { let _ = image; false };
    if got {
        report.vision += 1;
    } else {
        report.flag("visionFailed", at);
    }
    got
}

fn frames(report: &mut Report, p: Arc<Project>, dir: &Path, tools: &Tools, fonts: &[PathBuf], run: &str, progress: &dyn Fn(f64)) -> Res<()> {
    if !p.tracks.iter().any(|t| !t.hidden && t.kind.is_visual() && t.clips.iter().any(|c| !c.disabled)) {
        report.flag("noPicture", 0);
        return Ok(());
    }
    check(run)?;
    let Ok(gpu) = yunxin_render::Gpu::new() else {
        report.flag("frameFailed", 0);
        return Ok(());
    };
    let mut opts = VideoSettings::preset(Resolution::P480, 1, 1, 30);
    opts.fps = p.stage.fps;
    opts.codec = Codec::ProRes422Hq;
    let scale = 640.0 / p.stage.width.max(p.stage.height) as f64;
    let size = |n| ((n as f64 * scale / 2.0).round() as u32 * 2).max(2);
    (opts.width, opts.height) = (size(p.stage.width), size(p.stage.height));
    let mut image = yunxin_render_text::Pixmap::new(opts.width, opts.height).ok_or_else(|| CmdError::invalid("画面尺寸不对"))?;
    let indices = sample_indices(&p);
    let mut render = ProjectFrames::new(tools, &gpu, p, dir, &opts, fonts);
    let mut last_black = false;
    let mut last_failure = false;
    let mut vision_failed = false;
    for (idx, &index) in indices.iter().enumerate() {
        check(run)?;
        let at = opts.fps.time_of(index);
        progress(0.45 + 0.55 * idx as f64 / indices.len() as f64);
        if render.frame(index as u64, image.data_mut()).is_err() {
            if !last_failure {
                report.flag("frameFailed", at);
            }
            last_failure = true;
            last_black = false;
            continue;
        }
        last_failure = false;
        report.samples += 1;
        let is_black = black(image.data());
        if is_black && !last_black {
            report.flag("black", at);
        }
        last_black = is_black;
        if !is_black && !vision_failed && idx % indices.len().div_ceil(72) == 0 {
            check(run)?;
            vision_failed = !recognize(&image, at, report);
        }
    }
    if !render.warnings().is_empty() {
        report.flag("renderWarning", 0);
    }
    if report.vision == 0 && !vision_failed {
        report.flag("visionSkipped", 0);
    }
    Ok(())
}
