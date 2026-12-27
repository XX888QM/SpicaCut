use std::time::Instant;
use yunxin_export::*;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 3 {
        eprintln!("用法：export_project 草稿.yxproj 成片.mp4 [响度LUFS]");
        std::process::exit(2);
    }
    let file = std::path::Path::new(&a[1]);
    let p = yunxin_core::Project::load(file).unwrap_or_else(|e| panic!("{}", e.message));
    let mut o = ExportOptions::new(&a[2]);
    o.audio = Some(AudioSettings { bitrate_kbps: 192, loudness: a.get(3).map(|v| v.parse().expect("响度要是数字")) });
    let r = Reporter::new(|p| eprint!("\r{} {}/{} {}   ", p.task, p.done, p.total, p.message));
    let s = Instant::now();
    match export_project(&p, file.parent().unwrap_or(std::path::Path::new(".")), &o, &r) {
        Ok(out) => println!("\n导出完成：{}（{:.2} 秒）", out.display(), s.elapsed().as_secs_f64()),
        Err(e) => {
            eprintln!("\n导出失败：{e}");
            std::process::exit(1);
        }
    }
}
