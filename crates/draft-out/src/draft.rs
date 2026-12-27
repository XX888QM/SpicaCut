
use crate::text::glyph;
use crate::{Facts, Notes, Report};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use yunxin_core::model::{Background, BlendMode, Crop, MaskShape};
use yunxin_core::{fmt_time, query, Clip, Color, Ease, Project, Prop, Source, Speed, Track, TrackKind, Us};

const PHOTO_US: Us = 10_800_000_000;

const MATERIAL_KINDS: &[&str] = &[
    "ai_translates", "audio_balances", "audio_effects", "audio_fades", "audio_track_indexes", "audios", "beats", "canvases",
    "chromas", "color_curves", "common_mask", "digital_humans", "drafts", "effects", "flowers", "green_screens", "handwrites", "hsl",
    "images", "log_color_wheels", "loudnesses", "manual_deformations", "masks", "material_animations", "material_colors",
    "multi_language_refs", "placeholders", "plugin_effects", "primary_color_wheels", "realtime_denoises", "shapes", "smart_crops",
    "smart_relights", "sound_channel_mappings", "speeds", "stickers", "tail_leaders", "text_templates", "texts", "time_marks",
    "transitions", "video_effects", "video_trackings", "videos", "vocal_beautifys", "vocal_separations",
];

fn hex() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
fn upper_uuid() -> String {
    uuid::Uuid::new_v4().to_string().to_uppercase()
}

fn round6(n: f64) -> f64 {
    let r = (n * 1e6).round() / 1e6;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

fn js_numbers(v: &mut Value) {
    match v {
        Value::Number(n) if n.is_f64() => {
            if let Some(f) = n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9e15) {
                *v = json!(f as i64);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(js_numbers),
        Value::Object(o) => o.values_mut().for_each(js_numbers),
        _ => {}
    }
}

fn segment(fields: Value) -> Value {
    let mut s = json!({
        "enable_adjust": true, "enable_color_correct_adjust": false, "enable_color_curves": true, "enable_color_match_adjust": false,
        "enable_color_wheels": true, "enable_lut": true, "enable_smart_color_adjust": false, "last_nonzero_volume": 1, "reverse": false,
        "track_attribute": 0, "track_render_index": 0, "visible": true, "id": hex(), "common_keyframes": [], "keyframe_refs": [],
        "speed": 1, "volume": 1, "is_tone_modify": false,
    });
    if let (Some(s), Value::Object(f)) = (s.as_object_mut(), fields) {
        s.extend(f);
    }
    s
}

fn key_property(p: Prop, w: f64, h: f64) -> Option<(&'static str, f64)> {
    Some(match p {
        Prop::X => ("KFTypePositionX", 2.0 / w),
        Prop::Y => ("KFTypePositionY", -2.0 / h),
        Prop::ScaleX => ("KFTypeScaleX", 1.0),
        Prop::ScaleY => ("KFTypeScaleY", 1.0),
        Prop::Rotation => ("KFTypeRotation", 1.0),
        Prop::Opacity => ("KFTypeAlpha", 1.0),
        _ => return None,
    })
}

fn prop_label(p: Prop) -> &'static str {
    match p {
        Prop::Brightness => "亮度",
        Prop::Contrast => "对比度",
        Prop::Saturation => "饱和度",
        Prop::Exposure => "曝光",
        Prop::Highlights => "高光",
        Prop::Shadows => "阴影",
        Prop::Temperature => "色温",
        Prop::Tint => "色调",
        Prop::Sharpen => "锐化",
        Prop::Vignette => "暗角",
        Prop::Grain => "颗粒",
        Prop::Blur => "模糊",
        Prop::Glow => "发光",
        Prop::Hue => "色相",
        Prop::Grayscale => "黑白",
        Prop::Invert => "反色",
        Prop::CropLeft | Prop::CropTop | Prop::CropRight | Prop::CropBottom => "裁剪",
        Prop::MaskX | Prop::MaskY | Prop::MaskW | Prop::MaskH | Prop::MaskRotation | Prop::MaskFeather => "蒙版",
        _ => "其他",
    }
}

fn language_of(text: &str) -> &'static str {
    let (mut kana, mut hangul, mut han, mut th, mut ar, mut hi, mut ru) = (0, 0, 0, 0, 0, 0, 0);
    for c in text.chars().take(4000) {
        match c {
            '\u{3040}'..='\u{30ff}' => kana += 1,
            '\u{ac00}'..='\u{d7af}' => hangul += 1,
            '\u{4e00}'..='\u{9fff}' => han += 1,
            '\u{0e00}'..='\u{0e7f}' => th += 1,
            '\u{0600}'..='\u{06ff}' => ar += 1,
            '\u{0900}'..='\u{097f}' => hi += 1,
            '\u{0400}'..='\u{04ff}' => ru += 1,
            _ => {}
        }
    }
    let scripts = [
        ("ja-JP", kana * 3 + if kana > 0 { han } else { 0 }),
        ("ko-KR", hangul),
        ("zh-CN", if kana > 0 { 0 } else { han }),
        ("th-TH", th),
        ("ar-SA", ar),
        ("hi-IN", hi),
        ("ru-RU", ru),
    ];
    let best = scripts.iter().fold(scripts[0], |a, b| if b.1 > a.1 { *b } else { a });
    if best.1 >= 2 {
        best.0
    } else {
        "en-US"
    }
}

