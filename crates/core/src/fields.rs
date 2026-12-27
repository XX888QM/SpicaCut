
use crate::edit::{CLIP_FIXED, PROJECT_FIXED, TRACK_FIXED};
use crate::keyframe::{Ease, Prop};
use crate::model::*;
use serde::de::DeserializeOwned;
use serde_json::{json, Map, Value};

struct Note {
    suffix: &'static str,
    min: Option<f64>,
    max: Option<f64>,
    open: (bool, bool),
    unit: &'static str,
    enforced: bool,
    note: &'static str,
    values: &'static [&'static str],
}

const fn n(suffix: &'static str, min: Option<f64>, max: Option<f64>, unit: &'static str, note: &'static str) -> Note {
    Note { suffix, min, max, open: (false, false), unit, enforced: false, note, values: &[] }
}
const fn strict(mut x: Note) -> Note {
    x.enforced = true;
    x
}
const fn above(mut x: Note) -> Note {
    x.open.0 = true;
    x
}
const fn below(mut x: Note) -> Note {
    x.open.1 = true;
    x
}

const PX: &str = "舞台像素";
const EM: &str = "em（字号的倍数）";
const DEG: &str = "度，顺时针为正";
const US: &str = "微秒";
const R01: &str = "比例 0–1";
pub const VOICES: [&str; 20] =
    ["girl", "child", "uncle", "oldman", "whisper", "chipmunk", "monster", "robot", "alien", "shake", "phone", "walkie", "radio", "megaphone", "underwater", "ktv", "hall", "cave", "echo", "chorus"];
pub const EFFECTS: &[(&str, &str, &[EffectParam])] = &[
    ("chroma_key", "色度抠图", &[("color_rgb", "背景颜色（0xRRGGBB 整数）", 0.0, 16_777_215.0, 65_280.0), ("tolerance", "颜色容差", 0.0, 1.0, 0.5), ("softness", "边缘柔和", 0.0, 1.0, 0.3), ("spill", "去除绿边", 0.0, 1.0, 0.8)]),
    (
        "beauty",
        "美颜",
        &[
            ("smooth", "磨皮", 0.0, 1.0, 0.4),
            ("whiten", "美白", 0.0, 1.0, 0.2),
            ("sharpen", "清晰", 0.0, 1.0, 0.1),
            ("texture", "保留皮肤纹理", 0.0, 1.0, 0.6),
            ("blemish", "淡化瑕疵", 0.0, 1.0, 0.0),
            ("even", "匀肤", 0.0, 1.0, 0.0),
            ("highlights", "压低面部高光", 0.0, 1.0, 0.0),
            ("warm", "肤色冷暖", -1.0, 1.0, 0.0),
            ("rosy", "红润", 0.0, 1.0, 0.0),
            ("detail", "肤质细节", 0.0, 1.0, 0.0),
            ("dark_circles", "淡化黑眼圈", 0.0, 1.0, 0.0),
            ("eye_bright", "亮眼", 0.0, 1.0, 0.0),
            ("teeth", "美白牙齿", 0.0, 1.0, 0.0),
            ("lip", "唇色", 0.0, 1.0, 0.0),
            ("lip_rgb", "唇妆颜色（0xRRGGBB 整数）", 0.0, 16_777_215.0, 10_887_480.0),
            ("blush", "腮红", 0.0, 1.0, 0.0),
            ("blush_rgb", "腮红颜色（0xRRGGBB 整数）", 0.0, 16_777_215.0, 12_867_952.0),
            ("shadow", "眼影", 0.0, 1.0, 0.0),
            ("shadow_rgb", "眼影颜色（0xRRGGBB 整数）", 0.0, 16_777_215.0, 7_491_675.0),
        ],
    ),
    (
        "cutout",
        "智能抠像",
        &[
            ("softness", "边缘柔和", 0.0, 1.0, 0.3),
            ("mode", "抠像模式", 0.0, 4.0, 1.0),
            ("shrink", "边缘收缩", -1.0, 1.0, 0.0),
            ("despill", "去溢色", 0.0, 1.0, 0.35),
            ("color_rgb", "背景颜色（0xRRGGBB 整数）", 0.0, 16_777_215.0, 65_280.0),
            ("key_tolerance", "颜色容差", 0.0, 1.0, 0.25),
            ("key_softness", "颜色过渡", 0.0, 1.0, 0.15),
        ],
    ),
    ("reshape", "美型", &[("slim", "瘦脸", 0.0, 1.0, 0.4), ("eyes", "大眼", 0.0, 1.0, 0.3), ("jaw", "下颌收窄", 0.0, 1.0, 0.0), ("chin", "下巴长度", -1.0, 1.0, 0.0), ("nose", "瘦鼻", 0.0, 1.0, 0.0)]),
];
pub const EFFECT_LABELS_EN: &[(&str, &str)] = &[
    ("chroma_key", "Chroma Key"),
    ("chroma_key/color_rgb", "Key Color"),
    ("chroma_key/softness", "Edge Softness"),
    ("chroma_key/spill", "Remove Spill"),
    ("chroma_key/tolerance", "Tolerance"),
    ("beauty", "Beauty"),
    ("beauty/blemish", "Blemishes"),
    ("beauty/blush", "Blush"),
    ("beauty/blush_rgb", "Blush Color"),
    ("beauty/dark_circles", "Dark Circles"),
    ("beauty/detail", "Skin Detail"),
    ("beauty/even", "Even Tone"),
    ("beauty/eye_bright", "Bright Eyes"),
    ("beauty/highlights", "Face Highlights"),
    ("beauty/lip", "Lip Color"),
    ("beauty/lip_rgb", "Lipstick Color"),
    ("beauty/rosy", "Rosy"),
    ("beauty/shadow", "Eye Shadow"),
    ("beauty/shadow_rgb", "Eye Shadow Color"),
    ("beauty/sharpen", "Clarity"),
    ("beauty/smooth", "Smooth Skin"),
    ("beauty/teeth", "Whiten Teeth"),
    ("beauty/texture", "Keep Skin Texture"),
    ("beauty/warm", "Skin Warmth"),
    ("beauty/whiten", "Brighten"),
    ("cutout", "Smart Cutout"),
    ("cutout/softness", "Edge Softness"),
    ("cutout/mode", "Cutout Mode"),
    ("cutout/shrink", "Edge Shrink"),
    ("cutout/despill", "Despill"),
    ("cutout/color_rgb", "Key Color"),
    ("cutout/key_tolerance", "Tolerance"),
    ("cutout/key_softness", "Key Softness"),
    ("reshape", "Face Shaping"),
    ("reshape/chin", "Chin Length"),
    ("reshape/eyes", "Bigger Eyes"),
    ("reshape/jaw", "Narrow Jaw"),
    ("reshape/nose", "Slim Nose"),
    ("reshape/slim", "Slim Face"),
];
pub fn effect_label_en(key: &str) -> &'static str {
    EFFECT_LABELS_EN.iter().find(|x| x.0 == key).map_or("", |x| x.1)
}
pub type EffectParam = (&'static str, &'static str, f64, f64, f64);
pub const EFFECTS_NOT_DRAWN: [&str; 0] = [];
pub const NOT_DRAWN: &[(&str, &str, &str)] = &[];
pub const FILES: &[(&str, &str)] = &[("clip", "/source/path"), ("clip", "/visual/lut"), ("project", "/cover/image"), ("project", "/stage/background/path"), ("project", "/fonts/*/file")];

