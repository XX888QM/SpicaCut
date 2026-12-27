
use crate::session::{io_err, oops, Reply, Session};
use serde_json::json;
use std::path::{Path, PathBuf};
use yunxin_core::{Clip, Error, ErrorCode, Id, Project, Reporter, Result, Source, Track, Us};
use yunxin_vision::face::{FaceBox, FaceDetector};
pub use yunxin_draft_out::Extras as DraftExtras;

pub(crate) const NEST_DEPTH: usize = 16;

pub(crate) fn any_clip(tracks: &[Track], hit: &dyn Fn(&Clip) -> bool) -> bool {
    let mut pending = vec![tracks];
    while let Some(tracks) = pending.pop() {
        for c in tracks.iter().flat_map(|t| &t.clips) {
            if hit(c) {
                return true;
            }
            if let Source::Compound { tracks } = &c.source {
                pending.push(tracks);
            }
        }
    }
    false
}

fn hides_faces(c: &Clip) -> bool {
    c.face_mask.as_ref().is_some_and(|m| m.faces)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    lo: Us,
    hi: Us,
    lo_inc: bool,
    hi_inc: bool,
}

impl Span {
    fn half_open(lo: Us, hi: Us) -> Self {
        Span { lo, hi, lo_inc: true, hi_inc: false }
    }

    fn is_empty(self) -> bool {
        self.lo > self.hi || (self.lo == self.hi && !(self.lo_inc && self.hi_inc))
    }

    fn contains(self, t: Us) -> bool {
        (t > self.lo || (self.lo_inc && t == self.lo)) && (t < self.hi || (self.hi_inc && t == self.hi))
    }

    fn frame_range(self, start: Us, fps: yunxin_core::Fps, frames: u64) -> (u64, u64) {
        if self.is_empty() || frames == 0 {
            return (0, 0);
        }
        let mut lo = (fps.frame_of((self.lo - start).max(0)).max(0) as u64).min(frames);
        while lo > 0 && self.contains(start + fps.time_of(lo as i64 - 1)) {
            lo -= 1;
        }
        while lo < frames {
            let t = start + fps.time_of(lo as i64);
            if t > self.lo || (self.lo_inc && t == self.lo) {
                break;
            }
            lo += 1;
        }
        let mut hi = (fps.frame_of((self.hi - start).max(0)).max(0) as u64).min(frames);
        while hi < frames {
            let t = start + fps.time_of(hi as i64);
            if t > self.hi || (!self.hi_inc && t == self.hi) {
                break;
            }
            hi += 1;
        }
        while hi > lo {
            let t = start + fps.time_of(hi as i64 - 1);
            if t < self.hi || (self.hi_inc && t == self.hi) {
                break;
            }
            hi -= 1;
        }
        if lo >= hi {
            (lo, lo)
        } else {
            (lo, hi)
        }
    }
}

fn map_through_compound(c: &Clip, vis_a: Us, vis_b: Us, src_lo: Us, src_hi: Us, ma: Us, mb: Us, inner: Span) -> Option<Span> {
    let (lo, lo_inc) = if inner.lo < src_lo { (src_lo, true) } else { (inner.lo, inner.lo_inc) };
    let (hi, hi_inc) = if inner.hi > src_hi { (src_hi, true) } else { (inner.hi, inner.hi_inc) };
    let clipped = Span { lo, hi, lo_inc, hi_inc };
    if clipped.is_empty() {
        return None;
    }
    let (mut out_lo, mut out_lo_inc, mut out_hi, mut out_hi_inc) = if c.reverse {
        (
            yunxin_core::query::time_of_moment_ext(c, clipped.hi).clamp(vis_a, vis_b),
            clipped.hi_inc,
            yunxin_core::query::time_of_moment_ext(c, clipped.lo).clamp(vis_a, vis_b),
            clipped.lo_inc,
        )
    } else {
        (
            yunxin_core::query::time_of_moment_ext(c, clipped.lo).clamp(vis_a, vis_b),
            clipped.lo_inc,
            yunxin_core::query::time_of_moment_ext(c, clipped.hi).clamp(vis_a, vis_b),
            clipped.hi_inc,
        )
    };
    if inner.contains(ma) {
        out_lo = vis_a;
        out_lo_inc = true;
    }
    if inner.contains(mb) {
        out_hi = vis_b;
        out_hi_inc = false;
    }
    if out_lo < vis_a {
        out_lo = vis_a;
        out_lo_inc = true;
    }
    if out_hi >= vis_b {
        out_hi = vis_b;
        out_hi_inc = false;
    }
    let out = Span { lo: out_lo, hi: out_hi, lo_inc: out_lo_inc, hi_inc: out_hi_inc };
    (!out.is_empty()).then_some(out)
}

struct MaskedTarget<'a> {
    ancestors: Vec<(&'a Clip, Us, Us)>,
    leaf: &'a Clip,
    leaf_vis: (Us, Us),
    span: Span,
    deep_fallback: bool,
}

impl<'a> MaskedTarget<'a> {
    fn visible_at(&self, t: Us) -> Option<(Us, Us)> {
        let mut cur = t;
        for &(clip, vis_a, vis_b) in &self.ancestors {
            if cur < vis_a || cur >= vis_b {
                return None;
            }
            cur = yunxin_core::query::moment_ext(clip, cur);
        }
        if cur < self.leaf_vis.0 || cur >= self.leaf_vis.1 {
            return None;
        }
        Some((cur, yunxin_core::query::mask_moment(self.leaf, yunxin_core::query::moment_ext(self.leaf, cur))))
    }

    fn export_frame_range(&self, start: Us, fps: yunxin_core::Fps, frames: u64) -> (u64, u64) {
        let (mut lo, mut hi) = self.span.frame_range(start, fps, frames);
        if !self.ancestors.is_empty() {
            while lo > 0 && self.visible_at(start + fps.time_of(lo as i64 - 1)).is_some() {
                lo -= 1;
            }
            while lo < hi && self.visible_at(start + fps.time_of(lo as i64)).is_none() {
                lo += 1;
            }
            while hi < frames && self.visible_at(start + fps.time_of(hi as i64)).is_some() {
                hi += 1;
            }
            while hi > lo && self.visible_at(start + fps.time_of(hi as i64 - 1)).is_none() {
                hi -= 1;
            }
        }
        if lo >= hi { (lo, lo) } else { (lo, hi) }
    }

    fn first_uncovered(&self, start: Us, fps: yunxin_core::Fps, lo: u64, hi: u64, r: &Reporter) -> Result<Option<(Id, Us)>> {
        r.check()?;
        if self.deep_fallback || lo >= hi {
            return Ok(None);
        }
        if !hides_faces(self.leaf) {
            return Ok(None);
        }
        let covered = |m| yunxin_core::query::mask_regions(self.leaf, m, false).is_some();
        let eval = |idx: u64| -> Option<(Us, Us, Us)> {
            let t = start + fps.time_of(idx as i64);
            let (local_t, m) = self.visible_at(t)?;
            Some((t, local_t, m))
        };
        let is_covered = |idx: u64| -> bool { eval(idx).is_none_or(|(_, _, m)| covered(m)) };
        let is_risky = |local_t: Us, m: Us| -> bool {
            if covered(m) {
                return false;
            }
            let in_tr_handle = local_t < self.leaf.start || local_t >= self.leaf.end();
            !in_tr_handle || yunxin_core::query::mask_regions(self.leaf, m, true).is_none_or(<[_]>::is_empty)
        };

        let first_cov = is_covered(lo);
        let last_cov = hi - 1 == lo || is_covered(hi - 1);
        if first_cov && last_cov {
            return Ok(None);
        }

        let mut covered_at = lo;
        if !first_cov {
            let mut idx = lo;
            while idx < hi {
                if ((idx - lo) & 0xff) == 0 {
                    r.check()?;
                }
                if let Some((t, local_t, m)) = eval(idx) {
                    if covered(m) {
                        covered_at = idx;
                        break;
                    }
                    if is_risky(local_t, m) {
                        return Ok(Some((self.leaf.id.clone(), t)));
                    }
                }
                idx += 1;
            }
            if idx >= hi {
                return Ok(None);
            }
        }

        if !last_cov {
            let (mut a, mut b) = (covered_at, hi - 1);
            while a + 1 < b {
                let mid = a + (b - a) / 2;
                if is_covered(mid) {
                    a = mid;
                } else {
                    b = mid;
                }
            }
            let mut idx = b;
            while idx < hi {
                if ((idx - b) & 0xff) == 0 {
                    r.check()?;
                }
                if let Some((t, local_t, m)) = eval(idx) {
                    if is_risky(local_t, m) {
                        return Ok(Some((self.leaf.id.clone(), t)));
                    }
                }
                idx += 1;
            }
        }
        Ok(None)
    }
}

