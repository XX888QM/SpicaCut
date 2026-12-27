
use serde::de::DeserializeOwned;
use serde_json::{json, Map, Value};

fn ty(t: &str, about: &str) -> Value {
    json!({ "type": t, "description": about })
}
fn id(about: &str) -> Value {
    ty("string", about)
}
fn ids(about: &str) -> Value {
    json!({ "type": "array", "items": { "type": "string" }, "description": about })
}
fn yes(about: &str) -> Value {
    ty("boolean", about)
}
fn text(about: &str) -> Value {
    ty("string", about)
}
fn one_of(values: &[&str], about: &str) -> Value {
    json!({ "type": "string", "enum": values, "description": about })
}
fn ranged(t: &str, min: f64, max: f64, about: &str) -> Value {
    json!({ "type": t, "minimum": min, "maximum": max, "description": about })
}
fn file(kind: &str, about: &str) -> Value {
    json!({ "type": "string", "x-file": kind, "description": about })
}
fn files(about: &str) -> Value {
    json!({ "type": "array", "items": { "type": "string", "x-file": "read" }, "description": about })
}
fn obj(props: &[(&str, Value)], required: &[&str]) -> Value {
    let p: Map<String, Value> = props.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    json!({ "type": "object", "properties": p, "required": required, "additionalProperties": false })
}

fn variants<T: DeserializeOwned>() -> Vec<String> {
    let e = serde_json::from_value::<T>(json!("~?~")).err().map(|e| e.to_string()).unwrap_or_default();
    e.split_once("expected ").map(|(_, r)| r.split('`').skip(1).step_by(2).map(String::from).collect()).unwrap_or_default()
}

pub fn voice_modes() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = [("denoise", "去掉杂音"), ("enhance", "人声增强"), ("off", "还原原声"), ("vocals", "只留人声"), ("accompaniment", "去掉人声")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    for id in yunxin_core::fields::VOICES {
        let name = yunxin_audio::voice::Voice::from_id(id).map_or(id.to_string(), |x| x.name().to_string());
        v.push((id.to_string(), name));
    }
    v
}

pub const LABELS_EN: &[(&str, &str)] = &[
    ("暖白金", "Warm White Gold"),
    ("清爽蓝", "Fresh Blue"),
    ("黑金", "Black Gold"),
    ("活力橙", "Lively Orange"),
    ("大红", "Bold Red"),
    ("暖橙", "Warm Orange"),
    ("春绿", "Spring Green"),
    ("黄黑", "Yellow Black"),
    ("暖金", "Warm Gold"),
    ("口播", "Talking Video"),
    ("产品介绍", "Product Intro"),
    ("活动促销", "Promotion"),
    ("帧融合", "Frame Blending"),
    ("关闭补帧", "Remove Interpolation"),
    ("光流", "Optical Flow"),
    ("去掉杂音", "Remove Noise"),
    ("人声增强", "Enhance Voice"),
    ("还原原声", "Restore Original"),
    ("只留人声", "Voice Only"),
    ("去掉人声", "Remove Voice"),
    ("少女", "Girl"),
    ("童声", "Child"),
    ("大叔", "Uncle"),
    ("老爷爷", "Old Man"),
    ("悄悄话", "Whisper"),
    ("花栗鼠", "Chipmunk"),
    ("怪兽", "Monster"),
    ("机器人", "Robot"),
    ("外星人", "Alien"),
    ("发抖", "Shaky"),
    ("电话", "Phone"),
    ("对讲机", "Walkie-Talkie"),
    ("老收音机", "Old Radio"),
    ("大喇叭", "Megaphone"),
    ("水下", "Underwater"),
    ("KTV", "Karaoke"),
    ("大礼堂", "Hall"),
    ("山洞", "Cave"),
    ("回声", "Echo"),
    ("合唱", "Chorus"),
    ("原声", "Original"),
    ("每一拍", "Every beat"),
    ("每两拍", "Every 2 beats"),
    ("每四拍", "Every 4 beats"),
    ("每八拍", "Every 8 beats"),
    ("放大一下", "Quick Zoom"),
    ("闪白", "White Flash"),
    ("闪黑", "Black Flash"),
    ("虚一下", "Blur Pulse"),
    ("左右", "Side by Side"),
    ("上下", "Top and Bottom"),
    ("画中画", "Picture in Picture"),
    ("三分", "Three Panels"),
    ("四宫格", "Four Panels"),
    ("去掉分屏", "Remove Split Screen"),
    ("快速人像", "Fast Portrait"),
    ("人像细节", "Portrait Detail"),
    ("精细主体", "Detailed Subject"),
    ("色度抠像", "Chroma Key"),
    ("人像边缘精修", "Portrait Edge Refinement"),
    ("去掉风格", "Remove Look"),
    ("30 套模板", "Templates"),
    ("文字模板", "Text Templates"),
    ("一键成片", "One-Click Video"),
    ("燃起来", "Fired Up"),
    ("旅行明信片", "Travel Postcard"),
    ("开班招生", "Class Enrollment"),
    ("我的一天", "My Day"),
    ("双十一大促", "Singles' Day Sale"),
    ("慢慢来", "Slow Down"),
    ("新品首发", "New Arrival"),
    ("新车到店", "New Car In Store"),
    ("招人啦", "We're Hiring"),
    ("带你看房", "House Tour"),
    ("带货喊麦", "Live Sales Pitch"),
    ("一周穿搭", "Outfits of the Week"),
    ("年货节", "New Year Shopping"),
    ("招牌三道菜", "Three Signature Dishes"),
    ("中秋团圆", "Mid-Autumn Reunion"),
    ("指尖上新", "New Nail Designs"),
    ("新店开业", "Grand Opening"),
    ("店庆派对", "Anniversary Party"),
    ("好物种草", "Product Picks"),
    ("客户好评", "Customer Reviews"),
    ("六一八大放价", "618 Big Sale"),
    ("老房变新家", "Home Makeover"),
    ("周末开车去哪玩", "Weekend Road Trip"),
    ("变美前后", "Before and After"),
    ("买家晒单", "Buyer Showcase"),
    ("春节拜年", "Spring Festival Greetings"),
    ("山里的民宿", "Mountain Guesthouse"),
    ("口播包装", "Talking Video Package"),
    ("三个小知识", "Three Quick Tips"),
    ("巷子里的小店", "Little Shop in the Alley"),
    ("竖条标题", "Side Bar Title"),
    ("色块标题", "Color Block Title"),
    ("大字报", "Big Poster"),
    ("章节", "Chapter"),
    ("人名条", "Name Bar"),
    ("地址条", "Address Bar"),
    ("电话条", "Phone Bar"),
    ("爆炸价", "Price Burst"),
    ("优惠券", "Coupon"),
    ("原价现价", "Was / Now Price"),
    ("重点词", "Key Word"),
    ("三条卖点", "Three Selling Points"),
    ("金句", "Quote"),
    ("对话气泡", "Speech Bubble"),
    ("点关注", "Follow Us"),
    ("三二一", "3-2-1 Countdown"),
    ("经典", "Classic"),
    ("抖音", "Douyin"),
    ("快手", "Kuaishou"),
    ("视频号", "WeChat Channels"),
    ("小红书", "Xiaohongshu"),
    ("B站", "Bilibili"),
];

