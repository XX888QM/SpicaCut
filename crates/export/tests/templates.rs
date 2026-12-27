
use std::path::Path;
use std::process::Command;
use yunxin_core::Project;
use yunxin_export::*;

#[path = "../../templates/tools/test_media.rs"]
pub mod test_media;

fn frame_rgb(t: &Tools, f: &Path, at: f64) -> Vec<u8> {
    let o = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{at:.3}"), "-i"])
        .arg(f)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    o.stdout
}

fn rms(t: &Tools, f: &Path, at: f64) -> f64 {
    let o = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{at:.3}"), "-t", "0.5", "-i"])
        .arg(f)
        .args(["-vn", "-f", "f32le", "-ac", "1", "-ar", "48000", "-"])
        .output()
        .unwrap();
    let x: Vec<f32> = o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

#[test]
fn template_make_set_sticker_and_music_export() {
    let t = Tools::locate(None).unwrap();
    let dir = std::env::temp_dir().join(format!("yx-export-tpl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let road = yunxin_templates::templates().into_iter().find(|x| x.id == "road").unwrap();
    let road_secs = road.beats * road.music.beat;
    let mut media = Vec::new();
    for (i, p) in road.samples.iter().enumerate() {
        let name = format!("assets/{i}-{p}.jpg");
        std::fs::copy(test_media::photo(i + 2), dir.join(&name)).unwrap();
        media.push(serde_json::json!({ "path": name }));
    }
    for (i, p) in ["car_front", "car_side", "car_key"].into_iter().enumerate() {
        std::fs::copy(test_media::photo(i), dir.join(format!("assets/{p}.jpg"))).unwrap();
    }
    let photos: Vec<serde_json::Value> = ["car_front", "car_side", "car_key"].iter().map(|p| serde_json::json!({ "path": format!("assets/{p}.jpg"), "video": false, "secs": 0.0, "width": 240, "height": 426 })).collect();
    let input = serde_json::json!({ "texts": { "name": "汉兰达 2026 款", "slogan": "七座大空间", "price": "268", "brand": "星河租车", "phone": "138 0000 0000" }, "photos": photos, "points": ["七座大空间|一家人坐得下", "省油|百公里六个油"] });
    let made = yunxin_templates::make::make("car", "blue", &serde_json::from_value(input.clone()).unwrap()).unwrap();
    let car_secs = made.template.beats * made.template.music.beat;
    let us = |s: f64| (s * 1e6).round() as i64;
    let total = road_secs + car_secs;
    test_media::tone(&t.ffmpeg, &dir.join("music.m4a"), road.music.from + total);
    let p = Project::from_json(
        &serde_json::json!({ "version": 1, "stage": { "width": 360, "height": 640, "fps": { "num": 30, "den": 1 } }, "tracks": [
            { "id": "t1", "kind": "video", "main": true, "clips": [
                { "id": "c1", "start": 0, "src_in": 0, "src_out": us(road_secs), "source": { "type": "template", "template": "road", "params": { "fill": { "media": media } }, "duration": us(road_secs) } },
                { "id": "c2", "start": us(road_secs), "src_in": 0, "src_out": us(car_secs), "source": { "type": "template", "template": "make:car", "params": { "make": { "set": "car", "theme": "blue", "input": input } }, "duration": us(car_secs) } }] },
            { "id": "st", "kind": "sticker", "clips": [{ "id": "s1", "start": us(1.0), "src_in": 0, "src_out": us(5.0), "source": { "type": "sticker", "name": "yx-arrow" },
                "visual": { "transform": { "x": 83, "y": 167, "scale_x": 0.6, "scale_y": 0.6 } } }] },
            { "id": "t2", "kind": "audio", "clips": [{ "id": "m", "start": 0, "src_in": us(road.music.from), "src_out": us(road.music.from + total), "source": { "type": "audio", "path": "music.m4a" } }] }] })
        .to_string(),
    )
    .unwrap_or_else(|e| panic!("{}", e.message));
    let out = dir.join("tpl.mp4");
    let mut o = ExportOptions::new(&out);
    o.resolution = Some(Resolution::P720);
    export_project(&p, &dir, &o, &Reporter::silent()).unwrap();
    let frames = (total * 30.0).round() as u64;
    assert_eq!(verify(&t, &out, &Expect { frames, fps: yunxin_export::Fps::new(30, 1), width: 720, height: 1280, audio: true }).unwrap(), Vec::<String>::new());

    let px = frame_rgb(&t, &out, 3.0);
    let mut without_sticker = p.clone();
    without_sticker.tracks.iter_mut().find(|track| track.id.as_str() == "st").unwrap().hidden = true;
    let clean = dir.join("no-sticker.mp4");
    let mut check = ExportOptions::new(&clean);
    check.range = Some((us(3.0), us(3.2)));
    check.resolution = Some(Resolution::P720);
    export_project(&without_sticker, &dir, &check, &Reporter::silent()).unwrap();
    let base = frame_rgb(&t, &clean, 0.0);
    assert_eq!(base.len(), 720 * 1280 * 3);
    assert_eq!(px.len(), base.len());
    let is_red = |c: &[u8]| c[0] > 160 && c[1] < 90 && c[2] < 90;
    let red = px.chunks_exact(3).zip(base.chunks_exact(3)).enumerate().filter(|(i, (c, before))| {
        (i % 720 >= 360) && (i / 720 >= 640) && is_red(c) && !is_red(before)
    }).count();
    assert!(red > 1000, "贴纸没画出来：新增红像素 {red}");
    let px = frame_rgb(&t, &out, 1.0);
    let green = px.chunks_exact(3).filter(|c| c[1] as i32 > c[0] as i32 + 40 && c[1] as i32 > c[2] as i32 + 20).count();
    assert!(green > 5000, "road 的路牌没画出来：绿像素 {green}");
    let px = frame_rgb(&t, &out, road_secs + 1.5);
    let bright = px.chunks_exact(3).filter(|c| c.iter().all(|&v| v > 200)).count();
    assert!(bright > 50_000, "车辆介绍没画出来：亮像素 {bright}");
    assert!(rms(&t, &out, 2.0) > 0.01 && rms(&t, &out, total - 2.0) > 0.01, "配乐没进成片");
    let _ = std::fs::remove_dir_all(&dir);
}