fn collect_masked_targets<'a>(tracks: &'a [Track]) -> Vec<MaskedTarget<'a>> {
    fn walk<'a>(
        tracks: &'a [Track],
        depth: usize,
        ancestors: &mut Vec<(&'a Clip, Us, Us)>,
        out: &mut Vec<MaskedTarget<'a>>,
    ) {
        for t in tracks.iter().filter(|t| !t.hidden && t.kind.is_visual()) {
            for (ci, c) in t.clips.iter().enumerate() {
                let Some((vis_a, vis_b)) = yunxin_core::query::clip_visible_span(t, ci) else { continue };
                if hides_faces(c) {
                    out.push(MaskedTarget {
                        ancestors: ancestors.clone(),
                        leaf: c,
                        leaf_vis: (vis_a, vis_b),
                        span: Span::half_open(vis_a, vis_b),
                        deep_fallback: false,
                    });
                    continue;
                }
                let Source::Compound { tracks: inner } = &c.source else { continue };
                if depth >= NEST_DEPTH {
                    out.push(MaskedTarget {
                        ancestors: ancestors.clone(),
                        leaf: c,
                        leaf_vis: (vis_a, vis_b),
                        span: Span::half_open(vis_a, vis_b),
                        deep_fallback: true,
                    });
                    continue;
                }
                let (src_lo, src_hi) = yunxin_core::query::clip_visible_source_span(t, ci).unwrap_or((c.src_in, c.src_out));
                let ma = yunxin_core::query::moment_ext(c, vis_a);
                let mb = yunxin_core::query::moment_ext(c, vis_b);
                let start_len = out.len();
                ancestors.push((c, vis_a, vis_b));
                walk(inner, depth + 1, ancestors, out);
                ancestors.pop();
                let mut write = start_len;
                for read in start_len..out.len() {
                    if let Some(mapped) = map_through_compound(c, vis_a, vis_b, src_lo, src_hi, ma, mb, out[read].span) {
                        out[read].span = mapped;
                        if write != read {
                            out.swap(write, read);
                        }
                        write += 1;
                    }
                }
                out.truncate(write);
            }
        }
    }
    let mut out = Vec::new();
    let mut ancestors = Vec::new();
    walk(tracks, 0, &mut ancestors, &mut out);
    out
}

pub(crate) fn has_any_mask(p: &Project, all: bool) -> bool {
    let hit = |c: &Clip| c.face_mask.is_some();
    any_clip(&p.tracks, &hit) || (all && p.timelines.iter().filter_map(|t| t.body.as_deref()).any(|b| any_clip(&b.tracks, &hit)))
}

pub fn masked_names(p: &Project, all: bool) -> Vec<String> {
    fn walk(tracks: &[Track], out: &mut Vec<String>) {
        for c in tracks.iter().flat_map(|t| &t.clips) {
            let name = yunxin_core::query::display_name(c);
            if c.face_mask.is_some() && !out.contains(&name) {
                out.push(name);
            }
            if let Source::Compound { tracks } = &c.source {
                walk(tracks, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.tracks, &mut out);
    if all {
        for b in p.timelines.iter().filter_map(|t| t.body.as_deref()) {
            walk(&b.tracks, &mut out);
        }
    }
    out
}

pub(crate) fn refuse_unmasked(p: &Project, masks_ok: bool, all: bool, collect: bool, what: &str) -> Result<()> {
    let names = masked_names(p, all);
    if names.is_empty() || masks_ok {
        return Ok(());
    }
    let copied = if collect { "；勾了拷素材，没打码的原视频也会整份拷过去" } else { "" };
    Err(Error::invalid(format!(
        "✗ 这几段打了码：{}。{what}没有打码，导过去这几段会露脸{copied}。没导：要用户自己点头才导",
        names.join("、")
    )))
}

fn staging_path(out: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(out.file_stem().unwrap_or_else(|| std::ffi::OsStr::new("成片")));
    name.push(".yx-check");
    if let Some(ext) = out.extension() {
        name.push(".");
        name.push(ext);
    }
    out.with_file_name(name)
}

fn drop_staged(tmp: &Path) {
    if tmp.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
        let _ = std::fs::remove_file(tmp);
    }
}

struct Staged<'a>(&'a Path);

impl Drop for Staged<'_> {
    fn drop(&mut self) {
        drop_staged(self.0);
    }
}

#[derive(Clone, Debug)]
pub struct ExportSpec {
    pub out: Option<PathBuf>,
    pub fps: Option<u32>,
    pub uhd: bool,
    pub loudness: Option<f64>,
    pub range: Option<(Us, Us)>,
}

impl Default for ExportSpec {
    fn default() -> Self {
        ExportSpec { out: None, fps: None, uhd: false, loudness: Some(-14.0), range: None }
    }
}

fn is_fatal_verify_issue(issue: &str, codec: yunxin_export::Codec) -> bool {
    if matches!(issue, "第一帧是黑的" | "最后一帧是黑的") {
        return false;
    }
    if !matches!(codec, yunxin_export::Codec::H264 | yunxin_export::Codec::Hevc)
        && issue.starts_with("色彩标记不是 BT.709 限定范围")
    {
        return false;
    }
    true
}

pub enum FaceCheck<'cfg, 'det> {
    Auto(&'cfg crate::Config),
    With(&'cfg crate::Config, Option<&'det mut dyn FaceDetector>),
}

fn masked_export_targets<'a>(
    tracks: &'a [Track],
    start: Us,
    fps: yunxin_core::Fps,
    frames: u64,
) -> Vec<(MaskedTarget<'a>, u64, u64)> {
    let mut out = Vec::new();
    for target in collect_masked_targets(tracks) {
        let (lo, hi) = target.export_frame_range(start, fps, frames);
        if lo < hi {
            out.push((target, lo, hi));
        }
    }
    out
}

fn first_uncovered_face_mask(
    targets: &[(MaskedTarget<'_>, u64, u64)],
    start: Us,
    fps: yunxin_core::Fps,
    r: &Reporter,
) -> Result<Option<(Id, Us)>> {
    r.check()?;
    for (target, lo, hi) in targets {
        if let Some(hit) = target.first_uncovered(start, fps, *lo, *hi, r)? {
            return Ok(Some(hit));
        }
    }
    Ok(None)
}

#[derive(Clone)]
pub struct FaceSource(pub std::sync::Arc<dyn Fn() -> Box<dyn FaceDetector> + Send + Sync>);

impl std::fmt::Debug for FaceSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FaceSource")
    }
}

pub(crate) fn detector_of(cfg: &crate::Config) -> Result<Box<dyn FaceDetector>> {
    match &cfg.face_detector {
        Some(f) => Ok((f.0)()),
        None => Ok(Box::new(cfg.yunet()?)),
    }
}

enum Det<'d> {
    Own(Box<dyn FaceDetector>),
    Lent(&'d mut dyn FaceDetector),
}

impl Det<'_> {
    fn get(&mut self) -> &mut dyn FaceDetector {
        match self {
            Det::Own(d) => &mut **d,
            Det::Lent(d) => &mut **d,
        }
    }
}

fn detector_for<'c, 'd>(face_check: FaceCheck<'c, 'd>, needed: bool, (when, verb): (&str, &str)) -> Result<(&'c crate::Config, Option<Det<'d>>)> {
    match face_check {
        FaceCheck::Auto(cfg) if needed => {
            let d = detector_of(cfg).map_err(|e| oops(format!("片子里有人脸打码，{when}要用人脸模型逐帧复查，现在用不了（{e}），所以没{verb}")))?;
            Ok((cfg, Some(Det::Own(d))))
        }
        FaceCheck::With(_, None) if needed => Err(oops(format!("片子里有人脸打码，{when}必须逐帧复查，没给找脸的工具就不{verb}"))),
        FaceCheck::Auto(cfg) => Ok((cfg, None)),
        FaceCheck::With(cfg, det) => Ok((cfg, det.map(Det::Lent))),
    }
}