pub fn label_en(value: &str, zh: &str) -> Option<&'static str> {
    if let Some(x) = LABELS_EN.iter().find(|x| x.0 == zh) {
        return Some(x.1);
    }
    if let Some(i) = yunxin_render_text::presets::WORD_ART.iter().position(|w| w.0 == value && w.1 == zh) {
        return yunxin_render_text::presets::WORD_ART_EN.iter().find(|e| e.0 == yunxin_render_text::presets::WORD_ART[i].0).map(|e| e.1);
    }
    let fx = yunxin_render_fx::catalog::catalog();
    fx.effects.iter().chain(&fx.looks).chain(&fx.filters).find(|x| x.name == zh && (x.id == value || x.id.trim_start_matches("look-") == value)).map(|x| x.name_en).filter(|n| !n.is_empty())
}

fn with_english(v: &mut Value) {
    match v {
        Value::Object(m) => {
            if let Some(Value::Object(labels)) = m.get("labels") {
                let en: Map<String, Value> = labels.iter().filter_map(|(k, zh)| label_en(k, zh.as_str()?).map(|e| (k.clone(), json!(e)))).collect();
                m.insert("labels_en".into(), Value::Object(en));
            }
            m.values_mut().for_each(with_english);
        }
        Value::Array(a) => a.iter_mut().for_each(with_english),
        _ => {}
    }
}

pub fn input(name: &str) -> Option<Value> {
    let mut v = input_zh(name)?;
    with_english(&mut v);
    Some(v)
}

