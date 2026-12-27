
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::ExitCode;
use yunxin_core::{Error, Op, Reporter};
use yunxin_engine::{AiBrain, Config, ExportSpec, OneClick, Reply, Session};

const HELP: &str = "SpicaCut命令行

用法：yunxin <命令> <草稿文件夹> [参数]

  new <草稿> [--name 名字]                 新建草稿（竖屏 1080×1920、30 帧）
  import <草稿> <文件…> [--ref] [--place]   导入素材（默认拷进 assets/；--ref 只引用；--place 视频接到主轨末尾）
  ops <草稿> <ops.json | ->                执行一串操作（JSON 数组，写法见 接口.md），一步撤销
  listen <草稿> [--clip ID] [--again]      听口播，打出逐字稿
  cut-talk <草稿> [--clip ID] [--pause 0.7] [--mark-only]
                                           按规则标口误和长停顿，再剪掉
  captions <草稿> [--clip ID]              按口播生成字幕
  music <草稿> [--off]                     配乐（说话时自动变小）
  one-click <草稿> [--kind koubo|product|promo] [--title 标题] [--no-music] [--fields JSON] [--files 文件…]
                                           一键成片（默认口播）。产品介绍、活动促销：--fields 是 JSON（name、points、price、offers…），
                                           --files 后面跟草稿里的照片视频（相对草稿文件夹）。设了 YUNXIN_AI_BASE_URL、YUNXIN_AI_MODEL 和
                                           YUNXIN_AI_CUSTOM_KEY 用 AI 找口误、想标题、写文案，没设按规则、用填的原话
  brief <草稿>                             简报
  undo <草稿> [--redo] [--one-click]       撤销 / 重做 / 整个一键成片撤回
  tool <草稿> <jianji_工具名> [参数JSON]    跟外面的 AI（MCP）、软件里的 AI 同一套 16 个工具
  run <草稿> <功能名> [参数JSON]            跑一个功能（MCP 的 run）：yunxin.pic-mask 打码、yunxin.motion-edit 防抖补帧、
                                           yunxin.voice 人声分离降噪变声、yunxin.pic-cutout 智能抠像、yunxin.beats 踩点、yunxin.make-voice AI 配音……
  export <草稿> [--out 文件] [--fps 30] [--4k] [--loudness -14 | --loudness off] [--from 秒] [--to 秒]
                                           导出 MP4（默认响度 -14 LUFS），导完自动检查；--from/--to 只导一段

找语音识别、配乐库、模型：环境变量 YUNXIN_SPEECH_DIR、YUNXIN_LIBRARY、YUNXIN_WORDS（替换表）、YUNXIN_FFMPEG_DIR、
YUNXIN_FACE_MODEL（人脸模型）、YUNXIN_SEPARATION_DIR（人声分离模型）、YUNXIN_MATTING_MODEL（人像抠图模型）。";

struct Args {
    pos: Vec<String>,
    flags: Vec<(String, Option<String>)>,
}

impl Args {
    fn parse(raw: Vec<String>, valued: &[&str]) -> Args {
        let (mut pos, mut flags) = (Vec::new(), Vec::new());
        let mut it = raw.into_iter();
        while let Some(a) = it.next() {
            if let Some(f) = a.strip_prefix("--") {
                let v = if valued.contains(&f) { it.next() } else { None };
                flags.push((f.to_string(), v));
            } else {
                pos.push(a);
            }
        }
        Args { pos, flags }
    }
    fn has(&self, f: &str) -> bool {
        self.flags.iter().any(|x| x.0 == f)
    }
    fn get(&self, f: &str) -> Option<&str> {
        self.flags.iter().find(|x| x.0 == f).and_then(|x| x.1.as_deref())
    }
}

fn progress() -> Reporter {
    let last = std::sync::Mutex::new((String::new(), -1i64));
    Reporter::new(move |p| {
        let step = (p.fraction() * 20.0).floor() as i64;
        let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
        if p.total > 0 && (l.0 != p.task || l.1 != step) {
            *l = (p.task.clone(), step);
            eprintln!("  {} {:>3.0}% {}", p.task, p.fraction() * 100.0, p.message);
        }
    })
}

