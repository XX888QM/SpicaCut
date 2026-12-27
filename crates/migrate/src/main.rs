
use std::path::PathBuf;
use yunxin_migrate::convert::{import_draft, Options};

fn main() {
    let mut args = std::env::args().skip(1);
    let mut draft = None;
    let mut out = None;
    while let Some(a) = args.next() {
        if a == "--out" {
            out = args.next().map(PathBuf::from);
        } else {
            draft = Some(PathBuf::from(a));
        }
    }
    let Some(draft) = draft else {
        eprintln!("用法：yunxin-migrate <现版草稿文件夹> [--out <输出文件夹>]");
        std::process::exit(2);
    };
    let out = out.unwrap_or_else(|| draft.clone());
    let opts = Options { draft_dir: draft.clone(), out_dir: out.clone(), ..Default::default() };
    let imp = match import_draft(&opts) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("导入失败：{e}");
            std::process::exit(1);
        }
    };
    let name = if imp.project.name.is_empty() { "草稿".to_string() } else { imp.project.name.clone() };
    let text = imp.report.to_text(&name);
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(&out)?;
        std::fs::write(out.join("导入报告.txt"), &text)
    };
    if let Err(e) = write().map_err(|e| e.to_string()).and_then(|_| imp.project.save(out.join(format!("{name}.yxproj"))).map_err(|e| e.message)) {
        eprintln!("写文件失败：{e}");
        std::process::exit(1);
    }
    println!("{text}");
}