fn input_zh(name: &str) -> Option<Value> {
    let name = name.strip_prefix("yunxin.").unwrap_or(name);
    let name = ALIASES.iter().find(|a| a.0 == name).map_or(name, |a| a.1);
    let clip = || id("片段 id（不给是主轨上那段口播）");
    let caption_ids = |about: &str| json!({ "type": "array", "items": { "type": "string" }, "minItems": 1, "description": about });
    let film_texts = || -> Vec<(&'static str, Value)> {
        crate::film::TEXTS.iter().map(|k| (*k, text("模板上的字"))).collect()
    };
    Some(match name {
        "talk-listen" => obj(&[("clip", clip()), ("again", yes("true 重新听"))], &[]),
        "talk-read" => obj(&[("clip", clip())], &[]),
        "talk-fix" => obj(&[("clip", clip()), ("line", ranged("integer", 0.0, 1e6, "第几行")), ("text", text("改成的字")), ("remember", yes("true 记进替换表"))], &["line"]),
        "talk-mark" => {
            let kinds = variants::<talk::marks::Kind>();
            let cut = obj(
                &[
                    ("line", ranged("integer", 0.0, 1e6, "第几行")),
                    ("toLine", ranged("integer", 0.0, 1e6, "到第几行")),
                    ("quote", text("原话里的一段")),
                    ("occurrence", ranged("integer", 0.0, 1e6, "第几次出现")),
                    ("kind", json!({ "type": "string", "enum": kinds, "description": "删的是哪一类" })),
                    ("reason", text("为什么")),
                    ("keep", ty("number", "留多少秒（停顿）")),
                    ("force", yes("硬剪")),
                ],
                &["line", "kind"],
            );
            obj(&[("clip", clip()), ("cuts", json!({ "type": "array", "items": cut })), ("pauseTo", ty("number", "停顿压到几秒")), ("add", yes("加在已有的标记上")), ("clear", yes("true 清掉全部标记"))], &[])
        }
        "talk-cut" => obj(&[("clip", clip()), ("planId", text("核对逐字稿的剪切方案，变化时取消剪切"))], &[]),
        "talk-captions" => obj(&[("clip", clip()), ("clips", caption_ids("要配字幕的片段 id，和 clip 二选一"))], &[]),
        "talk-script" => obj(&[("text", text("稿子，换行另起一条")), ("clip", clip()), ("clips", caption_ids("要配字幕的片段 id，和 clip 二选一")), ("dry", yes("true 只看配得怎么样")), ("planId", text("试配返回的方案编号，内容变化时取消写入"))], &["text"]),
        "talk-two" => obj(
            &[("track", id("字幕轨 id")), ("cueIds", caption_ids("只处理这些字幕片段 id")), ("lines", json!({ "type": "array", "items": obj(&[("id", id("字幕片段")), ("text", text("原文")), ("two", text("译文"))], &["id", "text", "two"]) })), ("off", yes("true 去掉第二行"))],
            &[],
        ),
        "caption-import" => obj(&[("path", file("read", "字幕文件（.srt / .vtt），相对草稿或完整路径")), ("track", id("换掉这条字幕轨里的字幕（不给新加一条）")), ("at", ranged("number", 0.0, 1e7, "片子里第几秒开始放"))], &["path"]),
        "caption-translate" => obj(
            &[
                ("track", id("字幕轨 id（不给是口播字幕）")),
                ("to", one_of(&talk::two::LANGS.map(|l| l.0), "翻成哪种（代码）")),
                ("lines", json!({ "type": "array", "items": text("译文"), "description": "外面的 AI 翻好的，跟字幕一条对一条" })),
            ],
            &["to"],
        ),
        "font-add" => obj(&[("path", file("read", "字体文件（ttf / otf / ttc / woff / woff2），相对草稿或完整路径"))], &["path"]),
        "one-click" => {
            let s = |about: &str| text(about);
            let fields = obj(
                &[
                    ("name", s("产品名（产品介绍必填）")),
                    ("title", s("活动标题（活动促销必填）")),
                    ("sub", s("副标题")),
                    ("tagline", s("一句话介绍")),
                    ("points", json!({ "type": ["array", "string"], "description": "卖点（几条，或换行分开）" })),
                    ("offers", json!({ "type": ["array", "string"], "description": "优惠（几条，或换行分开）" })),
                    ("price", s("价格")),
                    ("priceNote", s("价格说明")),
                    ("was", s("原价")),
                    ("now", s("现价")),
                    ("deadline", s("截止")),
                    ("cta", s("结尾号召")),
                    ("button", s("按钮字")),
                    ("brand", s("店名（口播里当热词）")),
                    ("address", s("地址")),
                    ("phone", s("电话")),
                    ("person", s("出镜人")),
                    ("role", s("出镜人身份")),
                    ("voice", yes("false 不要配音")),
                    ("voiceId", s("配音声音")),
                    ("captions", yes("false 不要配音字幕")),
                    ("shape", one_of(&["landscape", "portrait"], "横竖")),
                    ("music", yes("false 不要配乐")),
                    ("theme", make_themes()),
                    ("mode", one_of(&["append", "replace", "again"], "接在后面 / 换掉 / 只换上次生成的")),
                ],
                &[],
            );
            obj(
                &[
                    ("kind", one_of(&["koubo", "product", "promo"], "口播 / 产品介绍 / 活动促销")),
                    ("files", files("草稿里的照片视频（相对草稿或完整路径）")),
                    ("fields", fields),
                    ("answer", text("data.ask 时写的 JSON")),
                    ("ask", yes("false：没有 AI 时不交题")),
                ],
                &[],
            )
        }
        "make-film" => {
            let cue = |with_sub: bool| {
                let mut p = vec![("at", ty("number", "第几秒")), ("text", text("字"))];
                if with_sub {
                    p.push(("sub", text("小字")));
                }
                let about = if with_sub { "口播包装的重点词：[{at 第几秒, text 字, sub 小字}]" } else { "口播包装的章节：[{at 第几秒, text 章节名}]" };
                json!({ "type": "array", "items": obj(&p, &["at", "text"]), "description": about })
            };
            let mut p = film_texts();
            p.extend([
                ("template", one_of(&["product", "car", "promo", "talk"], "哪套")),
                ("theme", make_themes()),
                ("mode", one_of(&["append", "replace", "again"], "接在后面 / 换掉 / 只换上次生成的")),
                ("shape", one_of(&["landscape", "portrait"], "横竖（片子空着时改草稿）")),
                ("captions", yes("让出字幕那条")),
                ("clip", id("口播包装：哪段视频")),
                ("photos", json!({ "type": ["array", "string"], "x-file": "read", "items": { "type": ["string", "object"], "x-file": "read", "properties": { "path": file("read", "文件路径") }, "required": ["path"], "additionalProperties": false }, "description": "照片视频（相对草稿或完整路径）" })),
                ("logo", file("read", "标志图")),
                ("points", json!({ "type": ["array", "string"], "description": "卖点" })),
                ("offers", json!({ "type": ["array", "string"], "description": "优惠" })),
                ("keywords", cue(true)),
                ("chapters", cue(false)),
                ("bar", yes("口播包装：底栏")),
                ("end", yes("口播包装：结尾页")),
            ]);
            obj(&p, &["template"])
        }
        "auto-music" => obj(&[("kind", labeled(&crate::auto::MUSIC_KINDS.iter().map(|k| (k.0, k.1)).collect::<Vec<_>>(), "配什么样的（不给是口播）"))], &[]),
        "auto-undo" | "make-voices" => obj(&[], &[]),
        "auto-clean" => obj(&[("what", one_of(&["voice", "music"], "配音 / 配乐（默认）"))], &[]),
        "duck" => obj(
            &[("clips", ids("配乐片段（不给是片子里的配乐）")), ("speak", ranged("number", -60.0, 0.0, "说话时的音量 dB，默认 -17")), ("between", ranged("number", -60.0, 0.0, "句间的音量 dB，默认 -10，要比说话时大")), ("off", yes("true 去掉，还原原来的音量线"))],
            &[],
        ),
        "even" => obj(&[("clips", ids("要调的片段（不给是整片出声的）")), ("target", ranged("number", -40.0, -5.0, "响度 LUFS，默认 -14"))], &[]),
        "beats" => obj(&[("clip", id("一段音乐")), ("clips", ids("现版写法，没给 clip 时取第一段")), ("every", json!({ "type": ["integer", "boolean"], "minimum": 1, "maximum": 64, "description": "每几拍：1 每一拍 / 2 每两拍 / 4 只踩重拍（默认）；老写法 true = 每一拍" })), ("bpm", ranged("number", 0.0, 300.0, "速度提示（每分钟几拍），0 或不给是自己认")), ("whole", yes("true 只认整个素材的拍子（素材里的秒），不打标记；没给片段时找片子里的配乐")), ("file", file("read", "不用片段，直接认这个文件（相对草稿或完整路径）的拍子，不打标记"))], &[]),
        "export-jianying" => obj(
            &[
                ("path", file("write", "剪映草稿文件夹的完整路径")),
                ("render", yes("true 剪映接不住的层画成带透明的视频放进去")),
                ("collect", yes("true 素材拷进草稿文件夹里")),
                ("stems", yes("true 声音按轨混好（原片声、人声、音效、配乐）")),
                ("timelines", yes("true 几条时间线都带过去")),
                ("fps", ranged("number", 1.0, 120.0, "草稿帧率（23.976 / 29.97 / 59.94 按 ×1000/1001），不给跟草稿")),
                ("masks_ok", yes("界面用：用户看过哪几段会露脸、点了仍然导出。外面的 AI 不用填：草稿有打码时这个功能算往外发，先问用户、带 _confirmed")),
            ],
            &[],
        ),
        "export-premiere" | "export-fcpxml" | "export-otio" => {
            let ext = match name { "export-premiere" => "xml", "export-fcpxml" => "fcpxml", _ => "otio" };
            let mut fields = vec![
                ("path", file("write", &format!("要写的 .{ext} 的完整路径（不给放草稿的「导出」里）"))),
                ("render", yes("true 接不住的层画成带透明的视频带过去")),
                ("collect", yes("true 素材拷进工程旁边的「<工程名> 素材」文件夹，OTIO 写相对路径")),
                ("stems", yes("true 声音按轨混好（原片声、人声、音效、配乐）")),
                ("fps", ranged("number", 1.0, 120.0, "工程帧率（23.976 / 29.97 / 59.94 按 ×1000/1001），不给跟草稿")),
                ("png", yes("true 透明层用 PNG MOV，默认 ProRes 4444")),
                ("masks_ok", yes("界面用：用户看过哪几段会露脸、点了仍然导出。外面的 AI 不用填：草稿有打码时这个功能算往外发，先问用户、带 _confirmed")),
            ];
            if name != "export-otio" {
                fields.push(("timelines", yes("true 把所有时间线放进同一个工程")));
            }
            obj(&fields, &[])
        }
        "make-voice" => obj(&[("text", text("要念的字")), ("voice", text("声音")), ("at", ranged("number", 0.0, 1e7, "片子里第几秒")), ("captions", yes("false 不要字幕")), ("hold", yes("true 画面等配音说完"))], &["text"]),
        "voice-enhance" => obj(&[("clips", ids("声音或视频片段（不给是整片出声的，配乐不动）")), ("amount", ranged("number", 0.01, 1.0, "力度，界面 1%–100%，不给是 100%")), ("off", yes("true 去掉人声增强"))], &[]),
        "voice-try" => {
            let modes: Vec<(String, String)> = voice_modes().into_iter().filter(|(m, _)| m != "vocals" && m != "accompaniment").map(|(m, l)| if m == "off" { (m, "原声".into()) } else { (m, l) }).collect();
            let pairs: Vec<(&str, &str)> = modes.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            obj(
                &[("clip", id("一段有声音的片段")), ("mode", labeled(&pairs, "试听哪种处理")), ("amount", ranged("number", 0.01, 1.0, "人声增强的力度")), ("at", ranged("number", 0.0, 1e7, "从片子第几秒起（播放头）"))],
                &["clip", "mode"],
            )
        }
        "pic-mask" => obj(
            &[
                ("kind", one_of(&["faces", "box", "off"], "挡人脸（默认）/ 框一块 / 去掉")),
                ("clips", ids("视频片段（不填是全部视频）")),
                ("box", obj(&[("x", ranged("number", 0.0, 1.0, "")), ("y", ranged("number", 0.0, 1.0, "")), ("w", ranged("number", 0.0, 1.0, "")), ("h", ranged("number", 0.0, 1.0, ""))], &["x", "y", "w", "h"])),
                ("at", ty("number", "框的是素材第几秒")),
            ],
            &[],
        ),
        "pic-frame" => obj(&[("at", ranged("number", 0.0, 1e6, "片子第几秒")), ("clips", ids("几段视频都在画面上时先挑这几段"))], &["at"]),
        "pic-cutout" => {
            let mode = json!({ "type": "integer", "enum": [1, 4, 2, 0, 3], "labels": {"0":"快速人像", "1":"人像细节", "2":"精细主体", "3":"色度抠像", "4":"人像边缘精修"}, "description": "抠像模式（默认 1）" });
            obj(&[("clips", ids("视频、图片片段（不填是全部画面）")), ("mode", mode), ("off", yes("true 关掉"))], &[])
        }
        "pic-reshape" => obj(&[("clips", ids("视频片段（不填是全部视频）")), ("off", yes("true 关掉"))], &[]),
        "pic-face" => obj(&[("clips", ids("视频片段（不填是全部视频）"))], &[]),
        "motion-edit" => {
            let mut steady = variants::<yunxin_vision::steady::Level>();
            steady.push("off".into());
            obj(
                &[
                    ("clip", id("视频片段")),
                    ("curve", json!({ "type": "array", "items": {
                        "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2,
                        "prefixItems": [ranged("number", 0.0, 1.0, "位置"), ranged("number", yunxin_core::speed::CURVE_MIN, yunxin_core::speed::CURVE_MAX, "倍速")]
                    }, "description": "[[0,1],[0.5,4],[1,1]]" })),
                    ("smooth", labeled(&crate::eyes::SMOOTH.iter().map(|k| (k.0, k.1)).collect::<Vec<_>>(), "补帧")),
                    ("steady", json!({ "type": "string", "enum": steady, "description": "防抖几档，off 关掉" })),
                ],
                &["clip"],
            )
        }
        "voice" => {
            let modes = voice_modes();
            let labels: Map<String, Value> = modes.iter().map(|(a, b)| (a.clone(), json!(b))).collect();
            obj(
                &[("clips", json!({ "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "声音或视频片段" })), ("mode", json!({ "type": "string", "enum": modes.iter().map(|m| &m.0).collect::<Vec<_>>(), "labels": labels }))],
                &["clips", "mode"],
            )
        }
        "beat-arrange" => obj(&[("clips", ids("画面片段（同一条轨，不给是主轨画面）")), ("clip", id("一段画面")), ("music", id("音乐片段（不给找配乐）")), ("every", every8()), ("per", every8()), ("start", ranged("integer", 1.0, 1e6, "从第几拍起"))], &[]),
        "beat-fx" => {
            let fx = labeled(&crate::beat::fx_choices(), "卡点特效");
            obj(
            &[("fx", fx.clone()), ("effect", fx), ("clips", ids("画面片段（不给是主轨画面）")), ("clip", id("一段画面")), ("every", every8()), ("per", every8()), ("music", id("音乐片段")), ("off", yes("true 去掉"))],
                &[],
            )
        }
        "beat-fx-off" => {
            let fx = labeled(&crate::beat::fx_choices(), "只去这一种（不给全去）");
            obj(&[("fx", fx.clone()), ("effect", fx), ("clips", ids("画面片段（不给是主轨画面）"))], &[])
        }
        "pic-split" => {
            let splits = &crate::picture::SPLITS;
            let mut kind = labeled(&splits.iter().map(|(k, t, _)| (*k, *t)).chain([("off", "去掉分屏")]).collect::<Vec<_>>(), "分屏的样子");
            kind["counts"] = json!(splits.iter().map(|(k, _, n)| (k.to_string(), json!(n))).collect::<Map<String, Value>>());
            let clips = json!({ "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "画面片段，段数照 kind 的 counts；off 可选一段或多段" });
            obj(&[("kind", kind.clone()), ("layout", kind), ("clips", clips), ("clip", id("一段画面"))], &["clips"])
        }
        "pic-shots" => obj(&[("clips", ids("视频（不给是全部视频）")), ("clip", id("一段视频"))], &[]),
        "color-auto" => obj(&[("clips", ids("视频图片（不给是全部）")), ("clip", id("一段画面")), ("force", yes("用户调过的也动")), ("off", yes("去掉它调的"))], &[]),
        "speed-all" => obj(&[("rate", ranged("number", 0.01, 100.0, "2 = 快一倍，0.5 = 慢一倍"))], &["rate"]),
        "pic-look" => {
            let mut names: Vec<String> = yunxin_render_fx::filters::LOOKS.iter().flat_map(|l| [l.id.to_string(), l.id.trim_start_matches("look-").to_string()]).collect();
            names.push("off".into());
            let mut labels: Map<String, Value> = yunxin_render_fx::filters::LOOKS.iter().flat_map(|l| [(l.id.to_string(), json!(l.name)), (l.id.trim_start_matches("look-").to_string(), json!(l.name))]).collect();
            labels.insert("off".into(), json!("去掉风格"));
            let look = json!({ "type": "string", "enum": names, "labels": labels, "description": "风格" });
            obj(&[("name", look.clone()), ("look", look), ("clips", ids("画面（不给是全部）")), ("clip", id("一段画面"))], &[])
        }
        "template-list" => obj(&[("kind", labeled(&[("template", "30 套模板"), ("text", "文字模板"), ("make", "一键成片")], "列哪一类"))], &[]),
        "timeline-new" => obj(&[("name", text("时间线的名字（1–40 个字）"))], &[]),
        "timeline-copy" => obj(&[("timeline", id("复制哪条（id 或名字，不给是眼前这条）")), ("name", text("副本的名字"))], &[]),
        "timeline-rename" => obj(&[("timeline", id("哪条（id 或名字，不给是眼前这条）")), ("name", text("新名字（1–40 个字）"))], &["name"]),
        "timeline-delete" | "timeline-switch" => obj(&[("timeline", id("哪条（id 或名字）"))], &["timeline"]),
        "timeline-move" => obj(&[("timeline", id("哪条（id 或名字）")), ("to", ranged("integer", 0.0, 19.0, "挪到第几个（从 0 数）"))], &["timeline", "to"]),
        "timeline-nest" => obj(&[("timeline", id("放哪条（id 或名字）")), ("at", ranged("number", 0.0, 1e7, "放在第几秒（不给接在末尾）")), ("track", id("放哪条轨（不给是主轨）"))], &["timeline"]),
        "timeline-export" => obj(
            &[
                ("timeline", id("导哪条（id 或名字）")),
                ("from", ranged("number", 0.0, 1e7, "从第几秒")),
                ("to", ranged("number", 0.0, 1e7, "到第几秒")),
                ("fps", ranged("number", 1.0, 240.0, "帧率")),
                ("uhd", yes("true 导 4K")),
            ],
            &["timeline"],
        ),
        "template-apply" => obj(
            &[
                ("template", {
                    let mut v: Vec<(String, String)> = yunxin_templates::template_specs().into_iter().filter(|t| t.make.is_none()).map(|t| (t.id, t.name)).collect();
                    v.extend(yunxin_templates::text_templates().into_iter().map(|t| (format!("{}{}", yunxin_templates::textclip::PREFIX, t.id), t.name)));
                    let pairs: Vec<(&str, &str)> = v.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                    labeled(&pairs, "模板编号（template-list 有分类、空位、能改的字；一键成片的 make:… 用 make-film）")
                }),
                ("fill", obj(&[("media", json!({
                    "type": "array",
                    "items": {
                        "type": ["string", "object"], "x-file": "read",
                        "properties": { "path": file("read", "文件路径"), "video": { "type": "boolean" }, "secs": { "type": "number" } },
                        "required": ["path"], "additionalProperties": false
                    },
                    "description": "草稿里的照片视频路径（相对草稿或完整路径）"
                })), ("texts", json!({ "type": "object", "description": "字段 id → 字" })), ("theme", json!({ "type": ["integer", "string"], "description": "第几套配色（从 0 数）" })), ("vars", json!({ "type": "object", "description": "变量 → 值" }))], &[])),
                ("theme", json!({ "type": ["integer", "string"], "description": "第几套配色" })),
                ("at", ranged("number", 0.0, 1e7, "放在片子第几秒")),
                ("track", id("放哪条轨")),
            ],
            &["template"],
        ),
        "export-slides" => obj(
            &[
                ("format", one_of(&crate::slides::Format::ALL, "导出成什么")),
                ("path", file("write", "写到哪（完整路径；已有的文件夹就放进去）")),
                ("frame", text("画面宽高比，例如 16:9（1:4 到 4:1），默认跟草稿")),
                ("fill", one_of(&["contain", "cover"], "适应或铺满，默认适应")),
                ("size", ranged("integer", 64.0, 4096.0, "短边像素")),
                ("at", json!({ "type": "array", "items": { "type": "number", "minimum": 0.0 }, "maxItems": crate::slides::MAX_AT, "description": "只要这几刻（秒）" })),
            ],
            &["format"],
        ),
        "docs-import" => obj(
            &[
                ("path", file("read", "PDF 或 .pptx（完整路径，或相对草稿）")),
                ("at", ranged("number", 0.0, 1e7, "从片子第几秒起按页插进主轨（不给只放进素材）")),
                ("perPage", ranged("number", 0.5, 600.0, "每页几秒（默认 3）")),
            ],
            &["path"],
        ),
        "cover-auto" => {
            let styles: Vec<(&str, &str)> = crate::cover::styles().iter().map(|(id, name, _)| (*id, *name)).collect();
            let platforms: Vec<(&str, &str)> = crate::cover::PLATFORMS.iter().map(|p| (p.0, p.1)).collect();
            obj(
                &[
                    ("style", labeled(&styles, "封面字的样式（不给：有 AI 让它挑，没有用经典）")),
                    ("platform", labeled(&platforms, "按哪个平台的封面大小（不给是画布大小）")),
                    ("ask", text("想要什么感觉（给 AI 的话，比如：大字醒目，冲击力强）")),
                    ("save", yes("false：只挑帧、写字，不记进草稿、不出图（设计台用）")),
                ],
                &[],
            )
        }
        "cover-save" => obj(&[("cover", ty("object", "{designs: [每种比例一张封面的文档], main?: 主封面第几张}"))], &["cover"]),
        "cover-subject" => obj(&[("background", ty("object", "封面的底：{type: frame, at} 或 {type: image, path}"))], &["background"]),
        _ => return None,
    })
}

pub const ALIASES: [(&str, &str); 4] = [("beat-cut", "beat-arrange"), ("split-screen", "pic-split"), ("scene-cut", "pic-shots"), ("auto-color", "color-auto")];

fn make_themes() -> Value {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for set in yunxin_templates::make::sets() {
        for (id, name) in set.themes {
            if !pairs.iter().any(|p| p.0 == id) {
                pairs.push((id.to_string(), name.to_string()));
            }
        }
    }
    let p: Vec<(&str, &str)> = pairs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    labeled(&p, "配色编号")
}

fn every8() -> Value {
    json!({ "type": "integer", "enum": [1, 2, 4, 8], "labels": { "1": "每一拍", "2": "每两拍", "4": "每四拍", "8": "每八拍" }, "description": "每几拍" })
}

fn labeled(pairs: &[(&str, &str)], about: &str) -> Value {
    let labels: Map<String, Value> = pairs.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
    json!({ "type": "string", "enum": pairs.iter().map(|p| p.0).collect::<Vec<_>>(), "labels": labels, "description": about })
}

pub fn all() -> Value {
    Value::Object(crate::tools::actions().as_array().into_iter().flatten().filter_map(|a| a["id"].as_str()).filter_map(|n| input(n).map(|s| (n.to_string(), s))).collect())
}

pub fn check(name: &str, input_value: &Value) -> Vec<String> {
    match input(name) {
        None => vec![format!("没有这个功能：{name}")],
        Some(s) => {
            let (mut out, empty) = (Vec::new(), json!({}));
            walk(&s, if input_value.is_null() { &empty } else { input_value }, "", &mut out);
            out
        }
    }
}

fn num(v: &Value) -> String {
    v.as_f64().map_or_else(|| v.to_string(), |x| if x.fract() == 0.0 && x.abs() < 1e15 { format!("{}", x as i64) } else { x.to_string() })
}

fn walk(s: &Value, v: &Value, at: &str, out: &mut Vec<String>) {
    let here = if at.is_empty() { "输入".to_string() } else { at.to_string() };
    let what = match s["description"].as_str().filter(|d| !d.is_empty()) {
        Some(d) => format!("{here}（{d}）"),
        None => here.clone(),
    };
    let types: Vec<&str> = match &s["type"] {
        Value::String(t) => vec![t.as_str()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    let fits = |t: &str| match t {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "number" => v.as_f64().is_some_and(f64::is_finite),
        "integer" => v.as_i64().is_some() || v.as_u64().is_some(),
        _ => true,
    };
    if !types.is_empty() && !types.iter().any(|t| fits(t)) {
        let say = |t: &&str| -> String { match *t {
            "object" => "对象 {…}",
            "array" => "列表 […]",
            "string" => "字",
            "boolean" => "true / false",
            "number" => "数",
            "integer" => "整数",
            x => x,
        }.to_string() };
        out.push(format!("{what} 要填{}，给的是 {v}", types.iter().map(say).collect::<Vec<_>>().join("或")));
        return;
    }
    if let Some(e) = s["enum"].as_array() {
        if !e.contains(v) {
            let named = |x: &Value| {
                let k = x.as_str().map_or_else(|| x.to_string(), String::from);
                match s["labels"][&k].as_str() {
                    Some(l) if l != k => format!("{k}（{l}）"),
                    _ => k,
                }
            };
            let all: Vec<String> = e.iter().map(named).collect();
            let list = if all.len() > 12 { format!("{}……一共 {} 种", all[..10].join("、"), all.len()) } else { all.join("、") };
            out.push(format!("{what} 不认得 {v}，能选：{list}"));
        }
    }
    if let Some(x) = v.as_f64() {
        if s["minimum"].as_f64().is_some_and(|m| x < m) || s["maximum"].as_f64().is_some_and(|m| x > m) {
            let (lo, hi) = (num(&s["minimum"]), num(&s["maximum"]));
            out.push(format!("{what} 要在 {} 到 {} 之间，给的是 {}", if s["minimum"].is_null() { "…".into() } else { lo }, if s["maximum"].is_null() { "…".into() } else { hi }, num(v)));
        }
    }
    if let Some(a) = v.as_array() {
        let (lo, hi) = (s["minItems"].as_u64(), s["maxItems"].as_u64());
        if lo.is_some_and(|n| (a.len() as u64) < n) || hi.is_some_and(|n| (a.len() as u64) > n) {
            let want = match (lo, hi) {
                (Some(l), Some(h)) if l == h => format!("{l} 个"),
                (Some(l), Some(h)) => format!("{l} 到 {h} 个"),
                (Some(l), None) => format!("至少 {l} 个"),
                (None, Some(h)) => format!("最多 {h} 个"),
                _ => String::new(),
            };
            out.push(format!("{here} 要{want}，给了 {} 个", a.len()));
        }
        if s.get("items").is_some() {
            for (i, x) in a.iter().enumerate() {
                walk(s["prefixItems"].get(i).unwrap_or(&s["items"]), x, &format!("{here}[{i}]"), out);
            }
        }
    }
    if let (Some(o), Some(props)) = (v.as_object(), s["properties"].as_object()) {
        let required: Vec<&str> = s["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        for (k, x) in o {
            match props.get(k) {
                Some(_) if x.is_null() && !required.contains(&k.as_str()) => {}
                Some(p) => walk(p, x, &if at.is_empty() { k.clone() } else { format!("{at}.{k}") }, out),
                None if s["additionalProperties"] == false => out.push(format!("{here} 没有 {k} 这个参数（认得：{}）", props.keys().cloned().collect::<Vec<_>>().join("、"))),
                None => {}
            }
        }
        for r in required {
            if !o.contains_key(r) {
                let about = props.get(r).and_then(|p| p["description"].as_str()).filter(|d| !d.is_empty());
                out.push(format!("{here} 要有 {r}{}", about.map_or(String::new(), |d| format!("（{d}）"))));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 查得出写错的() {
        assert!(check("yunxin.beats", &json!({ "clip": "a1", "every": 2 })).is_empty());
        assert!(!check("yunxin.beats", &json!({ "clip": "a1", "beats": 2 })).is_empty(), "参数名写错");
        assert!(!check("yunxin.beats", &json!({ "clip": "a1", "every": "2" })).is_empty(), "数写成字");
        assert!(!check("yunxin.talk-fix", &json!({ "text": "x" })).is_empty(), "缺 line");
        assert!(check("yunxin.beats", &json!({ "file": "assets/配乐.mp3", "bpm": 120 })).is_empty());
        assert!(check("yunxin.beats", &json!({ "clip": "a1", "whole": true })).is_empty());
        assert!(!check("yunxin.voice", &json!({ "clips": ["a"], "mode": "女生" })).is_empty(), "不认得的变声");
        assert!(check("yunxin.voice", &json!({ "clips": ["a"], "mode": "chipmunk" })).is_empty());
        assert!(!check("yunxin.motion-edit", &json!({ "clip": "v", "steady": "max" })).is_empty());
        assert!(check("yunxin.motion-edit", &json!({ "clip": "v", "steady": "most" })).is_empty());
        assert!(!check("yunxin.nope", &json!({})).is_empty());
        assert!(check("yunxin.motion-edit", &json!({ "clip": "v", "smooth": "flow" })).is_empty());
        let bad = check("yunxin.motion-edit", &json!({ "clip": "v", "smooth": "optical" })).join("");
        assert!(bad.contains("smooth") && bad.contains("flow（光流）") && bad.contains("blend（帧融合）"), "{bad}");
        assert!(check("yunxin.beat-cut", &json!({ "every": 2 })).is_empty());
        assert!(check("yunxin.auto-color", &json!({ "clips": ["v"] })).is_empty());
        assert!(check("yunxin.beat-fx-off", &json!({ "fx": "zoom" })).is_empty());
        assert!(check("yunxin.beats", &json!({ "clip": "a1", "every": true })).is_empty());
        assert!(check("yunxin.even", &json!({ "clips": null })).is_empty());
        assert!(check("yunxin.auto-undo", &Value::Null).is_empty());
        assert!(!check("yunxin.auto-music", &json!({ "kind": "promoo" })).is_empty());
        assert!(check("yunxin.talk-mark", &json!({ "cuts": [{ "line": 1, "toLine": 2, "kind": "retake" }] })).is_empty());
        assert!(!check("yunxin.talk-mark", &json!({ "cuts": [{ "line": 1, "to_line": 2, "kind": "retake" }] })).is_empty());
        let miss = check("yunxin.talk-fix", &json!({})).join("");
        assert!(miss.contains("要有 line（第几行）"), "{miss}");
    }
}
