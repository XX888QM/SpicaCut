
use crate::auto::OneClick;
use crate::koubo::MarkInput;
use crate::session::{oops, Reply, Session};
use serde_json::{json, Value};
use yunxin_core::{Id, Reporter, Result};

fn text<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str).filter(|s| !s.trim().is_empty())
}
fn yes(a: &Value, k: &str) -> bool {
    a.get(k).and_then(Value::as_bool).unwrap_or(false)
}
fn ids(a: &Value, k: &str) -> Vec<Id> {
    a.get(k).and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(Id::from)).collect()
}

fn every_beats(v: Option<&Value>) -> Result<usize> {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => Ok(4),
        Some(Value::Bool(true)) => Ok(1),
        Some(n) => n.as_u64().filter(|n| (1..=64).contains(n)).map(|n| n as usize).ok_or_else(|| oops(format!("every 要填每几拍（1、2、4），不认识 {n}"))),
    }
}

pub fn actions() -> Value {
    let a = |id: &str, title: &str, description: &str, effects: &str| json!({ "id": id, "title": title, "description": description, "effects": effects, "input": {} });
    json!([
        a("yunxin.talk-listen", "听口播", "把口播听写成逐字稿（听过的直接给）。clip、again", "read"),
        a("yunxin.talk-read", "看逐字稿", "clip", "read"),
        a("yunxin.talk-fix", "改逐字稿的字", "clip、line、text；remember: true 把改的词记进替换表（重新听还对，也当热词）", "write"),
        a("yunxin.talk-mark", "标要剪的", "clip、cuts、pauseTo、add；cuts 空、没有 pauseTo 时按规则自己标；clear: true 把标记全清掉", "write"),
        a("yunxin.talk-cut", "剪掉标了的", "clip", "write"),
        a("yunxin.talk-captions", "生成字幕", "clip? 或 clips?（只配选中的片段），data.cueIds 是新字幕的 id", "write"),
        a("yunxin.talk-script", "照稿子出字幕", "text（稿子，换行就另起一条字幕）、clip? 或 clips?、dry?（true 只看配得怎么样，不放字幕）。确认时带上试配返回的 data.planId。字用稿子上的，时间用听到的（先 talk-listen）。data.missed 是稿子上有没说的，data.extra 是说了稿子上没有的（照听到的写）", "write"),
        a("yunxin.talk-two", "双语字幕", "每条字幕下面加一行译文（中文翻英文，别的翻中文）。track?（字幕轨 id，不给是口播字幕）、cueIds?（只处理这些字幕）、lines?（[{id, text, two}] 外面的 AI 翻好的，id、text 照字幕原样）、off: true 去掉第二行。不给 lines 时用软件里的 AI 翻，没有 AI 报“需要 AI”", "write"),
        a("yunxin.caption-import", "导入字幕文件", "path（.srt / .vtt，相对草稿或完整路径）；track?（换掉这条字幕轨里的字幕，不给新加一条，名字是文件名）；at?（片子里第几秒开始放，默认 0）。时间读不懂的块跳过、在 data.skipped 里", "write"),
        a("yunxin.caption-translate", "翻译字幕", "整条字幕轨翻成别的语言，放在它上面新的一条字幕轨（时间一样、样式照抄），原来的不动。to：en、zh、zh-TW、ja、ko、es、fr、de、pt、ru、ar、hi、id、vi、th、it；track?（不给是口播字幕）；lines?（外面的 AI 翻好的，跟字幕一条对一条）。不给 lines 时用软件里的 AI 翻，没有 AI 报“需要 AI”", "write"),
        a("yunxin.font-add", "从文件加字体", "path（ttf / otf / ttc / woff / woff2）。拷进草稿的 assets/fonts/，跟着草稿走（打包搬家也带上）；data.family 是字体名，文字样式的 font 填它", "write"),
        a("yunxin.one-click", "一键成片", "kind：koubo（口播）/ product（产品介绍，fields.name 必填）/ promo（活动促销，fields.title 必填）；files（草稿里的照片视频）；fields（points、price、offers、now、brand（口播里当热词）、phone、voice:false、voiceId、captions:false 不要配音字幕（默认要，模板让出字幕那条）、shape: landscape|portrait、music:false、theme、mode）；files 相对草稿或完整路径都行；answer（data.ask 时你写的 JSON）；ask: false 没有 AI 时不交题：口播按规则剪、标题只用 fields 里填的，产品促销用填的原话", "write"),
        a("yunxin.make-film", "模板出片", "template：product / car / promo / talk（口播包装）；theme；mode：append / replace / again；横竖跟着草稿（shape: landscape|portrait 在片子空着时改草稿）；captions 让出字幕那条（不给看草稿有没有字幕轨）；照现版字段：name、slogan、tagline、photos[]（相对草稿或完整路径）、points[]、price、priceNote、note、cta、shop、brand、phone、address、logo、closing、title、sub、offers[]、was、now、deadline、button、person、role、keywords[{at,text,sub}]、chapters[{at,text}]、bar、end。data.ask 为真时问用户要哪种 mode", "write"),
        a("yunxin.auto-music", "配乐", "kind", "write"),
        a("yunxin.auto-undo", "一键成片整个撤回", "撤回到一键成片之前（之后手动改的也一起撤，先问用户）", "write"),
        a("yunxin.auto-clean", "去掉一键成片的配音或配乐", "what：voice（配音和配音字幕）/ music（配乐，默认）", "write"),
        a("yunxin.duck", "配乐自动变小", "clips?（配乐片段，不给是片子里的配乐）：有人说话时配乐变小；speak?（说话时的音量 dB，默认 -17）、between?（句间的音量 dB，默认 -10，要比 speak 大）；片段没有淡入淡出时顺手加上；off: true 去掉，还原原来的音量线（变小以后又改过的不动，会说）", "write"),
        a("yunxin.even", "响度统一", "clips?（不给是整片出声的片段，配乐不动）、target?（LUFS，默认 -14）：选中的片段调成一样响；音量最多放大到 5 倍（太小声的会点名）", "write"),
        a("yunxin.beats", "踩点", "clip（一段音乐）、every 每几拍：1 每一拍 / 2 每两拍 / 4 只踩重拍（默认）；bpm?（速度提示，每分钟几拍，认错快慢一倍时给）。whole: true 只认这段音乐整个素材的拍子、file（相对草稿或完整路径）直接认一个文件的拍子：这两种不打标记、草稿不动，data.beats 是文件里的秒、data.bpm、data.strong（从第几拍起每 4 拍是重拍）", "write"),
        a("yunxin.export-jianying", "导出剪映草稿", "path?（剪映草稿文件夹的完整路径，不给就放进剪映的草稿文件夹，没装剪映放在草稿的「导出/剪映草稿」里）。render: true 把剪映接不住的层（模板、贴纸、复合片段、定格、纯色、花字、带动画的字、特效、字幕动画）画成带透明的视频放进去（要一会儿，有进度）；collect: true 素材拷进草稿文件夹里；stems: true 声音按轨混好（原片声、人声、音效、配乐）；timelines: true 几条时间线都带过去；fps?（23.976–60，不给跟草稿）。从不覆盖已有的；带不过去的（打码、调色……）在 data.left_out，要告诉用户", "write"),
        a("yunxin.export-premiere", "导出 Premiere / 达芬奇工程", "path?（.xml 的完整路径，不给放草稿的「导出」里，名字是草稿名）。FCP7 XML，Premiere（文件 › 导入）和达芬奇（文件 › 导入 › 时间线）都认；素材按原路径引用；字幕另存旁边的 .srt。render: true 把接不住的层（文字、模板、贴纸、特效轨……）画成带透明的视频带过去（要一会儿，有进度）；collect: true 把素材拷进工程旁边的「<工程名> 素材」文件夹（data.media）。stems: true 按轨混音；timelines: true 组合全部时间线；fps? 1–120，默认跟草稿；png: true 透明层用 PNG MOV，默认 ProRes 4444。从不覆盖；带不过去的（打码、转场、调色……）在 data.left_out，要告诉用户", "write"),
        a("yunxin.export-fcpxml", "导出 Final Cut Pro 工程", "path?（.fcpxml 的完整路径，不给放草稿的「导出」里）。FCPXML 1.10，字幕是 Final Cut 的字幕条；render、collect、stems、timelines、fps、png 同 export-premiere；从不覆盖；带不过去的在 data.left_out，要告诉用户", "write"),
        a("yunxin.export-otio", "导出 OpenTimelineIO 工程", "path?（.otio 的完整路径，不给放草稿的「导出」里）。Kdenlive 等能导入；位置大小、音量记在 metadata；字幕另存 .srt；只导当前时间线；render、collect、stems、fps、png 同 export-premiere（拷过去的素材写相对路径，整个文件夹能搬）。从不覆盖；带不过去的在 data.left_out，要告诉用户", "write"),
        a("yunxin.make-voices", "列出配音声音", "", "read"),
        a("yunxin.make-voice", "AI 配音", "text、voice?、at?（秒，不填接在片尾）、captions?（false 不要字幕）、hold?（true 画面等配音说完：配音比画面长时，配音底下的主轨画面一起放慢，最多慢四成，还不够最后一段多停——视频定格、图片拉长）", "write"),
        a("yunxin.pic-mask", "打码", "kind：faces（默认，挡人脸）/ box（框一块：clips [片段]、box {x,y,w,h} 画面比例、at 素材第几秒）/ off；clips 不填是全部视频。挡脸逐帧复查；data.ok 为假时 lines[0] 点名还露脸的、框跟丢的片段和秒数，要告诉用户；只框没查脸（data.checked 假）也要说", "write"),
        a("yunxin.pic-frame", "截一张素材画面", "at（片子第几秒）、clips?（几段视频都在画面上时先挑这几段）。回 data：clip（片段 id）、at（素材第几秒，打码框一块的 at 就填它）、image（那一帧的 JPEG，长边最多 720）、masks（这一帧已经挡着的几块，没打码是 null）。在这张图上量好框（画面比例 0–1）再调 pic-mask kind: box。只看，不改片子", "read"),
        a("yunxin.pic-cutout", "智能抠像", "clips?（视频和图片，不填是全部画面）；mode?：0 快速人像 / 1 人像细节（默认） / 2 精细主体 / 3 色度抠像（无需模型） / 4 人像边缘精修，2、4 需要额外模型；off: true 关掉（算好的遮罩留着，再开不用重算）。把人抠出来、背景变透明，下面垫一层画面或颜色就是换背景。没装人像抠图模型会说“还没装…先到模型管理里下载”。按素材时间存遮罩：裁短、切开不用重算，拉长再跑一次只补多出来的。data：clips、computed（新算几秒）、reused（用上算好的几秒）、fps", "write"),
        a("yunxin.pic-reshape", "美型（瘦脸、大眼、下颌、下巴、瘦鼻）", "clips?（视频片段，不填是全部视频）；off: true 关掉（找好的人脸留着，再开不用重算）。先找每帧脸上的点（跟打码同一个人脸模型；装了 478 点人脸关键点模型就连 478 点一起找），片段开上美型（visual.effects 的 reshape：slim 瘦脸、eyes 大眼、jaw 下颌、nose 瘦鼻 0–1，chin 下巴 -1–1，用 set 改，不用重跑；下颌、下巴、瘦鼻要 478 点）。侧脸、出画面自动慢慢不变形。没装人脸检测模型会说“还没装…先到模型管理里下载”；没装 478 点模型时片段开了要它的项也这么说。按素材时间存：裁短、切开不用重算，拉长再跑一次只补多出来的。data：clips、noFace（没找到正脸的片段，要告诉用户）、computed（新识别几秒）、fps、mesh（带没带 478 点）", "write"),
        a("yunxin.pic-face", "识别人脸（美颜、美型用，478 点）", "clips?（视频片段，不填是全部视频）。找每帧脸上的 478 点（存 95 个），片段记上 face_points，效果不动：美颜的皮肤、眼、嘴、牙、腮红、眼影（visual.effects 的 beauty）和美型的下颌、下巴、瘦鼻要它，开这些项之前没识别过就先调它。没装人脸检测模型或 478 点人脸关键点模型会说“还没装…先到模型管理里下载”。按素材时间存，只补没算过的。data：clips、noFace、computed、fps、mesh", "write"),
        a("yunxin.motion-edit", "曲线变速、补帧、防抖", "clip；curve [[0,1],[0.5,4],[1,1]]；smooth blend / flow / off；steady least / normal / most / off", "write"),
        a("yunxin.voice", "降噪 / 人声分离 / 变声", "clips；mode：denoise、enhance（人声增强，力度要调用 voice-enhance）、off（还原原声：去掉降噪、变声、人声增强，恢复有记录的人声分离前原声）、vocals、accompaniment、girl、child、uncle、oldman、whisper、chipmunk、monster、robot、alien、shake、phone、walkie、radio、megaphone、underwater、ktv、hall、cave、echo、chorus", "write"),
        a("yunxin.voice-enhance", "人声增强", "clips?（声音或视频片段，不给是整片出声的，配乐不动）、amount?（力度 0.01–1，不给是 1）、off: true 去掉。说话更清楚、齿音不刺，响度不变；跟变声只能选一个（换掉了会说）。预览、导出都听得到，能撤销", "write"),
        a("yunxin.voice-try", "试听声音处理", "clip（一段有声音的片段）、mode：off 原声 / denoise 降噪 / enhance 人声增强 / 20 种变声、amount?（人声增强的力度 0.01–1）、at?（从片子第几秒起，一般给播放头；不在这段里就从这段开头）。不改片子：把这段 4 秒照这样处理好写成 wav，data.file 是完整路径", "read"),
        a("yunxin.beat-arrange", "按拍子排画面", "clips?（画面片段，同一条轨，不给是主轨画面）、music?（音乐片段，不给找配乐）、every? 每段几拍 1/2/4/8（有「节拍」标记按标记默认 1，没有就当场认拍子默认 4）、start? 从第几拍起。每段裁成整拍长首尾相接，刀口落在拍子上；不改倍速，不够长的少占几拍并点名", "write"),
        a("yunxin.beat-fx", "卡点特效", "fx：zoom 放大 / white 闪白 / black 闪黑 / blur 模糊（拍子下面那段画面上的关键帧），或特效目录里的特效 id（shake 抖动、strobe 节拍闪光、zoom-pulse、glitch-shake、rgb-split……放「卡点：名字」特效轨）；clips?（不给是主轨画面）、every? 1/2/4/8（默认 1）、music?；off: true 去掉（给 fx 只去这一种）", "write"),
        a("yunxin.pic-split", "分屏", "clips（正好 2/2/2/3/4 段画面）、kind：lr 左右 / tb 上下 / pip 画中画 / three 三分 / four 四宫格 / off 去掉分屏并还原原位（可选一段或多段）。分屏时都挪到最早那段的开头，叠在几条画面轨上，每段铺满自己那一格（横竖屏都行）；声音不动", "write"),
        a("yunxin.pic-shots", "按镜头切开", "clips?（视频，不给是全部视频）：在换镜头的地方切开，一个镜头至少 0.5 秒", "write"),
        a("yunxin.color-auto", "智能调色", "clips?（视频图片，不给是全部）：看画面自动调明暗、反差、偏色、浓淡（写进调节，每项最多 ±0.3）；用户调过的不动，force: true 才动；off: true 去掉它调的", "write"),
        a("yunxin.speed-all", "整片变速", "rate（2 = 快一倍，0.5 = 慢一倍）：所有片段、字幕、标记、关键帧一起变，声音不变调；回 data.before / after（微秒）", "write"),
        a("yunxin.pic-look", "一键风格", "name：cinema 电影感 / warm 温暖日常 / dynamic 动感 / fresh 日系清新 / retro 复古胶片 / mono 黑白纪实 / cyber 赛博 / off；clips?（不给是全部画面）。原来的滤镜会被换掉；按风格给铺满画面且无动画的片段加推拉", "write"),
        a("yunxin.template-list", "列模板", "kind?：template（30 套模板）/ text（16 个文字模板，编号 text:xx）/ make（一键成片，用 make-film 做）；回 data.templates（id、name、category、slots、fields、themes）", "read"),
        a("yunxin.timeline-new", "新建时间线", "name?（不给叫“时间线0N”）。一个草稿可以有几条时间线（横版竖版、15 秒预告……共用素材），最多 20 条；新的这条是空的（画布照眼前这条），建好就切过去。data.timelines：[{id, name, active}]", "write"),
        a("yunxin.timeline-copy", "复制时间线", "timeline?（id 或名字，不给是眼前这条）、name?（不给叫“X 副本”）。照原样复制一份（片段、字幕、标记、封面都带上），建好就切过去；在副本上改不影响原来那条", "write"),
        a("yunxin.timeline-rename", "时间线改名", "timeline?（id 或名字，不给是眼前这条）、name（1–40 个字）", "write"),
        a("yunxin.timeline-delete", "删除时间线", "timeline（id 或名字）。连里面的东西一起删（素材留着），能撤销；最后一条不能删；删的是眼前这条就切到右边那条。别的时间线里放着它的片段留着内容、不再跟着变", "write"),
        a("yunxin.timeline-switch", "切换时间线", "timeline（id 或名字）。之后 jianji_brief、改、导出都是这条；能撤销", "write"),
        a("yunxin.timeline-move", "调时间线顺序", "timeline（id 或名字）、to（挪到第几个，从 0 数）", "write"),
        a("yunxin.timeline-nest", "把一条时间线放进眼前这条", "timeline（id 或名字）、at?（秒，不给接在那条轨末尾）、track?（不给是主轨）。放进来是一个复合片段，那条以后改了，这里跟着变；不能放自己，也不能放里面（任何一层）放着眼前这条的。data.created 是新片段 id", "write"),
        a("yunxin.timeline-export", "导出某条时间线", "timeline（id 或名字）、from?、to?（秒，只导一段）、fps?、uhd?（4K）。不用切过去；别的那条导出的文件名带上时间线的名字（草稿/导出/<草稿名>-<时间线名>.mp4）。平常的导出导的是眼前这条", "write"),
        a("yunxin.template-apply", "套模板", "template（编号，先 template-list 看）、fill?：{media: [草稿里的照片视频路径], texts: {字段 id: 字}, theme: 第几套配色（从 0 数）, vars}、at?（秒；不给：30 套接在主轨末尾，文字模板放片头）、track?。写错的项一律报错", "write"),
        a("yunxin.cover-auto", "AI 做封面", "style?（封面字的样式：classic 经典白字黑边，或 18 个花字的编号；不给有 AI 让它挑，没有用 classic）、platform?（douyin / kuaishou / channels / xiaohongshu / bilibili，按平台的封面大小，不给是画布大小）、ask?（想要什么感觉，给 AI 的话）。挑主轨上最清楚、亮度合适、有脸（装了人脸模型才看）、不在转场里的一帧；内置 AI 照片子里的字幕和文字写 3 版标题、副标题（不许编片子里没有的数字、价格、日期、电话），没有 AI 用第一句话或草稿名；记进草稿的封面（一步撤销），图存在草稿「导出/<草稿名>-封面[-平台].jpg」。data：at、title、sub、style、image（完整路径）、ai、faces（看没看脸）、candidates（别的候选帧 [{at, score, sharp, light, face, why}]）、designs（别的几版字 [{style, title, sub, why}]）、warnings。save: false 只挑帧、写字，不记进草稿、不出图（data 同上，没有 image）", "write"),
        a("yunxin.cover-save", "存封面", "cover：{designs: [每种比例一张：{width, height, background: {type: frame, at 微秒} | {type: image, path 相对草稿} | {type: color, color #RRGGBB} | {type: gradient, preset 0–5}, crop?: [左, 上, 宽, 高] 底图摆在哪（封面像素，不给铺满居中）, adjust?: {brightness, contrast, saturation -1–1, blur 封面像素}, layers: [从下往上：{source: 文字 {type: text, text, style, word_art?}（字号是封面像素）或贴纸 {type: sticker, name}, x, y 中心 0–1, scale} 或 {subject: 遮罩图（cover-subject 给的）}]}], main?: 主封面第几张}。照文档画每一张（画法同时间线），图存在草稿「封面/」，主封面记进封面的 image（首页、导出框用），文档记进这条时间线的封面（一步撤销）；每张再出一份「导出/<草稿名>[-<时间线名>]-封面-<比例>.jpg」。data：image、files、exports、warnings", "write"),
        a("yunxin.cover-subject", "封面抠出主体", "background：{type: frame, at 微秒} | {type: image, path 相对草稿}。用人像抠图模型把封面底图里的主体抠出来（缺模型会说），不改草稿；data.subject 是遮罩图（相对草稿），放进封面一层 {subject} 就是只留主体的那一层，字挪到它下面就在人后面", "read"),
        a("yunxin.export-slides", "导出画面（图片 / PDF / PPT）", "format：png / jpg（一个文件夹）、zip（PNG 打包）、pdf（每页一张图）、pptx（每页一张铺满的图，备注里写片段名）；path?（不给放草稿的「导出」里；给已有的文件夹就放进去；别的当文件名，不盖已有的，重名加 2、3）；frame?（宽:高，1:4 到 4:1）、fill?（contain 适应 / cover 铺满）、size?（短边像素 64–4096，默认 PDF / PPT 1080、图片是画布短边）；at?（秒的列表，只要这几刻；不给是每个画面片段的正中间一帧，最多 120 张）。画法跟导出成片一样。data：file、pages、width、height、labels（每张的片段名）、times（秒）", "write"),
        a("yunxin.docs-import", "导入 PDF / PPT", "path（PDF 或 .pptx 的完整路径，或相对草稿）、at?（秒：从这里起按页顺序插进主轨，后面的往后推，一步撤销；不给只放进素材、不上时间线）、perPage?（每页几秒，默认 3）。PDF 每页画成一张图（白底，短边至少 1080）；PPT（.pptx）每页一张图：整页就是一张图的直接用，有文字的软件自己画（背景、文字框、图片、简单形状），图表、表格、SmartArt、动画这类画不了的列在 data.missing（一页一句），要告诉用户；有页整页画不了（只有画不了的东西，或有字不知道放哪）会报错让用户先导出成 PDF，旧版 .ppt、Keynote 也一样，要把这句话告诉用户。画好的图在草稿 assets/文档/ 里，同一份再导不重画。data：files（完整路径，按页）、pages（相对草稿，按页）、width、height（第一页）、clips（放上的片段 id）、cached、missing（没带过来的，「第 3 页的图表」）", "write"),
    ])
}

