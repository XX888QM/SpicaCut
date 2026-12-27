
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;
use yunxin_core::Project;
use yunxin_export::*;

fn ffmpeg(args: &[&str]) -> Vec<u8> {
    let o = Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}

fn gray(f: &Path, at: f64) -> Vec<u8> {
    ffmpeg(&["-ss", &format!("{at:.3}"), "-i", f.to_str().unwrap(), "-frames:v", "1", "-vf", "scale=180:320,format=gray", "-f", "rawvideo", "-"])
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else if !p.extension().is_some_and(|x| x == "png" || x == "mp4") {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (a16, out) = (PathBuf::from(&a[1]), PathBuf::from(&a[2]));
    let t = Tools::locate(None).unwrap();
    let road = yunxin_templates::templates().into_iter().find(|x| x.id == "road").unwrap();
    let road_secs = road.beats * road.music.beat;
    let road_media: Vec<serde_json::Value> = road.samples.iter().enumerate().map(|(i, p)| serde_json::json!({ "path": format!("assets/{i}-{p}.jpg") })).collect();
    let road_params = serde_json::json!({ "fill": { "media": road_media } });
    let photos: Vec<serde_json::Value> = ["car_front", "car_side", "car_key"].iter().map(|p| serde_json::json!({ "path": format!("assets/{p}.jpg"), "video": false, "secs": 0.0, "width": 1024, "height": 1024 })).collect();
    let input = serde_json::json!({ "texts": { "name": "汉兰达 2026 款", "slogan": "七座大空间", "price": "268", "note": "押金可免", "brand": "星河租车", "phone": "138 0000 0000" }, "photos": photos, "points": ["七座大空间|一家人坐得下", "省油|百公里六个油", "手续全|随时看车"] });
    let made = yunxin_templates::make::make("car", "blue", &serde_json::from_value(input.clone()).unwrap()).unwrap();
    let car_secs = made.template.beats * made.template.music.beat;
    let car_params = serde_json::json!({ "make": { "set": "car", "theme": "blue", "input": input } });
    let us = |s: f64| (s * 1e6).round() as i64;
    let tpl = |id: &str, start: f64, secs: f64, template: &str, params: &serde_json::Value| {
        serde_json::json!({ "id": id, "start": us(start), "src_in": 0, "src_out": us(secs), "source": { "type": "template", "template": template, "params": params, "duration": us(secs) } })
    };
    let music = |secs: f64| serde_json::json!({ "id": "t2", "kind": "audio", "clips": [{ "id": "m", "start": 0, "src_in": us(road.music.from), "src_out": us(road.music.from + secs), "source": { "type": "audio", "path": "music.m4a" } }] });
    let project = |tracks: Vec<serde_json::Value>| -> Project {
        Project::from_json(&serde_json::json!({ "version": 1, "stage": { "width": 1080, "height": 1920, "fps": { "num": 30, "den": 1 } }, "tracks": tracks }).to_string()).unwrap()
    };

    let cases = [
        ("road", road_secs, project(vec![serde_json::json!({ "id": "t1", "kind": "video", "main": true, "clips": [tpl("c1", 0.0, road_secs, "road", &road_params)] }), music(road_secs)])),
        ("make-car", car_secs, project(vec![serde_json::json!({ "id": "t1", "kind": "video", "main": true, "clips": [tpl("c1", 0.0, car_secs, "make:car", &car_params)] })])),
    ];
    for (name, secs, p) in &cases {
        let dir = out.join(name);
        copy_dir(&a16.join(name), &dir);
        let f = dir.join("a13.mp4");
        let s = Instant::now();
        export_project(p, &dir, &ExportOptions::new(&f), &Reporter::silent()).unwrap();
        let el = s.elapsed().as_secs_f64();
        let bad = verify(&t, &f, &Expect { frames: (secs * 30.0).round() as u64, fps: yunxin_export::Fps::new(30, 1), width: 1080, height: 1920, audio: true }).unwrap();
        let diffs: Vec<String> = (1..=8)
            .map(|k| {
                let at = secs * k as f64 / 9.0;
                let (x, y) = (gray(&f, at), gray(&a16.join(name).join("out.mp4"), at));
                format!("{:.1}", x.iter().zip(&y).map(|(a, b)| (*a as f64 - *b as f64).abs()).sum::<f64>() / x.len() as f64)
            })
            .collect();
        println!("{name}：{secs:.1} 秒导出用 {el:.1} 秒；校验问题 {bad:?}；跟 A16 成片 8 个时刻平均每像素差 [{}]（0–255）", diffs.join(", "));
    }

    let dir = out.join("combo");
    copy_dir(&a16.join("road"), &dir);
    copy_dir(&a16.join("make-car/assets"), &dir.join("assets"));
    let total = road_secs + car_secs;
    let p = project(vec![
        serde_json::json!({ "id": "t1", "kind": "video", "main": true, "clips": [tpl("c1", 0.0, road_secs, "road", &road_params), tpl("c2", road_secs, car_secs, "make:car", &car_params)] }),
        serde_json::json!({ "id": "st", "kind": "sticker", "clips": [{ "id": "s1", "start": us(1.0), "src_in": 0, "src_out": us(6.0), "source": { "type": "sticker", "name": "yx-arrow" },
            "visual": { "transform": { "x": 250, "y": 500, "scale_x": 0.6, "scale_y": 0.6 }, "anim": { "in": { "name": "sticker-draw", "duration": 1500000 } } } }] }),
        music(total),
    ]);
    let f = dir.join("combo.mp4");
    let s = Instant::now();
    export_project(&p, &dir, &ExportOptions::new(&f), &Reporter::silent()).unwrap();
    let el = s.elapsed().as_secs_f64();
    let bad = verify(&t, &f, &Expect { frames: (total * 30.0).round() as u64, fps: yunxin_export::Fps::new(30, 1), width: 1080, height: 1920, audio: true }).unwrap();
    println!("combo：{total:.1} 秒导出用 {el:.1} 秒；校验问题 {bad:?}");
    let times = [1.5, 3.0, road_secs * 0.6, road_secs + 1.5, road_secs + car_secs * 0.5, total - 1.0];
    let mut args: Vec<String> = Vec::new();
    for at in times {
        args.extend(["-ss".into(), format!("{at:.3}"), "-i".into(), f.to_string_lossy().into_owned()]);
    }
    let chains: String = (0..times.len()).map(|i| format!("[{i}:v]trim=end_frame=1,scale=270:480[v{i}];")).collect();
    let ins: String = (0..times.len()).map(|i| format!("[v{i}]")).collect();
    args.extend(["-filter_complex".into(), format!("{chains}{ins}hstack=inputs={}", times.len()), "-frames:v".into(), "1".into(), out.join("combo-sheet.png").to_string_lossy().into_owned()]);
    ffmpeg(&args.iter().map(String::as_str).collect::<Vec<_>>());
    println!("抓帧图：{}（时刻 {times:?}）", out.join("combo-sheet.png").display());
}
