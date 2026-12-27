
mod app;
mod app_stages;
mod hook;
mod mcpc;
mod stage1;
mod stage4;
mod stages;
mod verify;

use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug)]
pub enum Status {
    Pass(String),
    Fail(String),
    Pending(String),
}

pub fn no_model(msg: String) -> Status {
    if std::env::var("YX_E2E_SKIP_HEAVY").is_ok_and(|v| v == "1") {
        Status::Pending(format!("缺模型（跳过重功能）：{msg}"))
    } else {
        Status::Fail(format!("{msg}（全跑时缺模型算失败；要跳过重功能：./accept.sh --不跑重功能）"))
    }
}

pub struct Ctx {
    pub work: PathBuf,
    pub sample: PathBuf,
    pub build: bool,
    pub state: stage1::State,
    pub live: app_stages::Live,
    pub root: PathBuf,
}

pub type Step = (&'static str, fn(&mut Ctx) -> Status);

fn run_steps(title: &str, steps: &[Step], ctx: &mut Ctx, log: &mut Vec<String>) -> (usize, usize, usize) {
    println!("\n== {title} ==");
    let (mut p, mut f, mut w) = (0, 0, 0);
    let only = std::env::var("YX_E2E_ONLY").unwrap_or_default();
    for (name, step) in steps.iter().filter(|(n, _)| n.starts_with(only.as_str())) {
        let t = Instant::now();
        let (tag, msg) = match step(ctx) {
            Status::Pass(m) => {
                p += 1;
                ("通过", m)
            }
            Status::Fail(m) => {
                f += 1;
                ("失败", m)
            }
            Status::Pending(m) => {
                w += 1;
                ("待接", m)
            }
        };
        let line = format!("[{tag}] {name}（{:.1}s）{}", t.elapsed().as_secs_f64(), if msg.is_empty() { String::new() } else { format!("：{msg}") });
        println!("{line}");
        log.push(line);
    }
    (p, f, w)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let stage = args.iter().find(|a| !a.starts_with("--")).cloned().unwrap_or_else(|| "stage1".into());
    let strict = args.iter().any(|a| a == "--strict");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().map(PathBuf::from).unwrap_or_default();
    let work = std::env::var("YX_E2E_WORK").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir().join(format!("yunxin-e2e-{}", std::process::id())));
    if let Err(e) = std::fs::create_dir(&work) {
        eprintln!("验收需要一个新的工作目录：{e}");
        std::process::exit(2);
    }
    let sample = std::env::var("YX_E2E_SAMPLE").map(PathBuf::from).unwrap_or_else(|_| root.join("crates/engine/tests/fixtures/验收口播.mp4"));
    let sample = sample.canonicalize().unwrap_or(sample);
    let mut ctx = Ctx { work: work.clone(), sample, build: args.iter().any(|a| a == "--build"), state: stage1::State::default(), live: app_stages::Live::default(), root };
    let mut log = Vec::new();
    let (mut p, mut f, mut w) = (0, 0, 0);
    let all = stage == "all";
    let mut add = |r: (usize, usize, usize)| {
        p += r.0;
        f += r.1;
        w += r.2;
    };
    let mut known = false;
    if stage == "explore" {
        let code = std::env::var("YX_E2E_JS").unwrap_or_default();
        match app_stages::explore(&mut ctx, &code) {
            Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default()),
            Err(e) => println!("出错：{e}"),
        }
        ctx.live.app = None;
        return;
    }
    if all || stage == "selftest" {
        known = true;
        add(run_steps("校验器自检（造一个好视频、一个坏视频，看校验器认不认得）", &verify::SELFTEST, &mut ctx, &mut log));
    }
    if all || stage == "migrate" {
        known = true;
        add(run_steps("导入现版草稿", &stages::MIGRATE, &mut ctx, &mut log));
    }
    if all || stage == "stage1" {
        known = true;
        add(run_steps("阶段一：命令行能剪能出片", &stage1::STEPS, &mut ctx, &mut log));
    }
    if all || stage == "stage2" {
        known = true;
        add(run_steps("阶段二：有界面（真起软件，经 Tauri 命令驱动）", &app_stages::STAGE2, &mut ctx, &mut log));
    }
    if all || stage == "stage3" {
        known = true;
        add(run_steps("阶段三：AI 和 MCP（真 yunxin-mcp）", &app_stages::MCP_STEPS, &mut ctx, &mut log));
        add(run_steps("阶段三：内置 AI", &app_stages::AGENT_STEPS, &mut ctx, &mut log));
    }
    if all || stage == "stage4" {
        known = true;
        add(run_steps("阶段四：追平现版（真起软件跑功能、导出、看画面）", &stage4::STAGE4, &mut ctx, &mut log));
    }
    if !known {
        eprintln!("不认识的阶段「{stage}」。可选：stage1 stage2 stage3 stage4 migrate selftest all");
        std::process::exit(2);
    }
    ctx.live.mcp = None;
    ctx.live.app = None;
    let sum = format!("\n合计：通过 {p}，失败 {f}，待接 {w}");
    println!("{sum}");
    log.push(sum);
    if let Err(e) = std::fs::write(work.join("report.txt"), log.join("\n")) {
        eprintln!("验收工作目录报告写入失败：{e}");
        std::process::exit(2);
    }
    if let Some(p) = std::env::var_os("YX_E2E_REPORT").filter(|p| !p.is_empty()) {
        if let Err(e) = std::fs::write(&p, log.join("\n") + "\n") {
            eprintln!("报告写不进 {}：{e}", PathBuf::from(&p).display());
            std::process::exit(2);
        }
    }
    println!("工作目录和抓帧图：{}", work.display());
    if p + f + w == 0 {
        eprintln!("未匹配到验收步骤，请检查 YX_E2E_ONLY");
        std::process::exit(2);
    }
    if f > 0 || (strict && w > 0) {
        std::process::exit(1);
    }
}