struct Builder<'a> {
    p: &'a Project,
    dir: &'a Path,
    w: f64,
    h: f64,
    facts: &'a mut dyn FnMut(&Path) -> Option<Facts>,
    known: HashMap<PathBuf, Facts>,
    materials: Map<String, Value>,
    library: Vec<Value>,
    entry_of: HashMap<PathBuf, String>,
    material_of: HashMap<(bool, PathBuf), String>,
    notes: Notes,
    opts: &'a Build,
}

#[derive(Clone, Debug, Default)]
pub struct Build {
    pub drawn: HashMap<String, PathBuf>,
    pub copied: HashMap<PathBuf, PathBuf>,
    pub stems: Vec<(String, PathBuf)>,
    pub fps: Option<yunxin_core::Fps>,
    pub id: Option<String>,
}

pub fn needs_drawing(t: &Track, c: &Clip) -> bool {
    if c.is_empty() {
        return false;
    }
    let anim = |a: &yunxin_core::Animations| a.enter.is_some() || a.exit.is_some() || a.looped.is_some();
    match t.kind {
        TrackKind::Video | TrackKind::Sticker => !matches!(c.source, Source::Video { .. } | Source::Image { .. }),
        TrackKind::Text => match &c.source {
            Source::Text(tc) => tc.word_art.is_some() || anim(&c.visual.anim),
            _ => true,
        },
        TrackKind::Effect => true,
        TrackKind::Caption => {
            let style = c.caption_style.as_ref().or(t.caption_style.as_ref()).cloned().unwrap_or_default();
            matches!(&c.source, Source::Cue(q) if !q.text.trim().is_empty()) && (style.highlight.is_some() || anim(&style.anim))
        }
        TrackKind::Audio => false,
    }
}

