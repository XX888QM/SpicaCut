
mod preview;

use preview::{raster, src_root, template_svg, Fonts};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn png(t: &yunxin_templates::Template, secs: f64, fonts: &Fonts, w: u32, h: u32, out: &Path) {
    let svg = template_svg(t, secs, fonts, w, h);
    if std::env::var("YX_SVG").is_ok() {
        std::fs::write(out.with_extension("svg"), &svg).unwrap();
    }
    raster(&svg, fonts).save_png(out).unwrap();
}

fn grid(cells: &[(PathBuf, String)], cols: usize, cw: u32, ch: u32, out: &Path, fonts: &Fonts, fit: &str) {
    let rows = cells.len().div_ceil(cols);
    let lab = 34;
    let (w, h) = (cols as u32 * cw, rows as u32 * (ch + lab));
    let mut s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\"><rect width=\"{w}\" height=\"{h}\" fill=\"#111\"/>");
    for (i, (p, label)) in cells.iter().enumerate() {
        let (x, y) = ((i % cols) as u32 * cw, (i / cols) as u32 * (ch + lab));
        let _ = write!(s, "<image href=\"{}\" x=\"{x}\" y=\"{y}\" width=\"{cw}\" height=\"{ch}\" preserveAspectRatio=\"xMidYMid {fit}\"/>", p.display());
        let _ = write!(s, "<text x=\"{}\" y=\"{}\" font-family=\"PingFang SC, Hiragino Sans GB\" font-size=\"20\" fill=\"#fff\" text-anchor=\"middle\">{label}</text>", x + cw / 2, y + ch + 24);
    }
    s += "</svg>";
    raster(&s, fonts).save_png(out).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let fonts = Fonts::system(&src_root());
    let all = yunxin_templates::templates();
    match args.first().map(String::as_str) {
        Some("one") => {
            let t = all.iter().find(|t| t.id == args[1]).expect("没有这个模板");
            let secs: f64 = args[2].parse().unwrap();
            png(t, secs, &fonts, 540, 960, Path::new(&args[3]));
        }
        Some("sheet") => {
            let dir = PathBuf::from(&args[1]);
            let cells = dir.join("cells");
            std::fs::create_dir_all(&cells).unwrap();
            let mut mid = Vec::new();
            for t in &all {
                let total = t.beats * t.music.beat;
                let half = total / 2.0;
                let cover = t.cover * t.music.beat;
                let new_mid = cells.join(format!("{}-mid.png", t.id));
                let new_cover = cells.join(format!("{}-cover.png", t.id));
                png(t, half, &fonts, 360, 640, &new_mid);
                png(t, cover, &fonts, 360, 640, &new_cover);
                mid.push((new_mid, format!("{} {}", t.id, t.name)));
                println!("{} {}", t.id, t.name);
            }
            grid(&mid, 10, 360, 640, &dir.join("模板中点总览.png"), &fonts, "slice");
            println!("写好了：{}", dir.display());
        }
        Some("shelf") => {
            let dir = PathBuf::from(&args[1]);
            let cells = dir.join("cells");
            std::fs::create_dir_all(&cells).unwrap();
            let mut list = Vec::new();
            for x in yunxin_templates::text_templates() {
                let layer = x.frame(1.6, 4.0, &Default::default(), &Default::default(), &fonts);
                let mut svg = preview::Svg::new(&fonts);
                svg.layer(&layer);
                let (w, h) = (x.size.w, x.size.h);
                let k = 360.0 / w;
                let body = svg.finish(w, h, 360, (h * k) as u32).replacen("<defs>", &format!("<rect width=\"{w}\" height=\"{h}\" fill=\"#4a6a7a\"/><defs>"), 1);
                let out = cells.join(format!("text-{}.png", x.id));
                raster(&body, &fonts).save_png(&out).unwrap();
                list.push((out, x.name.clone()));
            }
            for st in yunxin_templates::stickers() {
                let out = cells.join(format!("sticker-{}.png", st.id));
                let svg = st.svg.replacen("<svg ", "<svg width=\"360\" height=\"360\" ", 1).replacen(">", "><rect x=\"-10\" y=\"-10\" width=\"120\" height=\"120\" fill=\"#4a6a7a\"/>", 1);
                raster(&svg, &fonts).save_png(&out).unwrap();
                list.push((out, st.name.clone()));
            }
            grid(&list, 9, 360, 200, &dir.join("文字模板和贴纸.png"), &fonts, "meet");
            println!("写好了：{}", dir.display());
        }
        _ => eprintln!("用法：preview one <编号> <秒> <出图.png> | preview sheet <文件夹>"),
    }
}