#[allow(clippy::too_many_arguments)]
fn face_gate<'c, 'd>(
    p: &Project,
    start: Us,
    fps: yunxin_core::Fps,
    frames: std::ops::Range<u64>,
    out: &Path,
    what: &str,
    face_check: FaceCheck<'c, 'd>,
    r: &Reporter,
) -> Result<(Vec<(Id, u64, u64)>, &'c crate::Config, Option<Det<'d>>)> {
    let mut targets = masked_export_targets(&p.tracks, start, fps, frames.end);
    targets.retain(|(_, _, hi)| *hi > frames.start);
    let masked: Vec<_> = targets.iter().map(|(t, lo, hi)| (t.leaf.id.clone(), *lo, *hi)).collect();
    for (_, lo, _) in &mut targets {
        *lo = (*lo).max(frames.start);
    }
    if let Some((id, t)) = first_uncovered_face_mask(&targets, start, fps, r)? {
        return Err(Error::new(
            ErrorCode::Invalid,
            format!("✗ 人脸打码未覆盖全部可见画面，没有保存{what}（{}），请重新扫描人脸打码后再导出：{}（片子 {} 起）", out.display(), id, yunxin_core::fmt_time(t)),
        ));
    }
    let (cfg, det) = detector_for(face_check, !masked.is_empty(), ("导完", "导"))?;
    Ok((masked, cfg, det))
}

fn leak_error(thing: &str, kept: &str, out: &Path, leaks: &[(Id, usize, Us)]) -> Error {
    let first: Vec<String> = leaks.iter().take(12).map(|(id, k, t)| format!("{id} 第 {k} 帧（片子 {}）", yunxin_core::fmt_time(*t))).collect();
    Error::new(
        ErrorCode::Invalid,
        format!(
            "✗ 导出的{thing}里还能认出脸，没有保存{kept}（{}），请重新扫描人脸打码。共 {} 帧：{}{}",
            out.display(),
            leaks.len(),
            first.join("、"),
            if leaks.len() > 12 { " 等" } else { "" }
        ),
    )
}

struct Painted<S> {
    inner: S,
    tools: yunxin_media::Tools,
    dir: PathBuf,
    out: (u32, u32),
    ids: std::collections::HashSet<Id>,
    paint: Option<[u8; 4]>,
    sizes: std::collections::HashMap<String, Option<(u32, u32)>>,
    solids: std::collections::HashMap<(u32, u32, [u8; 4]), std::sync::Arc<yunxin_render::Image>>,
    missed: bool,
}

impl<S> Painted<S> {
    fn size_of(&mut self, path: &str) -> Option<(u32, u32)> {
        let (tools, dir, out) = (&self.tools, &self.dir, self.out);
        *self.sizes.entry(path.to_string()).or_insert_with(|| {
            let full = if Path::new(path).is_absolute() { PathBuf::from(path) } else { dir.join(path) };
            yunxin_media::Source::open(tools, &full).ok()?.info().video.as_ref().map(|v| v.fit_within(out.0, out.1))
        })
    }
}

impl<S: yunxin_render::Sources> yunxin_render::Sources for Painted<S> {
    fn frame(&mut self, gpu: &yunxin_render::Gpu, layer: &yunxin_core::Layer) -> Option<std::sync::Arc<yunxin_render::Image>> {
        let Some(c) = self.paint.filter(|_| self.ids.contains(&layer.clip)) else {
            let img = self.inner.frame(gpu, layer);
            self.missed |= img.is_none() && self.ids.contains(&layer.clip);
            return img;
        };
        let size = match &layer.source {
            Source::Video { path, .. } | Source::Freeze { path, .. } | Source::Image { path } => self.size_of(path),
            _ => None,
        };
        let Some((w, h)) = size else {
            self.missed = true;
            return None;
        };
        Some(self.solids.entry((w, h, c)).or_insert_with(|| std::sync::Arc::new(yunxin_render::Image::from_rgba8(gpu, w, h, &c.repeat((w * h) as usize), false))).clone())
    }
    fn image(&mut self, gpu: &yunxin_render::Gpu, path: &str) -> Option<std::sync::Arc<yunxin_render::Image>> {
        self.inner.image(gpu, path)
    }
    fn text_file(&mut self, path: &str) -> Option<String> {
        self.inner.text_file(path)
    }
    fn handles_anim(&self, layer: &yunxin_core::Layer, anim: &str) -> bool {
        self.inner.handles_anim(layer, anim)
    }
    fn matte(&mut self, gpu: &yunxin_render::Gpu, layer: &yunxin_core::Layer) -> Option<std::sync::Arc<yunxin_render::Image>> {
        self.inner.matte(gpu, layer)
    }
    fn face_points(&mut self, path: &str) -> Option<String> {
        self.inner.face_points(path)
    }
    fn font_file(&mut self, path: &str) -> Option<Vec<u8>> {
        self.inner.font_file(path)
    }
}

fn paintable(t: &MaskedTarget<'_>) -> bool {
    !t.deep_fallback && matches!(t.leaf.source, Source::Video { .. } | Source::Freeze { .. } | Source::Image { .. } | Source::Solid { .. })
}

fn recolor(tracks: &mut [Track], ids: &std::collections::HashSet<Id>, v: u8) {
    for c in tracks.iter_mut().flat_map(|t| t.clips.iter_mut()) {
        match &mut c.source {
            Source::Solid { color } if ids.contains(&c.id) => color.0 = [v, v, v, color.0[3]],
            Source::Compound { tracks } => recolor(tracks, ids, v),
            _ => {}
        }
    }
}

fn has_masked_id(c: &Clip, ids: &std::collections::HashSet<Id>) -> bool {
    if ids.contains(&c.id) {
        return true;
    }
    match &c.source {
        Source::Compound { tracks } => tracks
            .iter()
            .filter(|t| !t.hidden && t.kind.is_visual())
            .any(|t| t.clips.iter().any(|x| !x.disabled && has_masked_id(x, ids))),
        _ => false,
    }
}

fn isolate_masked(tracks: &mut [Track], ids: &std::collections::HashSet<Id>) {
    for t in tracks.iter_mut() {
        if t.hidden || !t.kind.is_visual() || t.kind == yunxin_core::TrackKind::Effect {
            continue;
        }
        if !t.clips.iter().any(|c| !c.disabled && has_masked_id(c, ids)) {
            t.hidden = true;
            continue;
        }
        for c in &mut t.clips {
            if c.disabled || ids.contains(&c.id) {
                continue;
            }
            if has_masked_id(c, ids) {
                if let Source::Compound { tracks: inner } = &mut c.source {
                    isolate_masked(inner, ids);
                }
            } else {
                let len = c.len();
                c.source = Source::Solid { color: yunxin_core::Color([0, 0, 0, 0]) };
                c.src_in = 0;
                c.src_out = len;
                c.speed = yunxin_core::Speed::default();
                c.reverse = false;
                c.visual = Default::default();
                c.keyframes.clear();
                c.face_mask = None;
                c.steady = None;
                c.matte.clear();
                c.face_points = None;
            }
        }
    }
}

fn masked_needs_isolated(ls: &[yunxin_core::Layer], ids: &std::collections::HashSet<Id>) -> (bool, bool) {
    let mut any_masked = false;
    let mut needs = false;
    for l in ls {
        let (child_masked, child_needs) = masked_needs_isolated(&l.children, ids);
        let is_masked = ids.contains(&l.clip) || child_masked;
        any_masked |= is_masked;
        needs |= child_needs;
        if is_masked && (!plain_color(&l.visual) || !l.visual.effects.is_empty()) {
            needs = true;
        }
    }
    (any_masked, needs)
}

fn centered_rect((ow, oh): (u32, u32), (pw, ph): (u32, u32)) -> [f64; 4] {
    let (ow, oh, pw, ph) = (ow as f64, oh as f64, pw.max(1) as f64, ph.max(1) as f64);
    [(ow - pw) / 2.0, (oh - ph) / 2.0, pw, ph]
}



fn plain_color(v: &yunxin_core::Visual) -> bool {
    v.adjust == Default::default() && v.hsl.is_plain() && v.curves.is_plain() && v.wheels.is_plain() && v.filter.is_none() && v.lut.is_none() && v.legacy_filter.is_empty()
}

fn plain_words(c: &Clip, track: &Track) -> bool {
    let v = &c.visual;
    let quiet = v.blend == yunxin_core::BlendMode::Normal && v.backdrop_blur <= 0.0 && v.effects.is_empty() && v.anim == Default::default() && c.face_mask.is_none();
    quiet
        && match &c.source {
            Source::Text(_) => true,
            Source::Cue(_) => c.caption_style.as_ref().or(track.caption_style.as_ref()).is_none_or(|cs| cs.anim == Default::default()),
            _ => false,
        }
}