impl Session {
    pub fn run(&mut self, name: &str, input: &Value, r: &Reporter) -> Result<Reply> {
        let bad = crate::inputs::check(name, input);
        if !bad.is_empty() {
            let short = name.strip_prefix("yunxin.").unwrap_or(name);
            let title = actions().as_array().into_iter().flatten().find(|a| a["id"].as_str().and_then(|i| i.strip_prefix("yunxin.")) == Some(short)).and_then(|a| a["title"].as_str()).map(String::from);
            return Err(oops(match title {
                Some(t) => format!("「{t}」的输入不对：{}", bad.join("；")),
                None => bad.join("；"),
            }));
        }
        let clip = text(input, "clip");
        match name.strip_prefix("yunxin.").unwrap_or(name) {
            "talk-listen" => self.listen(clip, yes(input, "again"), r),
            "talk-read" => self.read_talk(clip),
            "talk-fix" => {
                let line = input.get("line").and_then(Value::as_u64).ok_or_else(|| oops("line 要填第几行"))? as usize;
                self.fix_line(clip, line, input.get("text").and_then(Value::as_str).unwrap_or(""), yes(input, "remember"))
            }
            "talk-mark" => {
                if yes(input, "clear") {
                    return self.mark(clip, &[], None, false);
                }
                let cuts: Vec<MarkInput> = serde_json::from_value(input.get("cuts").cloned().unwrap_or(json!([]))).map_err(|e| oops(format!("cuts 写得不对：{e}")))?;
                let pause_to = input.get("pauseTo").and_then(Value::as_f64);
                if cuts.is_empty() && pause_to.is_none() {
                    return self.mark_auto(clip, crate::koubo::PAUSE_TO);
                }
                self.mark(clip, &cuts, pause_to, yes(input, "add"))
            }
            "talk-cut" => self.cut_talk_checked(clip, input.get("planId").and_then(Value::as_str)),
            kind @ ("talk-captions" | "talk-script") => {
                let mut clips = ids(input, "clips");
                if let Some(id) = input["clip"].as_str() {
                    if !clips.is_empty() || id.trim().is_empty() {
                        return Err(oops("请选择一个片段用 clip，多个片段用 clips"));
                    }
                    clips.push(id.into());
                }
                if kind == "talk-captions" {
                    self.captions_for(&clips)
                } else {
                    self.script_captions_for(input["text"].as_str().unwrap_or(""), &clips, yes(input, "dry"), input["planId"].as_str())
                }
            }
            "talk-two" => {
                let lines = match input.get("lines") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(
                        v.as_array()
                            .ok_or_else(|| oops("lines 写成 [{id, text, two}]"))?
                            .iter()
                            .map(|l| match (l["id"].as_str(), l["text"].as_str(), l["two"].as_str()) {
                                (Some(id), Some(text), Some(two)) => Ok(talk::two::TwoLine { id: id.into(), text: text.into(), two: two.into() }),
                                _ => Err(oops("lines 每条要有 id、text、two")),
                            })
                            .collect::<Result<Vec<_>>>()?,
                    ),
                };
                let brain = self.brain.take();
                let got = self.two_lines_for(text(input, "track"), &ids(input, "cueIds"), lines.as_deref(), yes(input, "off"), brain.as_deref().map(|b| b as &dyn crate::auto::Brain));
                self.brain = brain;
                got
            }
            "caption-import" => self.import_captions(text(input, "path").unwrap_or(""), text(input, "track"), input.get("at").and_then(Value::as_f64).unwrap_or(0.0)),
            "caption-translate" => {
                let lines: Option<Vec<String>> = input.get("lines").and_then(Value::as_array).map(|v| v.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect());
                let brain = self.brain.take();
                let got = self.translate_captions(text(input, "track"), text(input, "to").unwrap_or(""), lines.as_deref(), brain.as_deref().map(|b| b as &dyn crate::auto::Brain));
                self.brain = brain;
                got
            }
            "font-add" => self.add_font(text(input, "path").unwrap_or("")),
            "one-click" => {
                let o = OneClick {
                    kind: text(input, "kind").unwrap_or("koubo").into(),
                    files: input.get("files").and_then(Value::as_array).map(|v| v.iter().filter_map(|f| f.as_str().map(String::from)).collect()).unwrap_or_default(),
                    fields: input.get("fields").cloned().unwrap_or(json!({})),
                    answer: text(input, "answer").map(String::from),
                    ask: input.get("ask") != Some(&Value::Bool(false)),
                };
                let brain = self.brain.take();
                let got = self.one_click(&o, brain.as_deref().map(|b| b as &dyn crate::auto::Brain), r);
                self.brain = brain;
                got
            }
            "auto-music" => self.music(text(input, "kind").unwrap_or("koubo")),
            "auto-undo" => {
                let n = self.undo_one_click()?;
                Ok(Reply::new(vec![format!("一键成片整个撤回了（{n} 步）")], json!({ "steps": n })))
            }
            "auto-clean" => self.clean(text(input, "what").unwrap_or("music")),
            "duck" if yes(input, "off") => self.duck_off(&ids(input, "clips")),
            "duck" => {
                let db = |k: &str, d: f64| input.get(k).and_then(Value::as_f64).unwrap_or(d);
                self.duck_with(&ids(input, "clips"), db("speak", crate::sound::DUCK_SPEAK), db("between", crate::sound::DUCK_BETWEEN))
            }
            "even" => self.even(&ids(input, "clips"), input.get("target").and_then(Value::as_f64).unwrap_or(-14.0)),
            "beats" => {
                let bpm = input.get("bpm").and_then(Value::as_f64).unwrap_or(0.0);
                let selected = clip.map(Id::from).or_else(|| ids(input, "clips").into_iter().next());
                let file = text(input, "file");
                if file.is_some() || yes(input, "whole") {
                    self.beats_of_file(selected.as_ref(), file, bpm)
                } else {
                    self.beats_with(&selected.ok_or_else(|| oops("clip 要填一段音乐"))?, every_beats(input.get("every"))?, bpm)
                }
            }
            "pic-mask" => crate::eyes::mask_action(self, input, r),
            "pic-frame" => crate::eyes::frame_action(self, input),
            "pic-cutout" => crate::cutout::cutout_action(self, input, r),
            "pic-reshape" => crate::reshape::reshape_action(self, input, r),
            "pic-face" => crate::reshape::face_action(self, input, r),
            "motion-edit" => crate::eyes::motion_action(self, input, r),
            "voice" => crate::eyes::voice_action(self, input, r),
            "make-film" => self.make_film(input),
            "export-jianying" => self.jianying_reply(text(input, "path").map(std::path::PathBuf::from), &Session::project_export_options(input)?, r),
            n if crate::nle::feature_format(n).is_some() => {
                self.editor_reply(crate::nle::feature_format(n).unwrap_or_default(), text(input, "path").map(std::path::PathBuf::from), input, r)
            }
            "make-voices" => self.make_voices(),
            "make-voice" => {
                let text = input.get("text").and_then(Value::as_str).unwrap_or("");
                let at = input.get("at").and_then(Value::as_f64);
                self.make_voice_with(text, input.get("voice").and_then(Value::as_str), at, input.get("captions") != Some(&Value::Bool(false)), yes(input, "hold"), r)
            }
            "voice-enhance" => self.voice_enhance(&ids(input, "clips"), crate::sound::amount(input)?, yes(input, "off")),
            "voice-try" => {
                let at = input.get("at").and_then(Value::as_f64).map(yunxin_core::secs);
                self.voice_try(&Id::from(clip.ok_or_else(|| oops("clip 要填一段有声音的片段"))?), text(input, "mode").unwrap_or(""), crate::sound::amount(input)?, at)
            }
            "beat-arrange" | "beat-cut" => self.beat_arrange(input, r),
            "beat-fx" => self.beat_fx(input, r),
            "beat-fx-off" => self.beat_fx(&json!({ "off": true, "fx": input.get("fx").or_else(|| input.get("effect")), "clips": input.get("clips") }), r),
            "pic-split" | "split-screen" => self.pic_split(input),
            "pic-shots" | "scene-cut" => self.pic_shots(input, r),
            "color-auto" | "auto-color" => self.color_auto(input, r),
            "speed-all" => self.speed_all(input),
            "pic-look" => self.pic_look(input),
            "template-list" => self.template_list(input),
            "template-apply" => self.template_apply(input),
            n if crate::timelines::NAMES.contains(&n) => self.timeline_action(n, input, r),
            "docs-import" => crate::docs::docs_action(self, input, r),
            "export-slides" => crate::slides::slides_action(self, input, r),
            "cover-save" => crate::cover::cover_save(self, input, r),
            "cover-subject" => crate::cover::cover_subject(self, input, r),
            "cover-auto" => {
                let brain = self.brain.take();
                let got = crate::cover::cover_auto(self, input, brain.as_deref().map(|b| b as &dyn crate::auto::Brain), r);
                self.brain = brain;
                got
            }
            other => Err(oops(format!("没有这个功能：{other}"))),
        }
    }

}