impl Builder<'_> {
    fn push(&mut self, kind: &str, v: Value) {
        if let Some(Value::Array(a)) = self.materials.get_mut(kind) {
            a.push(v);
        }
    }

    fn px(&self, x: f64) -> f64 {
        round6(x * 2.0 / self.w)
    }
    fn py(&self, y: f64) -> f64 {
        round6(-y * 2.0 / self.h)
    }

    fn file(&mut self, rel: &str, c: &Clip) -> (PathBuf, Facts) {
        let path = self.dir.join(rel);
        if let Some(f) = self.known.get(&path) {
            return (path, f.clone());
        }
        let f = (self.facts)(&path).unwrap_or_else(|| {
            self.notes.lose("素材文件读不到（剪映里会显示素材丢失，要在剪映里重新链接）", &path.display().to_string());
            Facts { size: None, duration: c.source.duration(), audio: matches!(c.source, Source::Video { .. } | Source::Audio { .. }) }
        });
        self.known.insert(path.clone(), f.clone());
        (path, f)
    }

    fn shown(&self, path: &Path) -> PathBuf {
        self.opts.copied.get(path).cloned().unwrap_or_else(|| path.to_path_buf())
    }

    fn register(&mut self, original: &Path, kind: &str, f: &Facts, duration: Us) -> String {
        if let Some(id) = self.entry_of.get(original) {
            return id.clone();
        }
        let path = &self.shown(original);
        let id = upper_uuid();
        let (w, h) = f.size.unwrap_or((0, 0));
        self.library.push(json!({
            "ai_group_type": "", "create_time": -1, "duration": if kind == "photo" { 5_000_000 } else { duration }, "enter_from": 0,
            "extra_info": file_name(path), "file_Path": path.display().to_string(), "height": h, "id": id, "import_time": -1,
            "import_time_ms": -1, "item_source": 1, "material_color_tag": "", "md5": "", "metetype": kind,
            "roughcut_time_range": { "duration": -1, "start": -1 }, "sub_time_range": { "duration": -1, "start": -1 }, "type": 0, "width": w,
        }));
        self.entry_of.insert(original.to_path_buf(), id.clone());
        id
    }

    fn material(&mut self, path: &Path, video: bool, still: bool, f: &Facts, duration: Us) -> String {
        if let Some(id) = self.material_of.get(&(video, path.to_path_buf())) {
            return id.clone();
        }
        let id = hex();
        let name = file_name(path);
        let abs = self.shown(path).display().to_string();
        if video {
            let kind = if still { "photo" } else { "video" };
            let local = self.register(path, kind, f, duration);
            let (w, h) = f.size.unwrap_or((self.w as u32, self.h as u32));
            self.push("videos", json!({
                "audio_fade": null, "category_id": "", "category_name": "local", "check_flag": 63487,
                "crop": { "upper_left_x": 0, "upper_left_y": 0, "upper_right_x": 1, "upper_right_y": 0, "lower_left_x": 0, "lower_left_y": 1, "lower_right_x": 1, "lower_right_y": 1 },
                "crop_ratio": "free", "crop_scale": 1, "duration": if still { PHOTO_US } else { duration },
                "height": h, "width": w, "id": id, "local_material_id": local, "material_id": id, "material_name": name, "media_path": "",
                "path": abs, "type": kind,
            }));
        } else {
            let local = self.register(path, if f.size.is_some() { "video" } else { "music" }, f, duration);
            self.push("audios", json!({
                "app_id": 0, "category_id": "", "category_name": "local", "check_flag": 3, "copyright_limit_type": "none",
                "duration": duration, "effect_id": "", "formula_id": "", "id": id, "local_material_id": local, "music_id": id,
                "name": name, "path": abs, "source_platform": 0, "type": "extract_music", "wave_points": [],
            }));
        }
        self.material_of.insert((video, path.to_path_buf()), id.clone());
        id
    }

    fn speed(&mut self, value: f64) -> String {
        let id = hex();
        self.push("speeds", json!({ "curve_speed": null, "id": id, "mode": 0, "speed": value, "type": "speed" }));
        id
    }

    fn speed_of(&mut self, c: &Clip, at: &str) -> f64 {
        if !c.takes_speed() {
            return 1.0;
        }
        match &c.speed {
            Speed::Constant(s) => *s,
            Speed::Curve(_) => {
                self.notes.change("曲线变速（剪映里按平均速度放，长度不变）", at);
                round6(c.src_len() as f64 / c.len().max(1) as f64)
            }
        }
    }

    fn fades(&mut self, c: &Clip, refs: &mut Vec<String>) {
        let (fade_in, fade_out) = (c.audio.fade_in.max(0), c.audio.fade_out.max(0));
        if fade_in > 0 || fade_out > 0 {
            let id = hex();
            self.push("audio_fades", json!({ "id": id, "fade_in_duration": fade_in, "fade_out_duration": fade_out, "fade_type": 0, "type": "audio_fade" }));
            refs.push(id);
        }
    }

    fn keyframes(&mut self, c: &Clip, still: bool, level: Option<f64>, at: &str) -> (Vec<Value>, bool) {
        let tr = &c.visual.transform;
        let uniform = tr.scale_x == tr.scale_y && c.keyframes.get(&Prop::ScaleX) == c.keyframes.get(&Prop::ScaleY);
        let offset = if still { c.src_in } else { 0 };
        let mut out = Vec::new();
        for (&prop, keys) in &c.keyframes {
            let (name, k) = match (prop, key_property(prop, self.w, self.h)) {
                (Prop::ScaleY, _) if uniform => continue,
                (Prop::Volume, _) => match level {
                    Some(l) => ("KFTypeVolume", l),
                    None => continue,
                },
                (_, Some(m)) => m,
                (_, None) => {
                    self.notes.lose(format!("{}的关键帧", prop_label(prop)), at);
                    continue;
                }
            };
            if keys.iter().any(|k| k.ease != Ease::Linear) {
                self.notes.change("关键帧的缓动（剪映里都是匀速过渡）", at);
            }
            out.push(json!({
                "id": hex(), "material_id": "", "property_type": name,
                "keyframe_list": keys.iter().map(|kf| json!({
                    "curveType": "Line", "graphID": "", "id": hex(), "left_control": { "x": 0, "y": 0 }, "right_control": { "x": 0, "y": 0 },
                    "time_offset": kf.at - offset, "values": [round6(kf.value * k)],
                })).collect::<Vec<_>>(),
            }));
        }
        (out, uniform)
    }

    fn clip_settings(&self, v: &yunxin_core::Visual) -> Value {
        let t = &v.transform;
        json!({
            "alpha": round6(v.opacity), "flip": { "horizontal": t.flip_h, "vertical": t.flip_v }, "rotation": round6(t.rotation),
            "scale": { "x": round6(t.scale_x), "y": round6(t.scale_y) }, "transform": { "x": self.px(t.x), "y": self.py(t.y) },
        })
    }

    fn mask(&mut self, c: &Clip, at: &str) -> Option<String> {
        let v = &c.visual;
        let flat = v.transform.rotation == 0.0;
        let mut rect = None;
        if v.crop != Crop::default() {
            if flat {
                rect = Some((v.crop.left, v.crop.top, 1.0 - v.crop.right, 1.0 - v.crop.bottom));
            } else {
                self.notes.lose("转了角度的片段上的裁剪", at);
            }
        }
        if let Some(m) = &v.mask {
            let plain = m.shape == MaskShape::Rect && m.rotation == 0.0 && m.feather == 0.0 && m.radius == 0.0 && !m.invert;
            if rect.is_none() && plain && flat {
                rect = Some((0.5 + m.x - m.w / 2.0, 0.5 + m.y - m.h / 2.0, 0.5 + m.x + m.w / 2.0, 0.5 + m.y + m.h / 2.0));
            } else {
                self.notes.lose("蒙版", at);
            }
        }
        let (left, top, right, bottom) = rect?;
        if left < 0.0 || top < 0.0 || right > 1.0 || bottom > 1.0 || left >= right || top >= bottom {
            self.notes.lose("超出画面的裁剪或蒙版", at);
            return None;
        }
        let id = hex();
        let config = json!({
            "aspectRatio": 1, "centerX": round6(left + right - 1.0), "centerY": round6(1.0 - top - bottom),
            "width": round6(right - left), "height": round6(bottom - top), "feather": 0, "rotation": 0, "roundCorner": 0, "invert": false,
        });
        let mask = json!({
            "id": id, "name": "矩形", "type": "mask", "platform": "all", "position_info": "", "resource_type": "rectangle",
            "resource_id": "6791700809454195207", "config": config,
        });
        let mut common = mask.clone();
        common["config"]["expansion"] = json!(0);
        for (k, val) in [
            ("category", json!("video")), ("category_id", json!("jichu")), ("category_name", json!("基础")), ("is_old_version", json!(false)),
            ("loader_work_space", json!("")), ("panel", json!("")), ("source_platform", json!(0)), ("track_segment", json!("")),
            ("text_config", json!({ "align_type": 15, "bold_width": 0, "char_spacing": 0, "content": "", "font_name": "", "font_path": "",
                "font_resource_id": "", "font_size": 15, "has_underline": false, "italic_degree": 0, "line_gap": 0, "scale": 1 })),
        ] {
            common[k] = val;
        }
        self.push("masks", mask);
        self.push("common_mask", common);
        Some(id)
    }

    fn look_notes(&mut self, c: &Clip, picture: bool, at: &str) {
        let v = &c.visual;
        if !picture && (v.crop != Crop::default() || v.mask.is_some()) {
            self.notes.lose("文字上的裁剪、蒙版", at);
        }
        if v.blend != BlendMode::Normal {
            self.notes.lose("混合模式", at);
        }
        if v.corner_radius > 0.0 {
            self.notes.lose("圆角", at);
        }
        let a = &v.adjust;
        let adjusted: Vec<&str> = [
            ("亮度", a.brightness), ("对比度", a.contrast), ("饱和度", a.saturation), ("曝光", a.exposure), ("高光", a.highlights),
            ("阴影", a.shadows), ("色温", a.temperature), ("色调", a.tint), ("锐化", a.sharpen), ("暗角", a.vignette), ("颗粒", a.grain),
            ("模糊", a.blur), ("发光", a.glow), ("色相", a.hue), ("黑白", a.grayscale), ("反色", a.invert),
        ]
        .into_iter()
        .filter(|(_, x)| *x != 0.0)
        .map(|(n, _)| n)
        .collect();
        if !adjusted.is_empty() {
            self.notes.lose(format!("画面调节（{}）", adjusted.join("、")), at);
        }
        if v.filter.is_some() {
            self.notes.lose("滤镜、风格", at);
        }
        if v.lut.is_some() {
            self.notes.lose("LUT 调色", at);
        }
        if !v.effects.is_empty() {
            self.notes.lose("片段上的特效（抠像、美颜、美型、模糊等）", at);
        }
        if v.anim.enter.is_some() || v.anim.exit.is_some() || v.anim.looped.is_some() {
            self.notes.lose("入场、出场、循环动画", at);
        }
        if c.face_mask.is_some() {
            self.notes.lose("人脸打码（剪映里没有打码，发出去之前一定要在剪映里重新打）", at);
        }
        if c.steady.is_some() {
            self.notes.lose("防抖", at);
        }
        if c.transition.is_some() {
            self.notes.lose("转场（剪映里是直接切过去）", at);
        }
        if c.reverse {
            self.notes.lose("倒放（剪映里正着放）", at);
        }
        if c.link.is_some() {
            self.notes.change("编组（剪映里各自单独）", at);
        }
    }

    fn sound_notes(&mut self, c: &Clip, at: &str) {
        if let Some(v) = c.audio.voice.as_deref() {
            self.notes.lose(if v.starts_with("enhance") { "人声增强" } else { "变声" }, at);
        }
        if c.audio.denoise {
            self.notes.lose("降噪", at);
        }
    }

    fn drawn(&mut self, t: &Track, c: &Clip, what: &str, at: &str) -> Option<Value> {
        let file = self.opts.drawn.get(c.id.as_str())?.clone();
        let len = c.len();
        let f = Facts { size: Some((self.w as u32, self.h as u32)), duration: Some(len), audio: false };
        let material = self.material(&file, true, false, &f, len);
        let refs = vec![self.speed(1.0)];
        self.notes.change(format!("{what}：画成了带透明的视频带过去（样子跟这边一样，要改回这边改）"), at);
        Some(segment(json!({
            "material_id": material, "target_timerange": { "start": c.start, "duration": len }, "source_timerange": { "start": 0, "duration": len },
            "visible": !t.hidden && !c.disabled, "volume": 0, "last_nonzero_volume": 1, "speed": 1, "extra_material_refs": refs,
            "uniform_scale": { "on": true, "value": 1 }, "clip": self.clip_settings(&yunxin_core::Visual::default()),
            "hdr_settings": { "intensity": 1, "mode": 1, "nits": 1000 },
        })))
    }

    fn picture(&mut self, t: &Track, c: &Clip, at: &str) -> Option<Value> {
        let (rel, still) = match &c.source {
            Source::Video { path, .. } => (path, false),
            Source::Image { path } => (path, true),
            other if self.opts.drawn.contains_key(c.id.as_str()) => {
                let what = match other {
                    Source::Template { .. } => "模板片段",
                    Source::Compound { .. } => "复合片段",
                    Source::Freeze { .. } => "定格画面",
                    Source::Solid { .. } => "纯色块",
                    Source::Sticker { .. } => "贴纸",
                    _ => "这一段画面",
                };
                return self.drawn(t, c, what, at);
            }
            other => {
                let what = match other {
                    Source::Template { .. } => "模板片段（剪映里这一段是空的）",
                    Source::Compound { .. } => "复合片段（剪映里这一段是空的）",
                    Source::Freeze { .. } => "定格画面（剪映里这一段是空的）",
                    Source::Solid { .. } => "纯色块",
                    Source::Sticker { .. } => "贴纸",
                    _ => "这一段画面",
                };
                self.notes.lose(what, at);
                return None;
            }
        };
        let (path, f) = self.file(rel, c);
        let duration = f.duration.or(c.source.duration()).unwrap_or(c.src_out).max(c.src_out);
        let material = self.material(&path, true, still, &f, duration);
        let speed = self.speed_of(c, at);
        let mut refs = vec![self.speed(speed)];
        let sound = !still && f.audio;
        let level = if sound && self.opts.stems.is_empty() && query::track_audible(self.p, t) && !c.disabled && !c.audio.muted { c.audio.volume } else { 0.0 };
        if sound {
            self.fades(c, &mut refs);
            self.sound_notes(c, at);
        }
        if let Some(m) = self.mask(c, at) {
            refs.push(m);
        }
        self.look_notes(c, true, at);
        let (keys, uniform) = self.keyframes(c, still, (level > 0.0).then_some(c.audio.volume), at);
        let len = c.len();
        Some(segment(json!({
            "material_id": material, "target_timerange": { "start": c.start, "duration": len },
            "source_timerange": if still { json!({ "start": 0, "duration": len }) } else { json!({ "start": c.src_in, "duration": c.src_len() }) },
            "visible": !t.hidden && !c.disabled, "volume": round6(level),
            "last_nonzero_volume": if sound && c.audio.volume > 0.0 { round6(c.audio.volume) } else { 1.0 },
            "common_keyframes": keys, "speed": speed, "extra_material_refs": refs, "uniform_scale": { "on": uniform, "value": 1 },
            "clip": self.clip_settings(&c.visual), "hdr_settings": { "intensity": 1, "mode": 1, "nits": 1000 },
        })))
    }

    fn text(&mut self, t: &Track, c: &Clip, at: &str) -> Option<Value> {
        let Source::Text(tc) = &c.source else {
            self.notes.lose(if matches!(c.source, Source::Template { .. }) { "模板文字（标题、人名条等包装）" } else { "这一段文字" }, at);
            return None;
        };
        if tc.word_art.is_some() {
            self.notes.lose("花字", at);
        }
        let g = glyph(&tc.style, self.w, self.h, &mut self.notes, at);
        self.look_notes(c, false, at);
        let id = hex();
        let mut style = g.glyph;
        style["range"] = json!([0, tc.text.chars().count()]);
        self.push("texts", text_material(json!({ "id": id, "type": "text" }), g.material, style, &tc.text, 0.82));
        let (keys, uniform) = self.keyframes(c, true, None, at);
        Some(segment(json!({
            "material_id": id, "target_timerange": { "start": c.start, "duration": c.len() }, "source_timerange": null,
            "extra_material_refs": [], "clip": self.clip_settings(&c.visual), "visible": !t.hidden && !c.disabled,
            "uniform_scale": { "on": uniform, "value": 1 }, "common_keyframes": keys,
        })))
    }

    fn sound(&mut self, c: &Clip, at: &str) -> Option<Value> {
        let Source::Audio { path: rel, stream, .. } = &c.source else {
            self.notes.lose("这一段声音", at);
            return None;
        };
        if stream.is_some_and(|s| s > 0) {
            self.notes.change("多音轨素材的其他音轨（剪映里放的是第一条音轨）", at);
        }
        let (path, f) = self.file(rel, c);
        let duration = f.duration.or(c.source.duration()).unwrap_or(c.src_out).max(c.src_out);
        let material = self.material(&path, false, false, &f, duration);
        let speed = self.speed_of(c, at);
        let mut refs = vec![self.speed(speed)];
        self.fades(c, &mut refs);
        self.sound_notes(c, at);
        if c.reverse {
            self.notes.lose("倒放（剪映里正着放）", at);
        }
        let level = round6(c.audio.volume);
        let muted = c.disabled || c.audio.muted;
        let keys = if muted { Vec::new() } else { self.keyframes(c, false, Some(c.audio.volume), at).0 };
        Some(segment(json!({
            "material_id": material, "target_timerange": { "start": c.start, "duration": c.len() },
            "source_timerange": { "start": c.src_in, "duration": c.src_len() }, "speed": speed,
            "volume": if muted { 0.0 } else { level }, "last_nonzero_volume": if level > 0.0 { level } else { 1.0 },
            "common_keyframes": keys, "extra_material_refs": refs, "clip": null, "hdr_settings": null,
        })))
    }

    fn subtitles(&mut self, t: &Track, name: &str, now_ms: i64) -> Option<(Value, Value)> {
        let style = t.caption_style.clone().unwrap_or_default();
        let cues: Vec<(&Clip, String)> = t
            .clips
            .iter()
            .filter_map(|c| match &c.source {
                Source::Cue(q) if !q.text.trim().is_empty() && !c.is_empty() => {
                    let second = q.second.as_deref().map(str::trim).filter(|s| !s.is_empty());
                    Some((c, second.map_or_else(|| q.text.trim().to_string(), |s| format!("{}\n{s}", q.text.trim()))))
                }
                _ => None,
            })
            .collect();
        if cues.is_empty() {
            return None;
        }
        let all_drawn = cues.iter().all(|(c, _)| self.opts.drawn.contains_key(c.id.as_str()));
        let language = language_of(&cues.iter().map(|(_, s)| s.as_str()).collect::<Vec<_>>().join(" "));
        let task = format!("{}_0_0", &hex()[..24]);
        let group = format!("{language}_{now_ms}");
        let mut segments = Vec::new();
        for (c, words) in cues {
            let style = c.caption_style.as_ref().unwrap_or(&style);
            let drawn = self.opts.drawn.contains_key(c.id.as_str());
            if !drawn {
                if style.highlight.is_some() {
                    self.notes.lose("逐字高亮（卡拉 OK 字幕）", name);
                }
                if style.anim.enter.is_some() || style.anim.exit.is_some() || style.anim.looped.is_some() {
                    self.notes.lose("字幕动画", name);
                }
                if style.second.is_some() {
                    self.notes.change("双语字幕第二行的单独样式（剪映里两行同一个样式）", name);
                }
            }
            let line_width = style.max_width.unwrap_or(if self.h > self.w { 0.84 } else { 0.9 });
            let g = glyph(&style.text, self.w, self.h, &mut self.notes, name);
            let id = hex();
            let mut glyph = g.glyph.clone();
            glyph["range"] = json!([0, words.chars().count()]);
            let head = json!({
                "id": id, "type": "subtitle", "add_type": 1, "recognize_task_id": task, "recognize_text": words, "language": language,
                "group_id": group, "words": { "start_time": [], "end_time": [], "text": [] },
                "current_words": { "start_time": [], "end_time": [], "text": [] }, "subtitle_keywords": { "range": [] },
            });
            self.push("texts", text_material(head, g.material.clone(), glyph, &words, line_width));
            segments.push(segment(json!({
                "material_id": id, "target_timerange": { "start": c.start, "duration": c.len() }, "source_timerange": null,
                "extra_material_refs": [], "clip": self.clip_settings(&yunxin_core::Visual { transform: style.transform.clone(), ..Default::default() }),
                "visible": !t.hidden && !c.disabled && (all_drawn || !drawn), "uniform_scale": { "on": true, "value": 1 },
            })));
        }
        let track = json!({
            "attribute": if t.hidden || all_drawn { 1 } else { 0 }, "flag": 1, "id": hex(), "is_default_name": false, "name": name, "type": "text",
            "segments": segments,
        });
        let info = json!({
            "id": task, "type": 10, "language": language, "content": "", "remove_invalid_task_id": "", "ai_accurate_recognize_enable": false,
            "supplies_commit_id": "", "is_local_asr": false,
        });
        Some((track, info))
    }
}