fn without_plain_words(tracks: &mut [Track]) {
    for t in tracks.iter_mut() {
        let keep: Vec<bool> = t.clips.iter().map(|c| !plain_words(c, t)).collect();
        let mut k = keep.iter();
        t.clips.retain(|_| *k.next().unwrap_or(&true));
        for c in &mut t.clips {
            if let Source::Compound { tracks } = &mut c.source {
                without_plain_words(tracks);
            }
        }
    }
}

fn layout_of(p: &Project, t: Us, ids: &std::collections::HashSet<Id>) -> Option<String> {
    fn clean(l: &mut yunxin_core::Layer, ids: &std::collections::HashSet<Id>) -> Option<bool> {
        if l.visual.blend != yunxin_core::BlendMode::Normal || l.transition.is_some() || !l.anims.is_empty() || !l.visual.effects.is_empty() || l.matte.is_some() || l.steady.is_some() {
            return None;
        }
        if !matches!(l.source, Source::Video { .. } | Source::Freeze { .. } | Source::Image { .. } | Source::Solid { .. } | Source::Compound { .. }) {
            return None;
        }
        let mut masked = ids.contains(&l.clip);
        for c in &mut l.children {
            masked |= clean(c, ids)?;
        }
        if masked && !plain_color(&l.visual) {
            return None;
        }
        (l.source_time, l.local, l.mosaic_cell) = (0, 0, 0.0);
        l.mosaic.clear();
        Some(masked)
    }
    if p.stage.motion_blur.is_some() {
        return None;
    }
    let mut layers = yunxin_core::layers_at(p, t);
    for l in &mut layers {
        clean(l, ids)?;
    }
    serde_json::to_string(&layers).ok()
}

pub(crate) fn mosaic_rgba(gpu: &yunxin_render::Gpu, comp: &mut yunxin_render::Compositor, rgba: &[u8], (w, h): (u32, u32), regions: &[yunxin_core::MaskRegion], cell: f32) -> Result<Vec<u8>> {
    if regions.is_empty() {
        return Ok(rgba.to_vec());
    }
    let image = yunxin_render::Image::from_rgba8(gpu, w, h, rgba, false);
    let mut layer = yunxin_render::Layer::new(yunxin_render::Source::Image(&image), [w as f32, h as f32], [w as f32 / 2.0, h as f32 / 2.0]);
    layer.regions = regions
        .iter()
        .map(|g| yunxin_render::Region { rect: [g.x as f32, g.y as f32, g.w as f32, g.h as f32], ellipse: g.oval, feather: 0.0, kind: yunxin_render::RegionKind::Mosaic(cell.max(1.0)) })
        .collect();
    comp.render(&yunxin_render::Frame::new(w, h).with(layer)).map_err(|e| oops(format!("打码画不出来：{e}")))?;
    comp.read_rgba().map_err(|e| oops(format!("打码画不出来：{e}")))
}

struct Painting {
    renderer: yunxin_render::ProjectRenderer,
    src: yunxin_templates::gpu::TemplateSources<Painted<yunxin_export::MediaSources>>,
    looks: [Project; 6],
    size: (u32, u32),
    alpha: bool,
    ids: std::collections::HashSet<Id>,
    footprint: Option<(String, Vec<bool>)>,
    watch: Option<yunxin_vision::face::Watch>,
    watch_at: Option<Us>,
    shots: usize,
    at: Option<Us>,
    closes: usize,
}

impl Painting {
    fn shot(&mut self, which: usize, t: Us) -> Option<Vec<u8>> {
        self.shots += 1;
        if self.at.replace(t) != Some(t) {
            self.src.inner.inner.end_frame();
            self.closes += 1;
        }
        let (black, white) = (Some([0, 0, 0, 255]), Some([255, 255, 255, 255]));
        self.src.inner.paint = [None, black, white, black, white, None][which];
        let drawn = self.renderer.render_at(&self.looks[which], t, self.size, &mut self.src).is_ok();
        let lost = self.src.error.take().is_some() | self.src.inner.inner.error.take().is_some() | std::mem::take(&mut self.src.inner.missed);
        if !drawn || lost {
            return None;
        }
        let mut rgba = self.renderer.compositor().read_rgba().ok()?;
        if self.alpha || which == 5 {
            yunxin_export::unpremultiply(&mut rgba);
        }
        if which == 5 {
            for p in rgba.chunks_exact_mut(4) {
                p[3] = 255;
            }
        }
        Some(rgba)
    }
}

pub(crate) struct Painter<'a> {
    p: &'a Project,
    dir: &'a Path,
    fonts: &'a [PathBuf],
    ffmpeg: Option<&'a Path>,
    fps: yunxin_core::Fps,
    targets: Vec<MaskedTarget<'a>>,
    ready: Option<Option<Painting>>,
    pub(crate) cover_first: bool,
    alpha: bool,
}

impl<'a> Painter<'a> {
    pub(crate) fn new(p: &'a Project, dir: &'a Path, fonts: &'a [PathBuf], ffmpeg: Option<&'a Path>, fps: yunxin_core::Fps) -> Self {
        Painter { p, dir, fonts, ffmpeg, fps, targets: collect_masked_targets(&p.tracks), ready: None, cover_first: false, alpha: false }
    }

    fn build(&self) -> Option<Painting> {
        let gpu = yunxin_render::Gpu::new().ok()?;
        let tools = yunxin_media::Tools::locate(self.ffmpeg).ok()?;
        let (sw, sh) = (self.p.stage.width.max(2) as f64, self.p.stage.height.max(2) as f64);
        let k = (1280.0 / sw.max(sh)).min(1.0);
        let even = |v: f64| ((v / 2.0).round() as u32 * 2).max(2);
        let size = (even(sw * k), even(sh * k));
        let ids: std::collections::HashSet<Id> = self.targets.iter().filter(|t| paintable(t)).map(|t| t.leaf.id.clone()).collect();
        let painted = |v: u8| {
            let mut q = self.p.clone();
            recolor(&mut q.tracks, &ids, v);
            q
        };
        let bare = |mut q: Project| {
            without_plain_words(&mut q.tracks);
            q
        };
        let mut iso = self.p.clone();
        iso.stage.background = yunxin_core::Background::Color { color: yunxin_core::Color([0, 0, 0, 0]) };
        isolate_masked(&mut iso.tracks, &ids);
        let mut looks = [self.p.clone(), painted(0), painted(255), bare(painted(0)), bare(painted(255)), iso];
        if self.alpha {
            for p in &mut looks {
                p.stage.background = yunxin_core::Background::Color { color: yunxin_core::Color([0; 4]) };
            }
        }
        let mut renderer = yunxin_render::ProjectRenderer::new(&gpu, crate::cover::fonts_of(self.fonts));
        renderer.set_frame_rate(Some(self.fps));
        let inner = Painted {
            inner: yunxin_export::MediaSources::new(&tools, self.dir, size),
            tools,
            dir: self.dir.to_path_buf(),
            out: size,
            ids: ids.clone(),
            paint: None,
            sizes: Default::default(),
            solids: Default::default(),
            missed: false,
        };
        let src = yunxin_templates::gpu::TemplateSources::new(inner, &gpu, crate::cover::fonts_of(self.fonts), self.dir, size);
        Some(Painting { renderer, src, looks, size, alpha: self.alpha, ids, footprint: None, watch: None, watch_at: None, shots: 0, at: None, closes: 0 })
    }

    pub(crate) fn elsewhere(&mut self, t: Us, faces: &[FaceBox], placed: ((u32, u32), (u32, u32)), det: &mut dyn FaceDetector) -> bool {
        self.check_origin_rect(t, faces, placed.0, centered_rect(placed.0, placed.1), det, None)
    }

