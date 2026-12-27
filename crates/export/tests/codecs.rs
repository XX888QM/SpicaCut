
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_core::Project;
use yunxin_export::*;

const W: usize = 320;
const H: usize = 568;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-export-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn probe(t: &Tools, f: &Path, what: &str) -> String {
    let o = Command::new(&t.ffprobe).args(["-v", "error", "-show_entries", what, "-of", "csv=p=0"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn packets(t: &Tools, f: &Path) -> String {
    let o = Command::new(&t.ffprobe).args(["-v", "error", "-count_packets", "-select_streams", "v:0", "-show_entries", "stream=nb_read_packets,r_frame_rate", "-of", "csv=p=0"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn rgba_at(t: &Tools, f: &Path, n: u32) -> Vec<u8> {
    let o = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(f)
        .args(["-vf", &format!("select=eq(n\\,{n})"), "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert_eq!(o.stdout.len(), W * H * 4, "{}：{}", f.display(), String::from_utf8_lossy(&o.stderr));
    o.stdout
}

fn rms(t: &Tools, f: &Path) -> f64 {
    let o = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-i"]).arg(f).args(["-vn", "-f", "f32le", "-ac", "1", "-ar", "48000", "-"]).output().unwrap();
    let x: Vec<f32> = o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn project(d: &Path, t: &Tools) -> Project {
    let ok = Command::new(&t.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=f=440:r=48000:d=1", "-c:a", "aac"]).arg(d.join("tone.m4a")).status().unwrap();
    assert!(ok.success());
    Project::from_json(&format!(
        r##"{{"version":1,"stage":{{"width":{W},"height":{H},"fps":{{"num":30,"den":1}},"background":{{"type":"color","color":"#2040c0"}}}},"tracks":[
        {{"id":"t1","kind":"video","main":true,"clips":[{{"id":"c1","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"solid","color":"#ff8000"}},
          "visual":{{"transform":{{"y":-142,"scale_x":1,"scale_y":0.5}}}}}}]}},
        {{"id":"t2","kind":"text","clips":[{{"id":"c2","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"text","text":"云鑫","style":{{"size":80}}}},"visual":{{"transform":{{"y":120}}}}}}]}},
        {{"id":"t3","kind":"audio","clips":[{{"id":"c3","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"audio","path":"tone.m4a","duration":1000000}}}}]}}]}}"##
    ))
    .unwrap_or_else(|e| panic!("{}", e.message))
}

#[test]
fn prores_422_hq_reads_back_right() {
    let t = Tools::locate(None).unwrap();
    let d = dir("prores422");
    let p = project(&d, &t);
    for (name, encoder) in [("hq.mov", EncoderChoice::Auto), ("hq-ks.mov", EncoderChoice::Software)] {
        let out = d.join(name);
        let mut o = ExportOptions::new(&out);
        (o.codec, o.container, o.encoder) = (Codec::ProRes422Hq, Container::Mov, encoder);
        export_project(&p, &d, &o, &Reporter::silent()).unwrap_or_else(|e| panic!("{name}: {e}"));
        let v = probe(&t, &out, "stream=codec_name,profile,pix_fmt,color_space,color_transfer,color_primaries");
        println!("{name}：{v}");
        assert!(v.contains("prores") && v.contains("HQ") && v.contains("yuv422p10le") && v.contains("bt709"), "{name}: {v}");
        assert_eq!(packets(&t, &out), "30/1,30", "{name}");
        let a = probe(&t, &out, "stream=codec_type,codec_name");
        assert!(a.contains("audio") && a.contains("aac"), "{name} 声音：{a}");
        assert!(rms(&t, &out) > 0.05, "{name} 声音太小");
        let px = rgba_at(&t, &out, 15);
        let at = |x: usize, y: usize| &px[(y * W + x) * 4..(y * W + x) * 4 + 4];
        let near = |c: &[u8], want: [u8; 3]| c.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 6) && c[3] == 255;
        assert!(near(at(160, 60), [255, 128, 0]), "{name} 橙色块 {:?}", at(160, 60));
        assert!(near(at(10, 540), [0x20, 0x40, 0xc0]), "{name} 背景 {:?}", at(10, 540));
        let white = (380..460).flat_map(|y| (60..260).map(move |x| (x, y))).filter(|&(x, y)| at(x, y)[..3].iter().all(|&c| c >= 245)).count();
        assert!(white > 300, "{name} 白字 {white} 个点");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn png_sequence_is_a_zip_of_transparent_frames() {
    let t = Tools::locate(None).unwrap();
    let d = dir("png");
    let p = project(&d, &t);
    let out = d.join("片子.zip");
    let mut o = ExportOptions::new(&out);
    (o.codec, o.container) = (Codec::Png, Container::Zip);
    assert!(o.audio.is_some());
    export_project(&p, &d, &o, &Reporter::silent()).unwrap();
    let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
    let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().to_string()).collect();
    assert_eq!(names.len(), 30, "一秒 30 张");
    assert_eq!(names.first().map(String::as_str), Some("片子_000000.png"));
    assert_eq!(names.last().map(String::as_str), Some("片子_000029.png"));
    let one = d.join("one.png");
    std::io::copy(&mut z.by_name("片子_000015.png").unwrap(), &mut std::fs::File::create(&one).unwrap()).unwrap();
    let v = probe(&t, &one, "stream=codec_name,pix_fmt,width,height");
    assert_eq!(v, format!("png,{W},{H},rgba"), "{v}");
    let px = rgba_at(&t, &one, 0);
    let at = |x: usize, y: usize| &px[(y * W + x) * 4..(y * W + x) * 4 + 4];
    assert_eq!(at(10, 540)[3], 0, "画布背景透明");
    assert_eq!(at(160, 60), &[255, 128, 0, 255], "橙色块（PNG 无损，一级不差）");
    let white = (380..460).flat_map(|y| (60..260).map(move |x| (x, y))).filter(|&(x, y)| at(x, y) == [255, 255, 255, 255]).count();
    assert!(white > 300, "白字 {white} 个点");
    let left: Vec<_> = std::fs::read_dir(&d).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with('.')).collect();
    assert!(left.is_empty(), "{left:?}");
    let mut bad = ExportOptions::new(d.join("x.mp4"));
    bad.codec = Codec::Png;
    bad.container = Container::Mp4;
    assert!(matches!(export_project(&p, &d, &bad, &Reporter::silent()), Err(ExportError::Invalid(_))));
    let mut mov = ExportOptions::new(d.join("png.mov"));
    (mov.codec, mov.container, mov.audio) = (Codec::Png, Container::Mov, None);
    let f = export_project(&p, &d, &mov, &Reporter::silent()).unwrap();
    assert_eq!(probe(&t, &f, "stream=codec_name,pix_fmt,width,height"), format!("png,{W},{H},rgba"), "PNG 的 .mov：一帧一张带透明的 PNG");
    let px = rgba_at(&t, &f, 0);
    assert_eq!(px[(540 * W + 10) * 4 + 3], 0, "PNG 的 .mov 画布背景也透明");
    let _ = std::fs::remove_dir_all(&d);
}