fn print(r: &Reply) {
    for l in &r.lines {
        println!("{l}");
    }
}

fn brain() -> Result<Option<AiBrain>, Error> {
    let read = |name: &str| std::env::var(name).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let Some(base_url) = read("YUNXIN_AI_BASE_URL") else { return Ok(None) };
    if !yunxin_ai::Provider::valid_base_url(&base_url) {
        return Err(Error::invalid(format!("{}\n{}", yunxin_ai::Provider::INVALID_URL_ZH, yunxin_ai::Provider::INVALID_URL_EN)));
    }
    let (Some(model), Some(key)) = (read("YUNXIN_AI_MODEL"), read("YUNXIN_AI_CUSTOM_KEY")) else { return Ok(None) };
    let provider = yunxin_ai::Provider::custom(base_url, key, model);
    Ok(Some(AiBrain(yunxin_ai::ChatClient::new(provider, Default::default()))))
}

fn run(cmd: &str, a: &Args) -> Result<(), Error> {
    let dir = PathBuf::from(a.pos.first().ok_or_else(|| Error::invalid("要给草稿文件夹"))?);
    let config = Config::from_env();
    if cmd == "new" {
        let s = Session::create(&dir, a.get("name").unwrap_or(""), config)?;
        println!("新建好了：{}", s.dir.display());
        return Ok(());
    }
    let mut s = Session::open(&dir, config)?;
    s.speaker = Some(Box::new(yunxin_engine::AiSpeaker::new()));
    let clip = a.get("clip");
    match cmd {
        "import" => {
            let files: Vec<PathBuf> = a.pos[1..].iter().map(PathBuf::from).collect();
            if files.is_empty() {
                return Err(Error::invalid("要给导入的文件"));
            }
            let rels = s.import(&files, !a.has("ref"))?;
            for r in &rels {
                println!("{r}");
            }
            if a.has("place") {
                let videos: Vec<String> = rels.into_iter().filter(|r| s.probe(r).is_ok_and(|m| m.kind == yunxin_media::MediaKind::Video)).collect();
                println!("放上时间线 {} 段", s.place_videos(&videos)?);
            }
        }
        "ops" => {
            let src = a.pos.get(1).ok_or_else(|| Error::invalid("要给 ops 的 JSON 文件（- 是从标准输入读）"))?;
            let text = if src == "-" {
                std::io::read_to_string(std::io::stdin()).map_err(|e| Error::invalid(e.to_string()))?
            } else {
                std::fs::read_to_string(src).map_err(|e| Error::invalid(format!("读不了 {src}：{e}")))?
            };
            let ops: Vec<Op> = serde_json::from_str(&text).map_err(|e| Error::invalid(format!("ops 写得不对：{e}")))?;
            let ids = s.apply(&ops, "命令行")?;
            println!("改好了（{} 步）{}", ops.len(), if ids.is_empty() { String::new() } else { format!("，新建 {}", ids.iter().map(|i| i.0.as_str()).collect::<Vec<_>>().join("、")) });
        }
        "listen" => print(&s.listen(clip, a.has("again"), &progress())?),
        "cut-talk" => {
            s.listen(clip, false, &progress())?;
            let pause: f64 = a.get("pause").map(|p| p.parse().map_err(|_| Error::invalid("--pause 要是秒数"))).transpose()?.unwrap_or(0.7);
            let marked = s.mark_auto(clip, pause)?;
            if a.has("mark-only") {
                print(&marked);
            } else {
                print(&s.cut_talk(clip)?);
            }
        }
        "captions" => print(&s.captions(clip)?),
        "music" => {
            if a.has("off") {
                print(&s.clean_music()?);
            } else {
                let got = s.music("koubo")?;
                print(&got);
                let ids: Vec<yunxin_core::Id> = got.data["clips"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(yunxin_core::Id::from)).collect();
                if !ids.is_empty() {
                    print(&s.duck(&ids)?);
                }
            }
        }
        "one-click" => {
            let mut fields: Value = a.get("fields").map(|j| serde_json::from_str(j).map_err(|e| Error::invalid(format!("--fields 不是 JSON：{e}")))).transpose()?.unwrap_or(json!({}));
            if let Some(t) = a.get("title") {
                fields["title"] = json!(t);
            }
            if a.has("no-music") {
                fields["music"] = json!(false);
            }
            let b = brain()?;
            let files: Vec<String> = a.pos[1..].to_vec();
            let o = OneClick { kind: a.get("kind").unwrap_or("koubo").into(), fields, files, ..Default::default() };
            print(&s.one_click(&o, b.as_ref().map(|b| b as &dyn yunxin_engine::Brain), &progress())?);
        }
        "brief" => print!("{}", s.brief()),
        "undo" => {
            if a.has("one-click") {
                println!("一键成片整个撤回了（{} 步）", s.undo_one_click()?);
            } else {
                let got = if a.has("redo") { s.redo()? } else { s.undo()? };
                println!("{}", got.map_or("没有了".into(), |l| format!("{}：{l}", if a.has("redo") { "重做" } else { "撤销" })));
            }
        }
        "tool" => {
            let name = a.pos.get(1).ok_or_else(|| Error::invalid("要给工具名，比如 jianji_brief"))?.clone();
            let args: Value = a.pos.get(2).map(|j| serde_json::from_str(j).map_err(|e| Error::invalid(format!("参数不是 JSON：{e}")))).transpose()?.unwrap_or(json!({}));
            s.brain = brain()?.map(|b| Box::new(b) as Box<dyn yunxin_engine::Brain + Send + Sync>);
            let mut tools = yunxin_engine::agent_tools(yunxin_engine::OneSession::new(s));
            let rt = tokio::runtime::Runtime::new().map_err(|e| Error::invalid(e.to_string()))?;
            let out = rt.block_on(yunxin_ai::Editor::call(&mut tools, &name, args));
            println!("{}", out.text);
            if !out.ok {
                return Err(Error::invalid("工具没做成"));
            }
            return Ok(());
        }
        "run" => {
            let name = a.pos.get(1).ok_or_else(|| Error::invalid("要给功能名，比如 yunxin.pic-mask"))?;
            let args: Value = a.pos.get(2).map(|j| serde_json::from_str(j).map_err(|e| Error::invalid(format!("参数不是 JSON：{e}")))).transpose()?.unwrap_or(json!({}));
            let got = s.run(name, &args, &progress())?;
            print(&got);
            if got.data.get("ok") == Some(&Value::Bool(false)) {
                return Err(Error::invalid("没做干净，看上面点名的地方"));
            }
        }
        "export" => {
            let loudness = match a.get("loudness") {
                None => Some(-14.0),
                Some("off") => None,
                Some(x) => Some(x.parse().map_err(|_| Error::invalid("--loudness 要是 LUFS 数（比如 -14）或 off"))?),
            };
            let fps = a.get("fps").map(|f| f.parse().map_err(|_| Error::invalid("--fps 要是整数"))).transpose()?;
            let sec = |k: &str| a.get(k).map(|x| x.parse::<f64>().map(yunxin_core::secs).map_err(|_| Error::invalid(format!("--{k} 要是秒数")))).transpose();
            let (from, to) = (sec("from")?, sec("to")?);
            let range = (from.is_some() || to.is_some()).then(|| (from.unwrap_or(0), to.unwrap_or(i64::MAX)));
            let spec = ExportSpec { out: a.get("out").map(PathBuf::from), fps, uhd: a.has("4k"), loudness, range };
            let got = s.export(&spec, &progress())?;
            print(&got);
            if got.lines.iter().any(|l| l.starts_with('✗')) {
                return Err(Error::invalid("导出来的片子检查没过"));
            }
        }
        other => return Err(Error::invalid(format!("没有这个命令：{other}\n\n{HELP}"))),
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.is_empty() || matches!(raw[0].as_str(), "-h" | "--help" | "help") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let cmd = raw.remove(0);
    let a = Args::parse(raw, &["name", "clip", "pause", "title", "out", "fps", "loudness", "from", "to", "kind", "fields"]);
    match run(&cmd, &a) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("✗ {e}");
            ExitCode::FAILURE
        }
    }
}