const LIB: &str = "素材库里的名字（render-fx 的 catalog.json / 花字预设），这里不列";

const NOTES: &[Note] = &[
    strict(n("/height", Some(20.0), Some(160.0), "像素", "轨道显示高度，恢复默认传 null")),
    n("/transform/x", None, None, PX, "画面中心相对舞台中心，向右为正"),
    n("/transform/y", None, None, PX, "画面中心相对舞台中心，向下为正"),
    strict(above(n("/transform/scale_x", Some(0.0), None, "倍", "1 = 原始框（contain 进舞台）；镜像用 flip_h"))),
    strict(above(n("/transform/scale_y", Some(0.0), None, "倍", "1 = 原始框；翻转用 flip_v"))),
    n("/transform/rotation", None, None, DEG, ""),
    strict(below(n("/crop/left", Some(0.0), Some(1.0), "素材画面宽的比例", "left + right < 1；裁剪不挪位置"))),
    strict(below(n("/crop/right", Some(0.0), Some(1.0), "素材画面宽的比例", "left + right < 1"))),
    strict(below(n("/crop/top", Some(0.0), Some(1.0), "素材画面高的比例", "top + bottom < 1"))),
    strict(below(n("/crop/bottom", Some(0.0), Some(1.0), "素材画面高的比例", "top + bottom < 1"))),
    n("/visual/corner_radius", Some(0.0), Some(0.5), "片段框短边的比例", "不是像素"),
    strict(n("/visual/opacity", Some(0.0), Some(1.0), R01, "")),
    strict(n("/visual/stroke/width", Some(0.0), Some(1000.0), PX, "片段框描边")),
    strict(n("/visual/mask_stroke/width", Some(0.0), Some(1000.0), PX, "沿蒙版边界描边，有蒙版才画")),
    strict(n("/visual/backdrop_blur", Some(0.0), Some(1000.0), PX, "模糊片段框内的下层，0 关闭")),
    strict(n("/visual/fade/size", Some(0.5), Some(50.0), "%", "左右按宽，上下按高")),
    n("/visual/shadow/x", None, None, PX, "向右偏移"),
    n("/visual/shadow/y", None, None, PX, "向下偏移"),
    strict(n("/visual/shadow/blur", Some(0.0), Some(1000.0), PX, "投影的高斯模糊 σ")),
    n("/visual/inner_shadow/x", None, None, PX, "向右偏移"),
    n("/visual/inner_shadow/y", None, None, PX, "向下偏移"),
    n("/visual/inner_shadow/spread", None, None, PX, "正值扩展，负值收缩"),
    strict(n("/visual/inner_shadow/blur", Some(0.0), Some(1000.0), PX, "内阴影的模糊半径")),
    n("/mask/x", None, None, "片段框宽的比例", "中心相对框中心的偏移"),
    n("/mask/y", None, None, "片段框高的比例", "中心相对框中心的偏移"),
    n("/mask/w", Some(0.0), None, "片段框宽的比例", ""),
    n("/mask/h", Some(0.0), None, "片段框高的比例", "镜面（mirror）是带子宽，片段框短边的比例"),
    n("/mask/rotation", None, None, DEG, ""),
    n("/mask/feather", Some(0.0), None, "片段框短边的比例", ""),
    n("/mask/radius", Some(0.0), None, "片段框短边的比例", "圆角矩形的圆角"),
    n("/adjust/brightness", Some(-1.0), Some(1.0), "", "0 不变；界面滑块 −100–100 要除以 100"),
    n("/adjust/contrast", Some(-1.0), Some(1.0), "", "0 不变"),
    n("/adjust/saturation", Some(-1.0), Some(1.0), "", "0 不变"),
    n("/adjust/exposure", Some(-1.0), Some(1.0), "", "1 = 加 2 档曝光"),
    n("/adjust/highlights", Some(-1.0), Some(1.0), "", "0 不变"),
    n("/adjust/shadows", Some(-1.0), Some(1.0), "", "0 不变"),
    n("/adjust/temperature", Some(-1.0), Some(1.0), "", "0 不变"),
    n("/adjust/tint", Some(-1.0), Some(1.0), "", "0 不变"),
    n("/adjust/sharpen", Some(0.0), Some(1.0), "", "0 不变"),
    n("/adjust/vignette", Some(0.0), Some(1.0), "", "0 不变"),
    n("/adjust/grain", Some(0.0), Some(1.0), "", "0 不变"),
    n("/adjust/blur", Some(0.0), Some(40.0), PX, "模糊（σ，同 CSS blur()）；滑块 0–40 够用，更大的 core 也收、照样画（界面参数.md）"),
    n("/adjust/glow", Some(0.0), Some(40.0), PX, "发光（光晕 σ）；滑块 0–40 够用，更大的 core 也收、照样画（界面参数.md）"),
    n("/adjust/hue", Some(-180.0), Some(180.0), "度", "色相旋转（CSS hue-rotate）；超出的 core 也收，按转一圈算（界面参数.md）"),
    n("/adjust/grayscale", Some(0.0), Some(1.0), R01, ""),
    n("/adjust/invert", Some(0.0), Some(1.0), R01, ""),
    n("/adjust/vibrance", Some(-1.0), Some(1.0), "", "自然饱和度（灰的颜色变得多、艳的少）；0 不变；界面 −100–100 要除以 100"),
    n("/adjust/whites", Some(-1.0), Some(1.0), "", "白色（最亮那一截）；0 不变；界面 −100–100 要除以 100"),
    n("/adjust/blacks", Some(-1.0), Some(1.0), "", "黑色（最暗那一截）；0 不变；界面 −100–100 要除以 100"),
    n("/adjust/brilliance", Some(-1.0), Some(1.0), "", "光感（中间调亮暗，最黑最白不动）；0 不变；界面 −100–100 要除以 100"),
    n("/adjust/fade", Some(0.0), Some(1.0), R01, "褪色（黑提起来、白压下去、颜色淡一点）；0 不变；界面 0–100 要除以 100"),
    n("/hue", Some(-1.0), Some(1.0), "", "HSL：往相邻的颜色转，1 = 往后一种（红→橙）转 45%、最多 0.06 圈；0 不变；界面 −100–100 要除以 100"),
    n("/saturation", Some(-1.0), Some(1.0), "", "HSL：1 = 这种颜色饱和度翻倍，-1 = 去掉这种颜色；0 不变"),
    n("/lightness", Some(-1.0), Some(1.0), "", "HSL：这种颜色亮（正）暗（负），灰的不变；0 不变"),
    n("/curves/master/*/*", Some(0.0), Some(1.0), "ACEScct 刻度 0–1", "曲线的点 [x, y]：总的"),
    n("/curves/red/*/*", Some(0.0), Some(1.0), "ACEScct 刻度 0–1", "曲线的点 [x, y]：红"),
    n("/curves/green/*/*", Some(0.0), Some(1.0), "ACEScct 刻度 0–1", "曲线的点 [x, y]：绿"),
    n("/curves/blue/*/*", Some(0.0), Some(1.0), "ACEScct 刻度 0–1", "曲线的点 [x, y]：蓝"),
    n("/wheels/shadows/r", Some(-0.8), Some(0.8), "", "色轮暗部往红推（负的往青）；0 不变"),
    n("/wheels/shadows/g", Some(-0.8), Some(0.8), "", "色轮暗部往绿推（负的往品红）；0 不变"),
    n("/wheels/shadows/b", Some(-0.8), Some(0.8), "", "色轮暗部往蓝推（负的往黄）；0 不变"),
    n("/wheels/shadows/level", Some(-0.8), Some(0.8), "", "色轮暗部外圈：亮暗；0 不变"),
    n("/wheels/midtones/r", Some(-0.9), Some(0.9), "", "色轮中间调往红推；0 不变"),
    n("/wheels/midtones/g", Some(-0.9), Some(0.9), "", "色轮中间调往绿推；0 不变"),
    n("/wheels/midtones/b", Some(-0.9), Some(0.9), "", "色轮中间调往蓝推；0 不变"),
    n("/wheels/midtones/level", Some(-0.9), Some(0.9), "", "色轮中间调外圈：亮暗；0 不变"),
    n("/wheels/highlights/r", Some(-0.8), Some(0.8), "", "色轮亮部往红推；0 不变"),
    n("/wheels/highlights/g", Some(-0.8), Some(0.8), "", "色轮亮部往绿推；0 不变"),
    n("/wheels/highlights/b", Some(-0.8), Some(0.8), "", "色轮亮部往蓝推；0 不变"),
    n("/wheels/highlights/level", Some(-0.8), Some(0.8), "", "色轮亮部外圈：亮暗；0 不变"),
    n("/filter/intensity", Some(0.0), Some(1.0), R01, ""),
    n("/visual/effects/*/params/*", None, None, "", "画面效果的参数见顶上的 effects（照 crates/render/界面参数.md）：0–1（美颜的 warm、美型的 chin、抠像的 shrink 是 -1–1），抠像的 mode 是 0–4 整数，*_rgb 是 0xRRGGBB 整数；界面 0–100% 要除以 100"),
    n("/source/params/*", None, None, "", "特效轨的特效参数：intensity 0–1、speed 0.25–4、seed 0–999（render-fx 目录）"),
    above(n("/duration", Some(0.0), None, US, "")),
    strict(n("/audio/volume", Some(0.0), Some(10.0), "倍（线性）", "1 = 原声，0 = 静音；随时间变打 volume 关键帧")),
    n("/audio/fade_in", Some(0.0), None, US, "比片段长会被夹到片段长"),
    n("/audio/fade_out", Some(0.0), None, US, "比片段长会被夹到片段长"),
    Note { values: &VOICES, ..n("/audio/voice", None, None, "", "变声；去掉给 null") },
    n("/audio/muted", None, None, "", "单段静音：true 这一段不出声，音量、音量点留着"),
    strict(above(n("/size", Some(0.0), None, PX, "字号；别的长度都是 em，跟着字号变"))),
    strict(n("/weight", Some(100.0), Some(900.0), "", "字重，400 常规、700 粗；不是 bold 开关")),
    n("/letter_spacing", None, None, EM, "不是像素"),
    above(n("/line_height", Some(0.0), None, "倍（字号的倍数）", "")),
    n("/strokes/*/width", Some(0.0), None, EM, "从字边往外的厚度"),
    n("/shadows/*/x", None, None, EM, ""),
    n("/shadows/*/y", None, None, EM, ""),
    n("/shadows/*/blur", Some(0.0), None, EM, "不偏移的模糊阴影就是发光"),
    n("/background/opacity", Some(0.0), Some(1.0), R01, "底框不透明度"),
    n("/background/radius", Some(0.0), None, EM, ""),
    n("/background/pad_x", Some(0.0), None, EM, ""),
    n("/background/pad_y", Some(0.0), None, EM, ""),
    strict(above(n("/source/max_width", Some(0.0), Some(1.0), "画面宽的比例", "文字自动换行，不给只按手动换行"))),
    strict(above(n("/caption_style/max_width", Some(0.0), Some(1.0), "画面宽的比例", "不给按横竖 0.9 / 0.84"))),
    n("/runs/*/from", Some(0.0), None, "第几个字", "从 0 数，按字数（不是字节）"),
    strict(above(n("/runs/*/to", Some(0.0), None, "第几个字", "不含这个字；超出字数的部分不画"))),
    strict(above(n("/runs/*/size", Some(0.0), None, "倍（整段字号的倍数）", "1.5 = 比整段大一半"))),
    strict(n("/runs/*/weight", Some(100.0), Some(900.0), "", "字重")),
    n("/fonts/*/file", None, None, "相对草稿文件夹的路径", "assets/fonts/ 里；找不到时用默认字体画、给提醒"),
    strict(above(n("/stage/width", Some(0.0), None, "像素", ""))),
    strict(above(n("/stage/height", Some(0.0), None, "像素", ""))),
    strict(above(n("/fps/num", Some(0.0), None, "", "帧率 = num / den"))),
    strict(above(n("/fps/den", Some(0.0), None, "", ""))),
    n("/cover/at", Some(0.0), None, US, "时间线时间"),
    n("/cover/main", Some(0.0), None, "", "主封面是 designs 的第几张（从 0 数）"),
    strict(n("/motion_blur/samples", Some(2.0), Some(64.0), "个", "运动模糊：一帧取几个时刻（现版默认 8）；越多影子越顺、导出越慢")),
    strict(n("/motion_blur/shutter", Some(0.0), Some(1.0), "一帧时长的比例", "运动模糊的快门：0.5 = 180°（现版默认），1 = 360°；影子长 = 一帧挪的距离 × shutter")),
];