fn text_material(head: Value, material: Value, mut style: Value, words: &str, line_width: f64) -> Value {
    let mut m = json!({
        "typesetting": 0, "line_spacing": 0.02, "line_feed": 1, "line_max_width": line_width, "force_apply_line_max_width": false,
        "global_alpha": 1,
    });
    for part in [head, material] {
        if let (Some(m), Value::Object(p)) = (m.as_object_mut(), part) {
            m.extend(p);
        }
    }
    js_numbers(&mut style);
    m["content"] = json!(json!({ "styles": [style], "text": words }).to_string());
    m
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

pub fn build_draft(
    project: &Project,
    project_dir: &Path,
    folder: &Path,
    facts: &mut dyn FnMut(&Path) -> Option<Facts>,
    now_ms: i64,
) -> (Value, Value, Report) {
    build_draft_with(project, project_dir, folder, facts, now_ms, &Build::default())
}

pub fn build_draft_with(
    project: &Project,
    project_dir: &Path,
    folder: &Path,
    facts: &mut dyn FnMut(&Path) -> Option<Facts>,
    now_ms: i64,
    opts: &Build,
) -> (Value, Value, Report) {
    let st = &project.stage;
    let mut b = Builder {
        p: project,
        dir: project_dir,
        w: st.width.max(1) as f64,
        h: st.height.max(1) as f64,
        facts,
        known: HashMap::new(),
        materials: MATERIAL_KINDS.iter().map(|k| (k.to_string(), json!([]))).collect(),
        library: Vec::new(),
        entry_of: HashMap::new(),
        material_of: HashMap::new(),
        notes: Notes::default(),
        opts,
    };

    if st.background != (Background::Color { color: Color::BLACK }) {
        b.notes.lose("画布背景（剪映里是黑底）", "");
    }
    if !project.markers.is_empty() {
        b.notes.lose(format!("时间线上的标记（{} 个）", project.markers.len()), "");
    }
    if project.cover.is_some() {
        b.notes.lose("封面设置", "");
    }

    let mut tracks: Vec<Value> = Vec::new();
    let mut tasks: Vec<Value> = Vec::new();
    let duration = query::duration(project);
    for pass in 0..3 {
        if pass == 1 && !opts.stems.is_empty() && duration > 0 {
            let len = duration;
            for (stem, file) in &opts.stems {
                let f = Facts { size: None, duration: Some(len), audio: true };
                let material = b.material(file, false, false, &f, len);
                let refs = vec![b.speed(1.0)];
                let seg = segment(json!({
                    "material_id": material, "target_timerange": { "start": 0, "duration": len }, "source_timerange": { "start": 0, "duration": len },
                    "speed": 1, "volume": 1, "last_nonzero_volume": 1, "common_keyframes": [], "extra_material_refs": refs, "clip": null, "hdr_settings": null,
                    "render_index": tracks.len(),
                }));
                tracks.push(json!({ "attribute": 0, "flag": 0, "id": hex(), "is_default_name": false, "name": stem, "type": "audio", "segments": [seg] }));
            }
            b.notes.change(format!("声音按轨混好了（{}）：一轨一条，剪映里调不了每段的音量、淡入淡出了", opts.stems.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join("、")), "");
        }
        for (i, t) in project.tracks.iter().enumerate() {
            let name = t.display_name(i);
            let at = |c: &Clip| format!("{name} {}", fmt_time(c.start));
            let clips = || t.clips.iter().filter(|c| !c.is_empty());
            let drawn_of = |b: &mut Builder, what: &str| -> Vec<Value> { clips().filter_map(|c| b.drawn(t, c, what, &at(c))).collect() };
            let push = |tracks: &mut Vec<Value>, kind: &str, name: &str, attribute: i32, mut segments: Vec<Value>| {
                if segments.is_empty() {
                    return;
                }
                let index = tracks.len();
                for s in &mut segments {
                    s["render_index"] = json!(index);
                }
                tracks.push(json!({ "attribute": attribute, "flag": 0, "id": hex(), "is_default_name": false, "name": name, "type": kind, "segments": segments }));
            };
            let (kind, segments) = match (pass, t.kind) {
                (0, TrackKind::Video | TrackKind::Sticker) => ("video", clips().filter_map(|c| b.picture(t, c, &at(c))).collect()),
                (0, TrackKind::Text) => {
                    let native: Vec<Value> = clips().filter(|c| !opts.drawn.contains_key(c.id.as_str())).filter_map(|c| b.text(t, c, &at(c))).collect();
                    push(&mut tracks, "text", &name, 0, native);
                    let drawn = drawn_of(&mut b, "文字（模板文字、花字、带动画的字）");
                    push(&mut tracks, "video", &format!("{name}（画好的）"), 0, drawn);
                    continue;
                }
                (0, TrackKind::Effect) => {
                    let drawn = drawn_of(&mut b, "画面特效（特效轨，只带得过去特效自己画出来的，作用在下面画面上的调色、模糊、抖动带不过去）");
                    if drawn.is_empty() {
                        for c in clips() {
                            b.notes.lose("画面特效（特效轨）", &at(c));
                        }
                    }
                    push(&mut tracks, "video", &name, 0, drawn);
                    continue;
                }
                (1, TrackKind::Audio) if !opts.stems.is_empty() => continue,
                (1, TrackKind::Audio) => ("audio", clips().filter_map(|c| b.sound(c, &at(c))).collect::<Vec<_>>()),
                (2, TrackKind::Caption) => {
                    let drawn = drawn_of(&mut b, "字幕（逐字高亮、字幕动画）");
                    let backup = !drawn.is_empty();
                    push(&mut tracks, "video", &format!("{name}（画好的）"), 0, drawn);
                    if let Some((mut track, task)) = b.subtitles(t, &name, now_ms) {
                        if backup {
                            b.notes.change("画成视频的字幕也保留了原文字和时间，要改字可打开原字幕、关掉画好的视频", &name);
                        }
                        let index = tracks.len();
                        for s in track["segments"].as_array_mut().into_iter().flatten() {
                            s["render_index"] = json!(index);
                        }
                        tracks.push(track);
                        tasks.push(task);
                    }
                    continue;
                }
                _ => continue,
            };
            let mut segments: Vec<Value> = segments;
            if segments.is_empty() {
                continue;
            }
            let index = tracks.len();
            for s in &mut segments {
                s["render_index"] = json!(index);
            }
            let attribute = if kind == "audio" && !query::track_audible(project, t) { 1 } else { 0 };
            tracks.push(json!({ "attribute": attribute, "flag": 0, "id": hex(), "is_default_name": false, "name": name, "type": kind, "segments": segments }));
        }
    }

    let fps = (opts.fps.unwrap_or(st.fps).as_f64() * 1000.0).round() / 1000.0;
    let draft_id = opts.id.clone().unwrap_or_else(upper_uuid);
    let platform = json!({ "app_id": 3704, "app_source": "lv", "app_version": "5.9.0", "os": "windows" });
    let name = file_name(folder);
    let mut info = json!({
        "canvas_config": { "width": st.width, "height": st.height, "ratio": "original" },
        "color_space": 0,
        "config": {
            "adjust_max_index": 1, "attachment_info": [], "combination_max_index": 1, "export_range": null, "extract_audio_last_index": 1,
            "lyrics_recognition_id": "", "lyrics_sync": true, "lyrics_taskinfo": [], "maintrack_adsorb": false, "material_save_mode": 0,
            "multi_language_current": "none", "multi_language_list": [], "multi_language_main": "none", "multi_language_mode": "none",
            "original_sound_last_index": 1, "record_audio_last_index": 1, "sticker_max_index": 1, "subtitle_keywords_config": null,
            "subtitle_recognition_id": "", "subtitle_sync": true, "subtitle_taskinfo": tasks, "system_font_list": [], "video_mute": false,
            "zoom_info_params": null,
        },
        "cover": null, "create_time": 0, "duration": duration, "extra_info": null, "fps": fps, "free_render_index_mode_on": false,
        "group_container": null, "id": draft_id, "keyframe_graph_list": [],
        "keyframes": { "adjusts": [], "audios": [], "effects": [], "filters": [], "handwrites": [], "stickers": [], "texts": [], "videos": [] },
        "last_modified_platform": platform, "platform": platform, "materials": b.materials, "mutable_config": null, "name": name,
        "new_version": "110.0.0", "relationships": [], "render_index_track_mode_on": false, "retouch_cover": null, "source": "default",
        "static_cover_image_path": "", "time_marks": null, "tracks": tracks, "update_time": 0, "version": 360000,
    });
    let library = b.library;
    let groups: Vec<Value> = [0, 1, 2, 3, 6, 7, 8].iter().map(|&t| json!({ "type": t, "value": if t == 0 { json!(library) } else { json!([]) } })).collect();
    let mut meta = json!({
        "cloud_package_completed_time": "", "draft_cloud_capcut_purchase_info": "", "draft_cloud_last_action_download": false,
        "draft_cloud_materials": [], "draft_cloud_purchase_info": "", "draft_cloud_template_id": "", "draft_cloud_tutorial_info": "",
        "draft_cloud_videocut_purchase_info": "", "draft_cover": "", "draft_deeplink_url": "",
        "draft_enterprise_info": { "draft_enterprise_extra": "", "draft_enterprise_id": "", "draft_enterprise_name": "", "enterprise_material": [] },
        "draft_fold_path": folder.display().to_string(), "draft_id": draft_id, "draft_is_ai_packaging_used": false, "draft_is_ai_shorts": false,
        "draft_is_ai_translate": false, "draft_is_article_video_draft": false, "draft_is_from_deeplink": "false", "draft_is_invisible": false,
        "draft_materials": groups,
        "draft_materials_copied_info": [], "draft_name": name, "draft_new_version": "", "draft_removable_storage_device": "",
        "draft_root_path": folder.parent().map(|p| p.display().to_string()).unwrap_or_default(),
        "draft_segment_extra_info": [], "draft_type": "", "tm_draft_cloud_completed": "", "tm_draft_cloud_modified": 0,
        "tm_draft_create": now_ms * 1000, "tm_draft_modified": now_ms * 1000, "tm_draft_removed": 0, "tm_duration": duration,
    });
    js_numbers(&mut info);
    js_numbers(&mut meta);
    (info, meta, b.notes.into_report(folder.to_path_buf()))
}