    fn check_origin_rect(&mut self, t: Us, faces: &[FaceBox], (ow, oh): (u32, u32), rect: [f64; 4], det: &mut dyn FaceDetector, doubts: Option<&mut Vec<FaceBox>>) -> bool {
        if faces.is_empty() {
            return true;
        }
        if !rect.iter().all(|v| v.is_finite()) || rect[2] <= 0.0 || rect[3] <= 0.0 {
            return false;
        }
        if self.targets.iter().any(|x| !paintable(x) && x.visible_at(t).is_some()) {
            return false;
        }
        if self.ready.is_none() {
            self.ready = Some(self.build());
        }
        let p = self.p;
        let Some(Some(pt)) = self.ready.as_mut() else { return false };
        let (rw, rh) = (pt.size.0 as f64, pt.size.1 as f64);
        let (ow, oh) = (ow as f64, oh as f64);
        let sx = |x: f64| (x * ow - rect[0]) / rect[2] * rw;
        let sy = |y: f64| (y * oh - rect[1]) / rect[3] * rh;
        let ovals: Vec<Vec<usize>> = faces
            .iter()
            .map(|f| {
                let (cx, cy) = (sx(f.x + f.w / 2.0), sy(f.y + f.h / 2.0));
                let (ax, ay) = ((sx(f.x + f.w) - sx(f.x)) / 2.0 + 2.0, (sy(f.y + f.h) - sy(f.y)) / 2.0 + 2.0);
                let (x0, x1) = ((cx - ax).floor().max(0.0) as usize, (cx + ax).ceil().clamp(0.0, rw) as usize);
                let (y0, y1) = ((cy - ay).floor().max(0.0) as usize, (cy + ay).ceil().clamp(0.0, rh) as usize);
                (y0..y1)
                    .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                    .filter(|&(x, y)| ((x as f64 + 0.5 - cx) / ax).powi(2) + ((y as f64 + 0.5 - cy) / ay).powi(2) <= 1.0)
                    .map(|(x, y)| y * rw as usize + x)
                    .collect()
            })
            .collect();
        if ovals.iter().any(Vec::is_empty) {
            return false;
        }
        let same = |a: &[u8], b: &[u8], i: usize| a[i * 4..i * 4 + 4] == b[i * 4..i * 4 + 4];

        let mut steady = false;
        if let Some(sig) = layout_of(&pt.looks[3], t, &pt.ids) {
            if pt.footprint.as_ref().is_none_or(|f| f.0 != sig) {
                let (Some(b), Some(w)) = (pt.shot(3, t), pt.shot(4, t)) else { return false };
                pt.footprint = Some((sig, (0..b.len() / 4).map(|i| !same(&b, &w, i)).collect()));
                pt.watch = None;
                pt.watch_at = None;
            }
            let mark = &pt.footprint.as_ref().unwrap().1;
            if ovals.iter().flatten().all(|&i| !mark[i]) {
                return true;
            }
            steady = true;
        }
        let Some(a) = pt.shot(0, t) else { return false };
        let mut complete = pt.renderer.warnings().is_empty();
        let Some(b) = pt.shot(1, t) else { return false };
        complete &= pt.renderer.warnings().is_empty();
        let Some(w) = pt.shot(2, t) else { return false };
        complete &= pt.renderer.warnings().is_empty();
        if ovals.iter().flatten().all(|&i| same(&a, &b, i) && same(&w, &b, i)) {
            return true;
        }
        fn normal(ls: &[yunxin_core::Layer]) -> bool {
            ls.iter().all(|l| l.visual.blend == yunxin_core::BlendMode::Normal && normal(&l.children))
        }
        let layers = yunxin_core::layers_at(p, t);
        if !normal(&layers) {
            return false;
        }
        let (rw, rh) = (pt.size.0 as usize, pt.size.1 as usize);
        if let Some(doubts) = doubts {
            if complete && b.chunks_exact(4).all(|p| p == [0, 0, 0, 255]) && w.iter().all(|&v| v == 255) {
                if yunxin_vision::face::faces_in(&a, rw, rh, det).is_ok_and(|f| f.is_empty()) {
                    doubts.extend_from_slice(faces);
                }
                return false;
            }
        }
        let mut seen: Vec<FaceBox> = vec![];
        let others = faces.iter().all(|f| {
            let me = FaceBox { x: sx(f.x) / rw as f64, y: sy(f.y) / rh as f64, w: (sx(f.x + f.w) - sx(f.x)) / rw as f64, h: (sy(f.y + f.h) - sy(f.y)) / rh as f64, conf: 0.0 };
            let known = |seen: &[FaceBox]| seen.iter().any(|g| yunxin_vision::face::track::iou(g, &me) > 0.3);
            if known(&seen) {
                return true;
            }
            let (x0, x1) = (sx(f.x - f.w / 2.0).floor().max(0.0) as usize, (sx(f.x + f.w * 1.5).ceil() as usize).min(rw));
            let (y0, y1) = (sy(f.y - f.h / 2.0).floor().max(0.0) as usize, (sy(f.y + f.h * 1.5).ceil() as usize).min(rh));
            if x1 <= x0 + 8 || y1 <= y0 + 8 {
                return false;
            }
            let (cw, ch) = (x1 - x0, y1 - y0);
            let mut crop = Vec::with_capacity(cw * ch * 4);
            for y in y0..y1 {
                crop.extend_from_slice(&b[(y * rw + x0) * 4..(y * rw + x1) * 4]);
            }
            let (lo, hi) = crop.chunks_exact(4).flat_map(|q| q[..3].iter().copied()).fold((255u8, 0u8), |(lo, hi), v| (lo.min(v), hi.max(v)));
            if hi <= lo.saturating_add(16) {
                return false;
            }
            for q in crop.chunks_exact_mut(4) {
                for v in &mut q[..3] {
                    *v = ((*v - lo) as u32 * 255 / (hi - lo) as u32) as u8;
                }
            }
            for look in [yunxin_vision::face::faces_quick, yunxin_vision::face::faces_in] {
                let Ok(got) = look(&crop, cw, ch, det) else { return false };
                seen.extend(got.iter().map(|g| FaceBox { x: (x0 as f64 + g.x * cw as f64) / rw as f64, y: (y0 as f64 + g.y * ch as f64) / rh as f64, w: g.w * cw as f64 / rw as f64, h: g.h * ch as f64 / rh as f64, conf: g.conf }));
                if known(&seen) {
                    return true;
                }
            }
            false
        });
        if !others {
            return false;
        }
        let needs_iso = masked_needs_isolated(&layers, &pt.ids).1
            || layers.iter().any(|l| matches!(l.source, Source::Effect { .. }));
        let (own, used_iso) = if needs_iso {
            let Some(iso) = pt.shot(5, t) else { return false };
            (iso, true)
        } else {
            let mut own = vec![0u8; a.len()];
            let mut ok = true;
            for i in 0..a.len() / 4 {
                for c in 0..3 {
                    let k = i * 4 + c;
                    let (span, got) = (w[k] as i32 - b[k] as i32, a[k] as i32 - b[k] as i32);
                    if got < 0 || got > span {
                        ok = false;
                        break;
                    }
                    own[k] = if span > 0 { (got * 255 / span) as u8 } else { 0 };
                }
                if !ok {
                    break;
                }
                own[i * 4 + 3] = 255;
            }
            if ok {
                (own, false)
            } else {
                let Some(iso) = pt.shot(5, t) else { return false };
                (iso, true)
            }
        };
        let own_clean = if steady && !used_iso {
            let step = self.fps.time_of(1).max(1);
            if pt.watch_at.is_some_and(|prev| t < prev || t - prev > step * 2) {
                pt.watch = None;
            }
            pt.watch_at = Some(t);
            let watch = pt.watch.get_or_insert_with(|| yunxin_vision::face::Watch::new(rw, rh, det));
            watch.faces(&own, det).is_ok_and(|f| f.is_empty())
        } else {
            yunxin_vision::face::faces_in(&own, rw, rh, det).is_ok_and(|f| f.is_empty())
        };
        if !own_clean {
            return false;
        }
        let vx0 = ((0.0 - rect[0]) / rect[2] * rw as f64).floor().clamp(0.0, rw as f64) as usize;
        let vx1 = ((ow - rect[0]) / rect[2] * rw as f64).ceil().clamp(0.0, rw as f64) as usize;
        let vy0 = ((0.0 - rect[1]) / rect[3] * rh as f64).floor().clamp(0.0, rh as f64) as usize;
        let vy1 = ((oh - rect[1]) / rect[3] * rh as f64).ceil().clamp(0.0, rh as f64) as usize;
        if (vx0 > 0 || vx1 < rw || vy0 > 0 || vy1 < rh) && vx1 >= vx0 + 16 && vy1 >= vy0 + 16 {
            let (cw, ch) = (vx1 - vx0, vy1 - vy0);
            let mut view = Vec::with_capacity(cw * ch * 4);
            for y in vy0..vy1 {
                view.extend_from_slice(&own[(y * rw + vx0) * 4..(y * rw + vx1) * 4]);
            }
            if !yunxin_vision::face::faces_in(&view, cw, ch, det).is_ok_and(|f| f.is_empty()) {
                return false;
            }
        }
        true
    }
}