const SHAPES: &[(&str, &str)] = &[
    ("/visual/fill", r##"{"type":"color","color":"#RRGGBB"} | {"type":"blur"} | {"type":"cover"}，片段纯色铺底、模糊铺底或放大铺满，null 去掉"##),
    ("/fill", r##"{"solid": "#RRGGBB"} 或 {"linear": {"angle": 度（CSS：0 从下往上、180 从上往下）, "stops": [[位置 0–1, "#RRGGBB"], …]}}"##),
    ("/background/paint", r##"同 fill：{"solid": "#RRGGBB"} 或 {"linear": {…}}"##),
    ("/cover/designs", r##"[{"width": 宽, "height": 高（64–4096，封面像素）, "background": {"type": "frame", "at": 微秒} | {"type": "image", "path": "相对草稿文件夹"} | {"type": "color", "color": "#RRGGBB"} | {"type": "gradient", "preset": 0–5}, "crop"?: [左, 上, 宽, 高]（底图摆在哪，封面像素；不给是铺满居中）, "adjust"?: {"brightness", "contrast", "saturation": -1–1, "blur": 封面像素}, "layers": [{"source": 文字 {"type": "text", "text", "style", "word_art"?}（字号是封面像素）或贴纸 {"type": "sticker", "name"}, "x", "y": 中心 0–1, "scale": 倍数} | {"subject": "遮罩图，相对草稿"}]（从下往上）}]，每种比例一张；engine 的 yunxin.cover-save 存并出图"##),
    ("/stage/background", r##"{"type": "color", "color": "#RRGGBB"} | {"type": "blur", "amount": 0.8–1（不到 0.8 按 0.8 画：防看清人脸车牌的下限，render 的 MIN_FILL_BLUR）} | {"type": "image", "path": "相对草稿文件夹"}"##),
    ("/keyframes", r#"按属性名放 [{"at": 素材时间微秒, "value": 数, "ease": 缓动}]；用 set_keyframe / remove_keyframe 改，别整块写"#),
    ("/source/words", r#"[{"text", "start", "end"}]，素材时间微秒；用 edit_cue 改"#),
    ("/meta", r#"{"键": "字"}，随便记"#),
];

const TEMPLATE: &str = "模板参数，格式由模板模块定，core 不看";

const SKIP: &[&str] = &["/face_mask", "/steady", "/matte", "/face_points","/source/type", "/source/path", "/source/duration", "/source/stream", "/source/at", "/source/tracks", "/transition", "/markers"];

fn note_of(path: &str) -> Option<&'static Note> {
    NOTES.iter().filter(|n| path.ends_with(n.suffix)).max_by_key(|n| n.suffix.len())
}

fn pointer(path: &str) -> String {
    path.split('/').map(|s| if s == "*" { "0" } else { s }).collect::<Vec<_>>().join("/")
}

fn variants<T: DeserializeOwned>(root: &Value, path: &str) -> Option<Vec<String>> {
    let mut v = root.clone();
    *v.pointer_mut(&pointer(path))? = json!("~?~");
    let e = serde_json::from_value::<T>(v).err()?.to_string();
    let rest = e.strip_prefix("unknown variant `~?~`, expected ")?;
    Some(rest.split('`').skip(1).step_by(2).map(String::from).collect())
}

fn required<T: DeserializeOwned>(full: &Value, path: &str) -> Vec<String> {
    let (mut obj, mut out) = (Map::new(), Vec::new());
    loop {
        let mut v = full.clone();
        let Some(slot) = v.pointer_mut(&pointer(path)) else { return out };
        *slot = Value::Object(obj.clone());
        let Err(e) = serde_json::from_value::<T>(v) else { return out };
        let msg = e.to_string();
        let Some(name) = msg.strip_prefix("missing field `").and_then(|r| r.split('`').next()) else { return out };
        let Some(x) = full.pointer(&format!("{}/{name}", pointer(path))) else { return out };
        obj.insert(name.into(), x.clone());
        out.push(name.to_string());
    }
}

pub(crate) fn is_color(s: &str) -> bool {
    s.starts_with('#') && matches!(s.len(), 7 | 9) && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

fn walk<T: DeserializeOwned>(full: &Value, plain: &Value, at: &Value, path: String, on: &Value, under: &str, out: &mut Vec<Value>) {
    if SKIP.iter().any(|s| path.ends_with(s)) {
        return;
    }
    let default = plain.pointer(&pointer(&path)).cloned();
    let optional = !path.is_empty() && {
        let mut v = full.clone();
        v.pointer_mut(&pointer(&path)).map(|x| *x = Value::Null).is_some() && serde_json::from_value::<T>(v).is_ok()
    };
    let mut e = Map::new();
    e.insert("path".into(), json!(path));
    if !under.is_empty() {
        e.insert("under".into(), json!(under));
    }
    if path == "/visual/legacy_filter" {
        e.insert("type".into(), json!("array"));
        e.insert("items".into(), json!({ "type": "pair", "0": { "type": "enum", "values": LEGACY_FILTERS }, "1": { "type": "number", "unit": "hue-rotate 是度（可以是负的），别的是倍数、不能是负的（1 = 不变；grayscale、invert、sepia 是 0–1 的比例）" } }));
        e.insert("note".into(), json!("旧版滤镜（从旧草稿带来的 CSS 颜色滤镜链，界面叫「旧版滤镜」）：[[\"contrast\", 1.5], [\"saturate\", 1.8]] 这样按先后做，别的名字 core 拒。只读：界面不出控件，只显示一行；「去掉」写 []（core 不收 null）。画面照 CSS 公式烤进片段的 3D 表"));
        finish(&mut e, optional, default, on, out);
        return;
    }
    let shape = SHAPES.iter().find(|(s, _)| path.ends_with(s)).map(|s| s.1).or_else(|| (path == "/source/params" && on == "template").then_some(TEMPLATE));
    if let Some(shape) = shape {
        e.insert("type".into(), json!(if path == "/cover/designs" { "array" } else { "object" }));
        e.insert("shape".into(), json!(shape));
    } else {
        match at {
            Value::Object(m) => {
                let inner = if optional { path.as_str() } else { under };
                if (optional || path.ends_with("/*")) && !path.is_empty() {
                    e.insert("type".into(), json!("object"));
                    e.insert("required".into(), json!(required::<T>(full, &path)));
                    e.insert("note".into(), json!("整个写给对象，required 里的要给"));
                    finish(&mut e, optional, None, on, out);
                }
                if path.ends_with("/params") {
                    if let Some(v) = m.values().next() {
                        walk::<T>(full, plain, v, format!("{path}/*"), on, inner, out);
                    }
                    return;
                }
                for (k, v) in m {
                    walk::<T>(full, plain, v, format!("{path}/{}", k.replace('~', "~0").replace('/', "~1")), on, inner, out);
                }
                return;
            }
            Value::Array(a) => {
                e.insert("type".into(), json!("array"));
                e.insert("note".into(), json!("整个数组一起写，或者用 /序号 改一项、/序号 等于长度是加一项"));
                finish(&mut e, optional, default, on, out);
                if let Some(first) = a.first() {
                    walk::<T>(full, plain, first, format!("{path}/*"), on, if optional { &path } else { under }, out);
                }
                return;
            }
            Value::Bool(_) => {
                e.insert("type".into(), json!("bool"));
            }
            Value::Number(x) => {
                e.insert("type".into(), json!(if x.is_f64() { "number" } else { "integer" }));
            }
            Value::String(s) if is_color(s) => {
                e.insert("type".into(), json!("color"));
                e.insert("note".into(), json!("#RRGGBB 或 #RRGGBBAA"));
            }
            Value::String(_) => match variants::<T>(full, &path) {
                Some(vs) => {
                    e.insert("type".into(), json!("enum"));
                    e.insert("values".into(), json!(vs));
                }
                None => {
                    e.insert("type".into(), json!("string"));
                }
            },
            Value::Null => {
                e.insert("type".into(), json!("null"));
            }
        }
    }
    if let Some(nt) = note_of(&path) {
        if let Some(m) = nt.min {
            e.insert(if nt.open.0 { "min_exclusive" } else { "min" }.into(), json!(m));
        }
        if let Some(m) = nt.max {
            e.insert(if nt.open.1 { "max_exclusive" } else { "max" }.into(), json!(m));
        }
        if !nt.unit.is_empty() {
            e.insert("unit".into(), json!(nt.unit));
        }
        if nt.enforced {
            e.insert("enforced".into(), json!(true));
        }
        if !nt.values.is_empty() {
            e.insert("type".into(), json!("enum"));
            e.insert("values".into(), json!(nt.values));
        }
        if !nt.note.is_empty() {
            e.insert("note".into(), json!(nt.note));
        }
    }
    let from_library = path.ends_with("/word_art") || (path.ends_with("/name") && (path.contains("/filter/") || path.contains("/effects/") || path.contains("/anim/") || path == "/source/name"));
    if from_library {
        e.entry("note").or_insert(json!(LIB));
    }
    finish(&mut e, optional, default, on, out);
}

fn finish(e: &mut Map<String, Value>, optional: bool, default: Option<Value>, on: &Value, out: &mut Vec<Value>) {
    if optional {
        e.insert("optional".into(), json!(true));
    }
    if let Some(d) = default.filter(|d| !d.is_object()) {
        e.insert("default".into(), d);
    }
    if !on.is_null() {
        e.insert("on".into(), on.clone());
    }
    out.push(Value::Object(std::mem::take(e)));
}

fn text_style_full() -> TextStyle {
    TextStyle {
        strokes: vec![Stroke { color: Color::BLACK, width: 0.1 }],
        shadows: vec![Shadow { color: Color::BLACK, x: 0.05, y: 0.05, blur: 0.1 }],
        background: Some(TextBox { paint: Paint::Solid(Color::BLACK), opacity: 0.5, radius: 0.2, pad_x: 0.3, pad_y: 0.1 }),
        ..Default::default()
    }
}

fn anims_full() -> Animations {
    let a = |name: &str| Some(Anim { name: name.into(), duration: 500_000 });
    Animations { enter: a("in-fade"), exit: a("out-fade"), looped: a("loop-push") }
}

fn clip_full(source: Source) -> Clip {
    let mut c = Clip::new("c1".into(), source, 0, 0, 1_000_000);
    c.name = "片段".into();
    c.visual.mask = Some(Mask { shape: MaskShape::Ellipse, x: 0.0, y: 0.0, w: 0.5, h: 0.5, rotation: 0.0, feather: 0.0, radius: 0.0, invert: false });
    c.visual.stroke = Some(ClipStroke { color: Color::WHITE, width: 2.0, position: StrokePosition::Inside, style: StrokeStyle::Solid });
    c.visual.mask_stroke = c.visual.stroke.clone();
    c.visual.shadow = Some(Shadow { color: Color::BLACK, y: 8.0, blur: 24.0, ..Default::default() });
    c.visual.inner_shadow = Some(InnerShadow { color: Color::BLACK, y: 4.0, blur: 12.0, ..Default::default() });
    c.visual.fade = Some(EdgeFade { left: true, size: 15.0, ..Default::default() });
    c.visual.fill = Some(ClipFill::Blur);
    c.visual.filter = Some(FilterRef { name: "cream".into(), intensity: 1.0 });
    c.visual.lut = Some("look.cube".into());
    c.visual.effects = vec![EffectRef { name: "glow".into(), params: [("intensity".to_string(), 1.0)].into() }];
    c.visual.anim = anims_full();
    let band = HslBand { hue: 0.1, saturation: 0.1, lightness: 0.1 };
    c.visual.hsl = Hsl { red: band.clone(), orange: band.clone(), yellow: band.clone(), green: band.clone(), cyan: band.clone(), blue: band.clone(), purple: band.clone(), magenta: band };
    let bend = vec![[0.5, 0.6]];
    c.visual.curves = Curves { master: bend.clone(), red: bend.clone(), green: bend.clone(), blue: bend };
    let w = Wheel { r: 0.1, g: 0.1, b: 0.1, level: 0.1 };
    c.visual.wheels = Wheels { shadows: w.clone(), midtones: w.clone(), highlights: w };
    c.visual.legacy_filter = vec![("contrast".into(), 1.5)];
    c.audio.voice = Some("girl".into());
    c.audio.muted = true;
    c.disabled = true;
    c
}

fn sources() -> Vec<(&'static str, Source)> {
    vec![
        ("video", Source::Video { path: "a.mp4".into(), duration: Some(1_000_000) }),
        ("image", Source::Image { path: "a.png".into() }),
        ("audio", Source::Audio { path: "a.m4a".into(), duration: Some(1_000_000), stream: Some(0) }),
        ("freeze", Source::Freeze { path: "a.mp4".into(), at: 0 }),
        ("text", Source::Text(Box::new(TextContent { text: "字".into(), style: text_style_full(), max_width: Some(0.75), word_art: Some("gold".into()), runs: vec![TextRun { from: 0, to: 1, font: Some("Songti SC".into()), size: Some(1.5), weight: Some(700), color: Some(Color::WHITE) }] }))),
        ("cue", Source::Cue(CueContent { text: "字".into(), words: vec![WordTime { text: "字".into(), start: 0, end: 1 }], second: Some("word".into()) })),
        ("sticker", Source::Sticker { name: "heart".into() }),
        ("effect", Source::Effect { name: "snow".into(), params: [("intensity".to_string(), 1.0)].into() }),
        ("template", Source::Template { template: "t".into(), params: json!({}), duration: Some(1_000_000) }),
        ("solid", Source::Solid { color: Color::BLACK }),
        ("compound", Source::Compound { tracks: vec![] }),
    ]
}

fn to_json<T: serde::Serialize>(x: &T) -> Value {
    serde_json::to_value(x).unwrap_or_default()
}

pub fn manifest() -> Value {
    let kinds: Vec<&str> = sources().iter().map(|s| s.0).collect();
    let visual: Vec<&str> = kinds.iter().copied().filter(|k| *k != "audio").collect();
    let sound = ["video", "audio", "compound"];

    let mut clip = Vec::new();
    let full = to_json(&clip_full(sources()[0].1.clone()));
    let mut plain = to_json(&Clip::new("c1".into(), sources()[0].1.clone(), 0, 0, 1_000_000));
    plain["visual"]["hsl"] = Hsl::NAMES.iter().map(|k| (k.to_string(), to_json(&HslBand::default()))).collect::<Map<_, _>>().into();
    plain["visual"]["curves"] = json!({ "master": [], "red": [], "green": [], "blue": [] });
    plain["visual"]["wheels"] = ["shadows", "midtones", "highlights"].iter().map(|k| (k.to_string(), to_json(&Wheel::default()))).collect::<Map<_, _>>().into();
    plain["visual"]["legacy_filter"] = json!([]);
    for (k, v) in full.as_object().into_iter().flatten() {
        let on = match k.as_str() {
            "visual" => json!(visual),
            "audio" => json!(sound),
            _ => Value::Null,
        };
        if k != "source" && !CLIP_FIXED.contains(&format!("/{k}").as_str()) {
            walk::<Clip>(&full, &plain, v, format!("/{k}"), &on, "", &mut clip);
        }
    }
    for (kind, src) in sources() {
        let full = to_json(&clip_full(src.clone()));
        let plain_src = match &src {
            Source::Text(t) => Source::Text(Box::new(TextContent { text: t.text.clone(), ..Default::default() })),
            Source::Cue(q) => Source::Cue(CueContent { text: q.text.clone(), ..Default::default() }),
            s => s.clone(),
        };
        let plain = to_json(&Clip::new("c1".into(), plain_src, 0, 0, 1_000_000));
        walk::<Clip>(&full, &plain, &full["source"], "/source".into(), &json!(kind), "", &mut clip);
    }
    for p in Prop::ALL {
        let mut c = clip_full(sources()[0].1.clone());
        if let Some(slot) = p.slot(&mut c) {
            *slot = 12345.5;
        }
        let v = to_json(&c);
        if let Some(e) = clip.iter_mut().find(|e| e["path"].as_str().and_then(|path| v.pointer(path)) == Some(&json!(12345.5))) {
            e["keyframe"] = to_json(&p);
        }
    }

    let mut track = Vec::new();
    let mut t = Track::new("t1".into(), TrackKind::Caption);
    t.name = "字幕".into();
    t.height = Some(64);
    let cs = t.caption_style.get_or_insert_with(Default::default);
    (cs.text, cs.highlight, cs.second, cs.max_width, cs.anim) = (text_style_full(), Some(Color::WHITE), Some(text_style_full()), Some(0.84), anims_full());
    let mut cue = Clip::new("c1".into(), Source::Cue(CueContent::default()), 0, 0, 1_000_000);
    let inherited = to_json(&cue);
    cue.caption_style = Some(cs.clone());
    let single = to_json(&cue);
    walk::<Clip>(&single, &inherited, &single["caption_style"], "/caption_style".into(), &json!("cue"), "", &mut clip);
    let (full, plain) = (to_json(&t), to_json(&Track::new("t1".into(), TrackKind::Caption)));
    for (k, v) in full.as_object().into_iter().flatten() {
        if !TRACK_FIXED.contains(&format!("/{k}").as_str()) {
            let on = if k == "caption_style" { json!(["caption"]) } else { Value::Null };
            walk::<Track>(&full, &plain, v, format!("/{k}"), &on, "", &mut track);
        }
    }

    let mut project = Vec::new();
    let mut p = Project::new(1080, 1920, crate::time::Fps::new(30, 1));
    p.name = "草稿".into();
    p.cover = Some(Cover {
        at: Some(0),
        image: Some("cover.png".into()),
        text: Some("标题".into()),
        sub: Some("副标题".into()),
        style: Some("classic".into()),
        designs: vec![CoverDesign { width: 1080, height: 1440, background: CoverBackground::default(), crop: None, adjust: Adjust::default(), layers: Vec::new() }],
        main: Some(0),
    });
    p.meta.insert("作者".into(), String::new());
    p.stage.motion_blur = Some(MotionBlur::default());
    p.fonts = vec![DraftFont { family: "My Font".into(), file: "assets/fonts/my.ttf".into() }];
    let (full, plain) = (to_json(&p), to_json(&Project::new(1080, 1920, crate::time::Fps::new(30, 1))));
    for (k, v) in full.as_object().into_iter().flatten() {
        if !PROJECT_FIXED.contains(&format!("/{k}").as_str()) {
            walk::<Project>(&full, &plain, v, format!("/{k}"), &Value::Null, "", &mut project);
        }
    }

    json!({
        "version": 1,
        "about": "core 能改的属性。clip 给 set（{op:set, clip, path, value}），track 给 set_track，project 给 set_project。path 里的 * 是数组序号或者随便的键。on：哪些素材的片段有这一项（不写是都有）。min/max 含两头，min_exclusive/max_exclusive 不含；enforced 为 true 时 core 自己会拒绝超出的，否则超出 core 不拦但画出来不对。optional：可以给 null 去掉。under：它在一个可选的对象里，那个对象不在时要先整个加上（照它的 required）。keyframe：这一项能打关键帧，用 set_keyframe 的 prop 名。effects：visual.effects 认得的 name 和 params（照 crates/render/界面参数.md）；effects_not_drawn 是画面不画的（界面要藏）；files 是值为文件路径的地方（相对草稿文件夹），别的 path 都不是文件；not_drawn 是能写、画面还不画的字段（界面不许出控件）。",
        "clip": clip,
        "track": track,
        "project": project,
        "refused": { "clip": CLIP_FIXED, "track": TRACK_FIXED, "project": PROJECT_FIXED },
        "effects": EFFECTS.iter().map(|(name, label, params)| (name.to_string(), json!({
            "label": label,
            "label_en": effect_label_en(name),
            "params": params.iter().map(|(k, l, lo, hi, d)| (k.to_string(), json!({ "label": l, "label_en": effect_label_en(&format!("{name}/{k}")), "type": if k.ends_with("_rgb") || (*name == "cutout" && *k == "mode") { "integer" } else { "number" }, "min": lo, "max": hi, "default": d }))).collect::<Map<_, _>>(),
        }))).collect::<Map<_, _>>(),
        "effects_not_drawn": EFFECTS_NOT_DRAWN,
        "files": FILES.iter().map(|(scope, path)| json!({ "scope": scope, "path": path })).collect::<Vec<_>>(),
        "not_drawn": NOT_DRAWN.iter().map(|(scope, path, why)| json!({ "scope": scope, "path": path, "why": why })).collect::<Vec<_>>(),
        "keyframe": { "props": Prop::ALL.iter().map(to_json).collect::<Vec<_>>(), "eases": variants::<Ease>(&json!("linear"), "").unwrap_or_default() },
    })
}