pub struct StillGate<'a, 'd> {
    p: &'a Project,
    face: Option<FaceCheck<'a, 'd>>,
    det: Option<Det<'d>>,
    painter: Painter<'a>,
}

impl<'a, 'd> StillGate<'a, 'd> {
    pub fn new(p: &'a Project, dir: &'a Path, font_dirs: &'a [PathBuf], face_check: FaceCheck<'a, 'd>) -> Self {
        let cfg: &'a crate::Config = match &face_check {
            FaceCheck::Auto(c) | FaceCheck::With(c, _) => *c,
        };
        let ffmpeg = cfg.ffmpeg_dir.as_deref();
        StillGate { p, face: Some(face_check), det: None, painter: Painter::new(p, dir, font_dirs, ffmpeg, p.stage.fps) }
    }

    pub fn check(&mut self, at: Us, rgba: &[u8], size: (u32, u32), pic: (u32, u32), r: &Reporter) -> Result<()> {
        self.inspect_rect(at, rgba, size, centered_rect(size, pic), r, None)
    }

    pub(crate) fn check_rect(&mut self, at: Us, rgba: &[u8], size: (u32, u32), rect: [f64; 4], r: &Reporter) -> Result<()> {
        self.inspect_rect(at, rgba, size, rect, r, None)
    }

    pub(crate) fn checks_faces_at(&self, at: Us) -> bool {
        self.painter.targets.iter().any(|t| {
            let (lo, hi) = t.export_frame_range(at, self.p.stage.fps, 1);
            lo < hi
        })
    }

    pub(crate) fn check_thumbnail(&mut self, at: Us, rgba: &mut [u8], size: (u32, u32), r: &Reporter) -> Result<bool> {
        let mut doubts = Vec::new();
        let Err(error) = self.inspect_rect(at, rgba, size, centered_rect(size, size), r, Some(&mut doubts)) else { return Ok(false) };
        let Some(det) = self.det.as_mut() else { return Err(error) };
        if doubts.is_empty() || !yunxin_vision::face::cover_preview_doubts(rgba, size.0 as usize, size.1 as usize, &doubts, det.get())? {
            return Err(error);
        }
        self.check(at, rgba, size, size, r)?;
        Ok(true)
    }

    fn inspect_rect(&mut self, at: Us, rgba: &[u8], size: (u32, u32), rect: [f64; 4], r: &Reporter, doubts: Option<&mut Vec<FaceBox>>) -> Result<()> {
        let fps = self.p.stage.fps;
        let targets = masked_export_targets(&self.p.tracks, at, fps, 1);
        if targets.is_empty() {
            return Ok(());
        }
        if let Some((id, t)) = first_uncovered_face_mask(&targets, at, fps, r)? {
            return Err(Error::new(ErrorCode::Invalid, format!("✗ 人脸打码没盖住这一刻的画面，没有出图，请重新扫描人脸打码后再出：{id}（片子 {}）", yunxin_core::fmt_time(t))));
        }
        if self.det.is_none() {
            let face = self.face.take().ok_or_else(|| oops("找脸的工具装不上，没有出图"))?;
            self.det = detector_for(face, true, ("出图前", "出图"))?.1;
        }
        let det = self.det.as_mut().map(Det::get).ok_or_else(|| oops("找脸的工具装不上，没有出图"))?;
        let faces = yunxin_vision::face::faces_in(rgba, size.0 as usize, size.1 as usize, det)?;
        let doubts = doubts.filter(|_| targets.iter().all(|(t, _, _)| {
            paintable(t) && t.leaf.face_mask.as_ref().is_some_and(|m| m.faces && m.ok && m.leaks.is_empty())
                && t.visible_at(at).is_some_and(|(_, m)| yunxin_core::query::mask_regions(t.leaf, m, false).is_some())
        }));
        if self.painter.check_origin_rect(at, &faces, size, rect, det, doubts) {
            return Ok(());
        }
        let ids: Vec<String> = targets.iter().map(|(t, _, _)| t.leaf.id.to_string()).collect();
        Err(Error::new(
            ErrorCode::Invalid,
            format!("✗ 出去的画面里还能认出脸，没有出图（片子 {}，打了码的片段：{}），请重新扫描人脸打码", yunxin_core::fmt_time(at), ids.join("、")),
        ))
    }

    pub fn check_file(&mut self, at: Us, file: &Path, pic: (u32, u32), r: &Reporter) -> Result<()> {
        let png = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"));
        let (w, h, rgba) = if png { yunxin_render::harness::read_png(file) } else { yunxin_render::harness::read_image_any(file) }
            .map_err(|e| oops(format!("出的图读不回来复查（{}）：{}", file.display(), e.0)))?;
        self.check(at, &rgba, (w, h), pic, r)
    }

    pub(crate) fn check_file_rect(&mut self, at: Us, file: &Path, rect: [f64; 4], r: &Reporter) -> Result<()> {
        let png = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"));
        let (w, h, rgba) = if png { yunxin_render::harness::read_png(file) } else { yunxin_render::harness::read_image_any(file) }
            .map_err(|e| oops(format!("出的图读不回来复查（{}）：{}", file.display(), e.0)))?;
        self.check_rect(at, &rgba, (w, h), rect, r)
    }
}

type ConfigSource = std::sync::Arc<dyn Fn() -> crate::Config + Send + Sync>;
static FACE_CONFIG: std::sync::RwLock<Option<ConfigSource>> = std::sync::RwLock::new(None);

pub fn use_face_config(source: ConfigSource) {
    *FACE_CONFIG.write().unwrap_or_else(|e| e.into_inner()) = Some(source);
}

pub fn face_config() -> crate::Config {
    let got = FACE_CONFIG.read().unwrap_or_else(|e| e.into_inner()).clone();
    got.map_or_else(crate::Config::from_env, |f| f())
}

#[allow(clippy::too_many_arguments)]
pub fn export_gif_checked(
    p: &Project,
    dir: &Path,
    from: Us,
    to: Us,
    out: &Path,
    font_dirs: &[PathBuf],
    o: &yunxin_export::GifOptions,
    face_check: FaceCheck<'_, '_>,
    r: &Reporter,
) -> Result<()> {
    let fps = o.fps.unwrap_or(yunxin_export::GIF_FPS).max(1);
    let rate = yunxin_core::Fps::new(fps, 1);
    let to = to.min(yunxin_core::duration(p));
    let frames = (((to - from).max(0) as f64 * fps as f64 / 1e6).round() as u64).max(1);
    let (masked, cfg, mut det) = face_gate(p, from, rate, 0..frames, out, "动图", face_check, r)?;
    let gif_err = |e: yunxin_export::ExportError| match e {
        yunxin_export::ExportError::Invalid(m) => Error::invalid(m),
        e => export_err(e),
    };
    let Some(det) = det.as_mut().map(Det::get) else {
        return yunxin_export::export_gif_with(p, dir, from, to, out, font_dirs, o, r).map_err(gif_err);
    };
    if out.symlink_metadata().is_ok() {
        return Err(oops(format!("目标文件已存在，不会覆盖：{}", out.display())));
    }
    let tmp = staging_path(out);
    if tmp.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(oops(format!("导出要用的临时位置被一个文件夹占了：{}", tmp.display())));
    }
    yunxin_export::export_gif_with(p, dir, from, to, &tmp, font_dirs, o, r).map_err(gif_err)?;
    let _staged = Staged(&tmp);
    let checked = (|| -> Result<()> {
        let f = yunxin_vision::ffmpeg::facts(&tmp)?;
        let placed = ((f.w, f.h), yunxin_export::picture_size((p.stage.width, p.stage.height), (f.w, f.h), o.fill));
        let mut painter = Painter::new(p, dir, font_dirs, cfg.ffmpeg_dir.as_deref(), rate);
        let leaks = check_faces(&tmp, rate, &masked, from, det, r, &mut painter, placed)?;
        if !leaks.is_empty() {
            return Err(leak_error("动图", "动图", out, &leaks));
        }
        r.check()
    })();
    checked?;
    yunxin_export::install_new(&tmp, out).map_err(|e| io_err(format!("存不了动图 {}", out.display()), e))
}

pub struct CheckedExport {
    pub file: PathBuf,
    pub warnings: Vec<String>,
    pub problems: Vec<String>,
    pub masked_count: usize,
    pub frames: u64,
    pub video: yunxin_export::VideoSettings,
    pub start: Us,
    pub end: Us,
}

pub fn export_project_checked(
    p: &Project,
    project_dir: &Path,
    o: &yunxin_export::ExportOptions,
    face_check: FaceCheck<'_, '_>,
    r: &Reporter,
) -> Result<CheckedExport> {
    let total = yunxin_core::duration(p);
    if total <= 0 {
        return Err(oops("片子是空的，没东西可导"));
    }
    let (start, end) = o.range.map_or((0, total), |(a, b)| (a, b.min(total)));
    if start < 0 || start >= end {
        return Err(oops(format!(
            "导出范围不对：{} – {}（片长 {}）",
            yunxin_core::fmt_time(start),
            yunxin_core::fmt_time(end),
            yunxin_core::fmt_time(total)
        )));
    }
    let dur = end - start;
    let out = o.out.clone();
    if out.symlink_metadata().is_ok() {
        return Err(oops(format!("目标文件已存在，不会覆盖：{}", out.display())));
    }
    r.check()?;
    let v = o.video_settings(p);
    let (fnum, fden) = (v.fps.num.max(1) as i128, v.fps.den.max(1) as i128);
    let expect = yunxin_export::Expect {
        frames: ((dur.max(0) as i128 * fnum + fden * 500_000) / (fden * 1_000_000)).max(1) as u64,
        fps: v.fps,
        width: v.width,
        height: v.height,
        audio: o.audio.is_some() && o.codec != yunxin_export::Codec::Png,
    };
    let (masked, cfg, mut det) = face_gate(p, start, v.fps, u64::from(o.first_frame.is_some())..expect.frames, &out, "成片", face_check, r)?;
    let det: Option<&mut dyn FaceDetector> = det.as_mut().map(Det::get);
    let mut painter = Painter::new(p, project_dir, &o.font_dirs, cfg.ffmpeg_dir.as_deref(), v.fps);
    let placed = ((v.width, v.height), yunxin_export::picture_size((p.stage.width, p.stage.height), (v.width, v.height), v.fill));

    let tmp = staging_path(&out);
    if tmp.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(oops(format!("导出要用的临时位置被一个文件夹占了：{}", tmp.display())));
    }
    let mut staged_opts = o.clone();
    staged_opts.out = tmp;
    staged_opts.range = o.range.map(|_| (start, end));

    let yunxin_export::Exported { file: staged, warnings } =
        yunxin_export::export_project_full(p, project_dir, &staged_opts, r).map_err(export_err)?;
    let _staged = Staged(&staged);
    let checked = (|| -> Result<Vec<String>> {
        let tools = yunxin_media::Tools::locate(cfg.ffmpeg_dir.as_deref()).map_err(crate::session::media_err)?;
        let bad = if staged_opts.codec == yunxin_export::Codec::Png {
            let zf = std::fs::File::open(&staged).map_err(|e| io_err("打不开导出的序列包", e))?;
            let z = zip::ZipArchive::new(zf).map_err(|e| oops(format!("导出的序列包坏了：{e}")))?;
            if z.len() as u64 != expect.frames {
                return Err(Error::new(
                    ErrorCode::Io,
                    format!(
                        "✗ 导出的片子没通过检查，没有保存成片（{}）：PNG 序列 {} 张，应为 {} 张",
                        out.display(),
                        z.len(),
                        expect.frames
                    ),
                ));
            }
            Vec::new()
        } else {
            let bad = yunxin_export::verify(&tools, &staged, &expect).map_err(export_err)?;
            let fatal: Vec<&str> = bad
                .iter()
                .map(String::as_str)
                .filter(|b| is_fatal_verify_issue(b, staged_opts.codec))
                .collect();
            if !fatal.is_empty() {
                return Err(Error::new(
                    ErrorCode::Io,
                    format!(
                        "✗ 导出的片子没通过检查，没有保存成片（{}）：{}",
                        out.display(),
                        fatal.join("；")
                    ),
                ));
            }
            bad
        };
        if let Some(det) = det {
            painter.cover_first = o.first_frame.is_some();
            painter.alpha = v.codec.alpha();
            let leaks = if staged_opts.codec == yunxin_export::Codec::Png {
                check_faces_png_zip(&tools, &staged, v.fps, &masked, start, det, r, &mut painter, placed)?
            } else {
                check_faces(&staged, v.fps, &masked, start, det, r, &mut painter, placed)?
            };
            if !leaks.is_empty() {
                return Err(leak_error("片子", "成片", &out, &leaks));
            }
        }
        r.check()?;
        Ok(bad)
    })();
    let problems = checked?;
    yunxin_export::install_new(&staged, &out).map_err(|e| io_err(format!("存不了成片 {}", out.display()), e))?;
    Ok(CheckedExport {
        file: out,
        warnings,
        problems,
        masked_count: masked.len(),
        frames: expect.frames,
        video: v,
        start,
        end,
    })
}

#[allow(clippy::too_many_arguments)]
fn check_faces_png_zip(
    tools: &yunxin_media::Tools,
    zip_file: &Path,
    fps: yunxin_export::Fps,
    masked: &[(Id, u64, u64)],
    start: Us,
    det: &mut dyn FaceDetector,
    r: &Reporter,
    painter: &mut Painter<'_>,
    placed: ((u32, u32), (u32, u32)),
) -> Result<Vec<(Id, usize, Us)>> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let temp = zip_file.with_file_name(format!(
        ".yx-png-check-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir(&temp).map_err(|e| io_err("建不了复查临时目录", e))?;
    struct Guard(PathBuf);
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _guard = Guard(temp.clone());
    let mut z = zip::ZipArchive::new(std::fs::File::open(zip_file).map_err(|e| io_err("打不开导出的序列包", e))?)
        .map_err(|e| oops(format!("导出的序列包坏了：{e}")))?;
    let mut names: Vec<String> = (0..z.len())
        .filter_map(|i| z.by_index(i).ok().map(|f| f.name().to_string()))
        .filter(|n| n.ends_with(".png"))
        .collect();
    names.sort();
    for (idx, name) in names.iter().enumerate() {
        r.check()?;
        let mut entry = z.by_name(name).map_err(|e| oops(format!("读不了序列帧：{e}")))?;
        let mut dst = std::fs::File::create(temp.join(format!("{idx:06}.png")))
            .map_err(|e| io_err("写不了复查临时帧", e))?;
        std::io::copy(&mut entry, &mut dst).map_err(|e| io_err("写不了复查临时帧", e))?;
    }
    let mov = temp.join("check.mov");
    let rate = format!("{}/{}", fps.num, fps.den);
    let status = std::process::Command::new(&tools.ffmpeg)
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-framerate", &rate, "-i"])
        .arg(temp.join("%06d.png"))
        .args(["-c:v", "png"])
        .arg(&mov)
        .status()
        .map_err(|e| io_err("复查合成失败", e))?;
    if !status.success() {
        return Err(oops("PNG 序列复查合成失败"));
    }
    check_faces(&mov, fps, masked, start, det, r, painter, placed)
}

fn export_err(e: yunxin_export::ExportError) -> Error {
    match e {
        yunxin_export::ExportError::Cancelled => Error::new(ErrorCode::Cancelled, "已取消，做好的部分留着，下次同样设置导出会接着来"),
        e => Error::new(ErrorCode::Io, format!("导出没成：{e}")),
    }
}

impl Session {
    pub fn export(&self, spec: &ExportSpec, r: &Reporter) -> Result<Reply> {
        let mut got = self.export_of(self.project(), spec, r)?;
        got.lines.extend(shown_timeline(self.project()));
        Ok(got)
    }

    pub fn export_of(&self, p: &Project, spec: &ExportSpec, r: &Reporter) -> Result<Reply> {
        self.export_project(p, spec, FaceCheck::Auto(&self.config), r)
    }

    pub fn export_with(&self, spec: &ExportSpec, det: Option<&mut dyn FaceDetector>, r: &Reporter) -> Result<Reply> {
        self.export_project(self.project(), spec, FaceCheck::With(&self.config, det), r)
    }

    fn export_project(&self, p: &Project, spec: &ExportSpec, face_check: FaceCheck<'_, '_>, r: &Reporter) -> Result<Reply> {
        let out = match &spec.out {
            Some(o) => o.clone(),
            None => {
                let name = if p.name.is_empty() { "成片".to_string() } else { p.name.replace(['/', '\\', ':'], "-") };
                std::fs::create_dir_all(self.dir.join("导出")).map_err(|e| io_err("建不了导出文件夹", e))?;
                (1..).map(|n| self.dir.join("导出").join(if n == 1 { format!("{name}.mp4") } else { format!("{name}-{n}.mp4") })).find(|f| !f.exists()).unwrap_or_default()
            }
        };
        let mut o = yunxin_export::ExportOptions::new(&out);
        o.fps = spec.fps.map(|f| yunxin_export::Fps::new(f, 1));
        o.font_dirs = self.config.font_dirs.clone();
        if spec.uhd {
            o.resolution = Some(yunxin_export::Resolution::K4);
        }
        o.audio = Some(yunxin_export::AudioSettings { loudness: spec.loudness, ..Default::default() });
        o.range = spec.range;
        let CheckedExport { file, warnings, problems: bad, masked_count, frames, video: v, start, end } =
            export_project_checked(p, &self.dir, &o, face_check, r)?;
        let fps = (v.fps.as_f64() * 1000.0).round() / 1000.0;
        let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
        let part = if spec.range.is_some() { format!("，片子 {}–{} 这一段", yunxin_core::fmt_time(start), yunxin_core::fmt_time(end)) } else { String::new() };
        let mut lines = vec![format!("导出好了：{}（{:.1} MB，{}×{}，{fps} 帧/秒{part}）", file.display(), size as f64 / 1e6, v.width, v.height)];
        lines.extend(bad.iter().map(|b| format!("✗ {b}")));
        lines.extend(warnings.iter().map(|w| format!("注意：{w}")));
        if masked_count > 0 {
            lines.push(format!("打了码的 {masked_count} 段用人脸模型逐帧复查过，没再认出脸（侧脸、远到只有几个像素的脸模型认不出，发出去前自己看一眼）"));
        }
        Ok(Reply::new(lines, json!({ "file": file, "problems": bad, "warnings": warnings, "frames": frames, "width": v.width, "height": v.height, "fps": fps, "from": start, "to": end })))
    }
}

fn shown_timeline(p: &Project) -> Option<String> {
    let a = p.active_timeline().filter(|_| p.timelines.len() > 1)?;
    Some(format!("导的是眼前这条时间线「{}」（别的时间线用 yunxin.timeline-export，或者先切过去）", p.timelines[a].name))
}

#[allow(clippy::too_many_arguments)]
fn check_faces(
    file: &Path,
    fps: yunxin_core::Fps,
    masked: &[(Id, u64, u64)],
    start: Us,
    det: &mut dyn FaceDetector,
    r: &Reporter,
    painter: &mut Painter<'_>,
    placed: ((u32, u32), (u32, u32)),
) -> Result<Vec<(Id, usize, Us)>> {
    let ranges: Vec<_> = masked.iter().map(|&(_, lo, hi)| (lo.max(u64::from(painter.cover_first)), hi)).filter(|(lo, hi)| lo < hi).collect();
    if ranges.is_empty() {
        return Ok(Vec::new());
    }
    let mut bad_abs = Vec::new();
    for (n, faces) in yunxin_vision::face::check_video_frame_ranges_boxes(file, &ranges, det, r)? {
        r.check()?;
        if !painter.elsewhere(start + fps.time_of(n as i64), &faces, placed, &mut *det) {
            bad_abs.push(n);
        }
    }
    if bad_abs.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for (id, lo, hi) in masked {
        if hi <= lo {
            continue;
        }
        let a = bad_abs.partition_point(|&n| n < *lo);
        let b = bad_abs.partition_point(|&n| n < *hi);
        for &abs_frame in &bad_abs[a..b] {
            out.push((id.clone(), (abs_frame - *lo) as usize, start + fps.time_of(abs_frame as i64)));
        }
    }
    Ok(out)
}

impl Session {
    pub fn export_jianying(&self, out: Option<PathBuf>) -> Result<yunxin_draft_out::Report> {
        self.export_jianying_with(out, &yunxin_draft_out::Extras::default(), &Reporter::silent())
    }

    pub fn export_jianying_with(&self, out: Option<PathBuf>, extras: &yunxin_draft_out::Extras, r: &Reporter) -> Result<yunxin_draft_out::Report> {
        let p = self.project();
        refuse_unmasked(p, extras.masks_ok, extras.timelines, extras.collect, "导出的草稿")?;
        let ffmpeg = self.config.ffmpeg_dir.as_deref();
        let extras = &yunxin_draft_out::Extras { font_dirs: self.config.font_dirs.clone(), ..extras.clone() };
        if let Some(out) = out {
            if !out.is_absolute() {
                return Err(Error::invalid("剪映草稿要存的位置要是完整路径"));
            }
            return yunxin_draft_out::export_jianying_with(p, &self.dir, &out, ffmpeg, extras, r);
        }
        let name: String = match p.name.trim() {
            "" => self.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "SpicaCut".into()),
            n => n.into(),
        }
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':') { '-' } else { c })
        .collect();
        let free = |base: &std::path::Path| (1..).map(|n| base.join(if n == 1 { name.clone() } else { format!("{name} {n}") })).find(|d| !d.exists()).unwrap_or_default();
        if let Some(root) = self.jianying_root() {
            match yunxin_draft_out::export_jianying_with(p, &self.dir, &free(&root), ffmpeg, extras, r) {
                Err(e) if e.code == ErrorCode::Io && !r.is_cancelled() => {}
                got => return got,
            }
        }
        yunxin_draft_out::export_jianying_with(p, &self.dir, &free(&self.dir.join("导出").join("剪映草稿")), ffmpeg, extras, r)
    }

    pub(crate) fn project_export_options(input: &serde_json::Value) -> Result<yunxin_draft_out::Extras> {
        let yes = |k: &str| input.get(k).and_then(serde_json::Value::as_bool).unwrap_or(false);
        let fps = match input.get("fps").and_then(serde_json::Value::as_f64) {
            None => None,
            Some(f) if (1.0..=120.0).contains(&f) => Some(
                [24, 30, 48, 60, 120]
                    .into_iter()
                    .find(|&n| (f - n as f64 * 1000.0 / 1001.0).abs() < 0.01)
                    .map_or(yunxin_core::Fps::new(f.round() as u32, 1), |n| yunxin_core::Fps::new(n * 1000, 1001)),
            ),
            Some(f) => return Err(yunxin_core::Error::invalid(format!("工程的帧率要在 1–120：{f}"))),
        };
        Ok(yunxin_draft_out::Extras { render: yes("render"), collect: yes("collect"), stems: yes("stems"), timelines: yes("timelines"), fps, font_dirs: Vec::new(), masks_ok: yes("masks_ok") })
    }

    pub fn jianying_root(&self) -> Option<PathBuf> {
        let home = self.config.home.clone().or_else(|| std::env::var_os("HOME").map(PathBuf::from))?;
        yunxin_draft_out::drafts_root(&home)
    }

    pub(crate) fn jianying_reply(&self, out: Option<PathBuf>, extras: &yunxin_draft_out::Extras, rep: &Reporter) -> Result<Reply> {
        let asked = out.is_some();
        let r = self.export_jianying_with(out, extras, rep)?;
        let root = self.jianying_root();
        let inside = root.as_ref().is_some_and(|d| r.folder.starts_with(d));
        let mut lines = Vec::new();
        if r.left_out.iter().any(|line| line.contains("打码")) || has_any_mask(self.project(), extras.timelines) {
            lines.push("✗ 打码带不过去：剪映草稿里没有打码，打了码的地方在剪映里是露着的。发出去之前一定要在剪映里重新打码".to_string());
        }
        let name = r.folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        lines.push(if inside {
            format!("剪映草稿「{name}」导出好了，打开剪映首页就能看到")
        } else if asked {
            format!("剪映草稿「{name}」导出好了，在 {}", r.folder.display())
        } else if root.is_none() {
            format!("这台电脑上没找到剪映，剪映草稿「{name}」先放在 {}。装好剪映后把这个文件夹拷进剪映的草稿文件夹", r.folder.display())
        } else {
            format!("剪映的草稿文件夹写不进去，剪映草稿「{name}」先放在 {}，自己拷进剪映的草稿文件夹", r.folder.display())
        });
        if !extras.timelines {
            lines.extend(shown_timeline(self.project()));
        }
        if !r.left_out.is_empty() {
            lines.push(format!("这几样带不过去，要在剪映里自己补：{}", r.left_out.join("；")));
        }
        if !r.changed.is_empty() {
            lines.push(format!("这几样带过去了，但跟这边不完全一样：{}", r.changed.join("；")));
        }
        Ok(Reply::new(lines, json!({ "folder": r.folder, "in_jianying": inside, "left_out": r.left_out, "changed": r.changed })))
    }
}
