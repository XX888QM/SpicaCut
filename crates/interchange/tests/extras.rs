
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use yunxin_core::{Project, Reporter};
use yunxin_interchange::{export_with, free_path, media_dir, Extras, Format, MANIFEST};

const W: usize = 320;
const H: usize = 568;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-interchange-x-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn ffmpeg(args: &[&str], out: &Path) {
    let ok = Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(out).status().unwrap();
    assert!(ok.success());
}

fn probe(f: &Path, what: &str) -> String {
    let o = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", what, "-of", "csv=p=0"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn frames(f: &Path) -> i64 {
    let o = Command::new("ffprobe").args(["-v", "error", "-count_packets", "-select_streams", "v:0", "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse().unwrap()
}

fn rgba_at(f: &Path, n: i64) -> Vec<u8> {
    let o = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(f)
        .args(["-vf", &format!("select=eq(n\\,{n})"), "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert_eq!(o.stdout.len(), W * H * 4, "{}", f.display());
    o.stdout
}

fn project(dir: &Path) -> Project {
    std::fs::create_dir_all(dir.join("media")).unwrap();
    ffmpeg(&["-f", "lavfi", "-i", &format!("testsrc2=size={W}x{H}:rate=30"), "-f", "lavfi", "-i", "sine=f=440:r=48000", "-t", "2", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"], &dir.join("media/门头 a.mp4"));
    Project::from_json(&format!(
        r##"{{"version":1,"name":"带过去","stage":{{"width":{W},"height":{H},"fps":{{"num":30,"den":1}}}},"tracks":[
        {{"id":"t1","kind":"video","main":true,"clips":[{{"id":"a","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"video","path":"media/门头 a.mp4","duration":2000000}},
          "face_mask":{{"from":0,"fps":30.0,"cell":0.05,"frames":[],"ok":true,"faces":true}}}}]}},
        {{"id":"t2","kind":"video","clips":[{{"id":"s","start":500000,"src_in":0,"src_out":1000000,"source":{{"type":"solid","color":"#ff8000"}},
          "visual":{{"transform":{{"scale_x":0.5,"scale_y":0.5}}}},"keyframes":{{"opacity":[{{"at":0,"value":0}},{{"at":1000000,"value":1}}]}}}}]}},
        {{"id":"t3","kind":"sticker","clips":[{{"id":"h","start":1000000,"src_in":0,"src_out":1000000,"source":{{"type":"sticker","name":"heart"}},
          "visual":{{"transform":{{"y":150,"scale_x":0.5,"scale_y":0.5}}}}}}]}},
        {{"id":"t4","kind":"text","clips":[{{"id":"x","start":200000,"src_in":0,"src_out":1000000,"source":{{"type":"text","text":"云鑫","style":{{"size":90}}}},"visual":{{"transform":{{"y":-150}}}}}}]}},
        {{"id":"t5","kind":"effect","clips":[{{"id":"fx","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"effect","name":"snow"}}}}]}},
        {{"id":"t6","kind":"caption","clips":[{{"id":"q","start":0,"src_in":0,"src_out":1500000,"source":{{"type":"cue","text":"大家好"}}}}]}}]}}"##
    ))
    .unwrap_or_else(|e| panic!("{}", e.message))
}

const SPANS: [(&str, i64, i64); 4] = [("s", 15, 45), ("h", 30, 60), ("x", 6, 36), ("fx", 0, 30)];

fn url_path(u: &str) -> PathBuf {
    let u = u.strip_prefix("file://localhost").or_else(|| u.strip_prefix("file://")).unwrap();
    let b = u.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(&u[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    PathBuf::from(String::from_utf8(out).unwrap())
}

fn referenced(format: Format, file: &Path) -> Vec<PathBuf> {
    let doc = std::fs::read_to_string(file).unwrap();
    match format {
        Format::Otio => {
            let v: Value = serde_json::from_str(&doc).unwrap();
            let mut out = Vec::new();
            fn walk(v: &Value, out: &mut Vec<String>) {
                match v {
                    Value::Object(m) => {
                        if let Some(Value::String(u)) = m.get("target_url") {
                            out.push(u.clone());
                        }
                        m.values().for_each(|x| walk(x, out));
                    }
                    Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                    _ => {}
                }
            }
            walk(&v, &mut out);
            out.into_iter().map(|u| if Path::new(&u).is_absolute() { PathBuf::from(u) } else { file.parent().unwrap().join(u) }).collect()
        }
        _ => {
            let d = roxmltree::Document::parse_with_options(&doc, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).unwrap();
            d.descendants()
                .filter_map(|n| if n.has_tag_name("pathurl") { n.text().map(String::from) } else { n.attribute("src").filter(|_| n.has_tag_name("media-rep")).map(String::from) })
                .map(|u| url_path(&u))
                .collect()
        }
    }
}

fn xml_clips_of(doc: &str, file: &Path) -> Vec<(usize, i64, i64)> {
    let d = roxmltree::Document::parse_with_options(doc, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).unwrap();
    let id = d
        .descendants()
        .filter(|n| n.has_tag_name("file"))
        .find(|n| n.descendants().any(|c| c.has_tag_name("pathurl") && c.text().map(url_path).as_deref() == Some(file)))
        .and_then(|n| n.attribute("id"))
        .unwrap()
        .to_string();
    let video = d.descendants().find(|n| n.has_tag_name("video") && n.parent().is_some_and(|p| p.has_tag_name("media"))).unwrap();
    let mut out = Vec::new();
    for (ti, t) in video.children().filter(|n| n.has_tag_name("track")).enumerate() {
        for c in t.children().filter(|n| n.has_tag_name("clipitem")) {
            if c.children().any(|f| f.has_tag_name("file") && f.attribute("id") == Some(&id)) {
                let v = |tag: &str| c.children().find(|x| x.has_tag_name(tag)).and_then(|x| x.text()).unwrap().parse::<i64>().unwrap();
                out.push((ti, v("start"), v("end")));
            }
        }
    }
    out
}

fn both() -> Extras {
    Extras { render: true, collect: true, ..Default::default() }
}

fn snapshot(dir: &Path) -> Vec<(String, u64, std::time::SystemTime)> {
    let mut v: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap()).map(|e| (e.file_name().to_string_lossy().into_owned(), e.metadata().unwrap().len(), e.metadata().unwrap().modified().unwrap())).collect();
    v.sort();
    v
}

fn drawn(media: &Path, id: &str) -> PathBuf {
    let f = media.join(format!("透明 {id}.mov"));
    assert!(f.is_file(), "没画 {id}");
    f
}

#[test]
fn layers_that_do_not_carry_are_drawn_and_media_is_collected() {
    let root = scratch("both");
    let proj = root.join("草稿");
    let mut p = project(&proj);
    let folder = root.join("导出");
    let out = |format: Format| folder.join(format!("带过去.{}", format.ext()));
    let media = media_dir(&out(Format::Premiere));
    let mut sheet: Vec<u8> = Vec::new();
    let mut seen = None;
    for format in [Format::Premiere, Format::Fcpxml, Format::Otio] {
        if format == Format::Fcpxml {
            let x = p.tracks[3].clips.iter_mut().find(|c| c.id.as_str() == "x").unwrap();
            let yunxin_core::Source::Text(t) = &mut x.source else { panic!() };
            t.text = "星河租车".into();
        }
        let t0 = std::time::Instant::now();
        let r = export_with(format, &p, &proj, &out(format), None, &both(), &Reporter::silent()).unwrap_or_else(|e| panic!("{format:?}: {}", e.message));
        println!("{format:?}：{:.1} 秒；变了样的：{:?}；带不过去的：{:?}", t0.elapsed().as_secs_f64(), r.changed, r.left_out);
        assert_eq!(r.media.as_deref(), Some(media.as_path()));
        let changed = r.changed.join("\n");
        for what in ["纯色块：画成了带透明的视频带过去", "贴纸：画成了带透明的视频带过去", "文字（标题、花字）：画成了带透明的视频带过去", "画面特效（特效轨）：画成了带透明的视频带过去"] {
            assert!(changed.contains(what), "{format:?} 少了「{what}」：{changed}");
        }
        let lost = r.left_out.join("\n");
        assert!(lost.contains("人脸打码（那边没有打码，发出去之前一定要在那边重新打码）"), "{lost}");
        assert!(!lost.contains("纯色块") && !lost.contains("贴纸") && !lost.contains("文字") && !lost.contains("特效轨"), "{lost}");
        let copy_note = if format == Format::Premiere { "这次新拷 1 个，上次拷好、没变的直接用 0 个" } else { "这次新拷 0 个，上次拷好、没变的直接用 1 个" };
        assert!(changed.contains(copy_note) && changed.contains("在旁边的「带过去 素材」文件夹里"), "{format:?}：{changed}");
        if format != Format::Fcpxml {
            assert_eq!(r.subtitles.as_deref(), Some(folder.join("带过去.srt").as_path()), "OTIO 的字幕跟 XML 的一模一样，照用");
        }

        for (id, start, end) in SPANS {
            let f = drawn(&media, id);
            let v = probe(&f, "stream=codec_name,profile,pix_fmt,width,height");
            assert!(v.starts_with("prores,4444") && v.contains("yuva444p") && v.contains(&format!("{W},{H}")), "{format:?} {id}: {v}");
            assert_eq!(frames(&f), end - start, "{format:?} {id} 的帧数");
            if format == Format::Premiere {
                let doc = std::fs::read_to_string(out(format)).unwrap();
                let want_track = match id {
                    "s" => 1,
                    "h" => 2,
                    "x" => 3,
                    _ => 4,
                };
                assert_eq!(xml_clips_of(&doc, &f), vec![(want_track, start, end)], "{id}");
            }
        }
        for k in [0, 7, 15, 29] {
            let px = rgba_at(&drawn(&media, "s"), k);
            let a = px[((H / 2) * W + W / 2) * 4 + 3] as f64;
            let t = yunxin_core::Fps::new(30, 1).time_of(15 + k) - 500_000;
            let want = 255.0 * t as f64 / 1e6;
            assert!((a - want).abs() <= 4.0, "{format:?} 第 {k} 帧：透明度 {a}，该是 {want:.0}");
            assert_eq!(px[3], 0, "角上（纯色块外面）全透明");
        }
        let px = rgba_at(&drawn(&media, "x"), 15);
        let solid_px = px.chunks(4).filter(|c| c[3] >= 250 && c[0].min(c[1]).min(c[2]) >= 240).count();
        assert!(solid_px > 300 && px.chunks(4).filter(|c| c[3] == 0).count() > W * H * 3 / 4, "{format:?} 文字那段 {solid_px}");
        let copy = media.join("门头 a.mp4");
        let now = (std::fs::metadata(&copy).unwrap().modified().unwrap(), solid_px, std::fs::metadata(drawn(&media, "x")).unwrap().modified().unwrap());
        match (format, seen) {
            (Format::Premiere, _) => {
                for f in [rgba_at(&drawn(&media, "x"), 15), rgba_at(&drawn(&media, "h"), 15)] {
                    for (i, c) in f.chunks(4).enumerate() {
                        let (x, y) = (i % W, i / W);
                        let bg = if (x / 16 + y / 16) % 2 == 0 { 230.0 } else { 150.0 };
                        let a = c[3] as f64 / 255.0;
                        sheet.extend((0..3).map(|k| (c[k] as f64 * a + bg * (1.0 - a)).round() as u8));
                    }
                }
            }
            (Format::Fcpxml, Some((copied_at, text_px, drawn_at))) => {
                assert_eq!(now.0, copied_at, "素材没变：不再拷（改动时间不变）");
                assert!(now.2 > drawn_at && now.1 > text_px * 3 / 2, "标题改了：那段换成新画的（字多了，实心点 {text_px} → {}）", now.1);
            }
            _ => {}
        }
        seen = Some(now);

        let refs = referenced(format, &out(format));
        assert!(refs.len() >= 5, "{format:?} {refs:?}");
        for f in &refs {
            assert!(f.starts_with(&media) && f.is_file(), "{format:?} 指着 {}", f.display());
        }
    }
    let mut names: Vec<String> = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["带过去 素材", "带过去.fcpxml", "带过去.otio", "带过去.srt", "带过去.xml"]);
    assert!(media.join(MANIFEST).is_file());
    assert!(snapshot(&media).iter().all(|(n, ..)| !n.starts_with(".SpicaCut正在导")), "暂存的收拾干净了");
    let doc = std::fs::read_to_string(out(Format::Otio)).unwrap();
    assert!(doc.contains("\"target_url\": \"带过去 素材/门头 a.mp4\""), "OTIO 写相对路径");
    std::fs::rename(proj.join("media"), root.join("挪走了")).unwrap();
    for format in [Format::Premiere, Format::Fcpxml, Format::Otio] {
        for f in referenced(format, &out(format)) {
            assert!(f.is_file(), "{format:?} 挪走素材以后找不到 {}", f.display());
        }
    }
    let moved = root.join("搬走");
    std::fs::rename(&folder, &moved).unwrap();
    for f in referenced(Format::Otio, &moved.join("带过去.otio")) {
        assert!(f.is_file(), "搬走以后找不到 {}", f.display());
    }
    if let Some(shots) = std::env::var_os("YUNXIN_SHOTS") {
        std::fs::create_dir_all(&shots).unwrap();
        let mut row = Vec::with_capacity(sheet.len());
        let one = W * H * 3;
        for y in 0..H {
            for k in 0..2 {
                row.extend_from_slice(&sheet[k * one + y * W * 3..k * one + (y + 1) * W * 3]);
            }
        }
        let mut p = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{}x{H}", W * 2), "-i", "-"])
            .arg(Path::new(&shots).join("interchange-overlay-sheet.png"))
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        p.stdin.take().unwrap().write_all(&row).unwrap();
        assert!(p.wait().unwrap().success());
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn never_overwrites_foreign_files_and_leaves_nothing_when_stopped() {
    let root = scratch("guard");
    let proj = root.join("草稿");
    let p = project(&proj);
    let out = root.join("片.xml");
    std::fs::create_dir_all(media_dir(&out)).unwrap();
    std::fs::write(media_dir(&out).join("别人的.txt"), "别人的").unwrap();
    let e = export_with(Format::Premiere, &p, &proj, &out, None, &Extras { collect: true, ..Default::default() }, &Reporter::silent()).unwrap_err();
    assert!(e.message.contains("已经有了") && e.message.contains("不是SpicaCut放的"), "{}", e.message);
    assert!(!out.exists());
    assert_eq!(snapshot(&media_dir(&out)).len(), 1, "一个文件都没多");
    assert_eq!(free_path(&root, "片", Format::Premiere), root.join("片 (2).xml"), "别人的文件夹占着名字");
    let empty = root.join("空.xml");
    std::fs::create_dir_all(media_dir(&empty)).unwrap();
    export_with(Format::Premiere, &p, &proj, &empty, None, &Extras { collect: true, ..Default::default() }, &Reporter::silent()).unwrap();
    assert!(media_dir(&empty).join("门头 a.mp4").is_file());

    let first = root.join("店.xml");
    export_with(Format::Premiere, &p, &proj, &first, None, &both(), &Reporter::silent()).unwrap();
    let media = media_dir(&first);
    let before = snapshot(&media);
    let manifest = std::fs::read_to_string(media.join(MANIFEST)).unwrap();
    assert_eq!(free_path(&root, "店", Format::Fcpxml), root.join("店.fcpxml"), "我们的素材文件夹不占名字，接着用");

    ffmpeg(&["-f", "lavfi", "-i", "color=c=red:s=64x64", "-frames:v", "1"], &proj.join("media/logo.png"));
    let mut q = p.clone();
    let mut logo = q.tracks[1].clips[0].clone();
    (logo.id, logo.source, logo.start) = ("logo".into(), yunxin_core::Source::Image { path: "media/logo.png".into() }, 1_600_000);
    logo.keyframes.clear();
    q.tracks[1].clips.push(logo);
    let yunxin_core::Source::Text(t) = &mut q.tracks[3].clips[0].source else { panic!() };
    t.text = "改了".into();
    let stop = Reporter::silent();
    stop.cancel();
    let e = export_with(Format::Fcpxml, &q, &proj, &root.join("店.fcpxml"), None, &both(), &stop).unwrap_err();
    assert_eq!(e.code, yunxin_core::ErrorCode::Cancelled);
    assert!(!root.join("店.fcpxml").exists());
    assert_eq!(snapshot(&media), before, "停了：素材文件夹跟开始前一模一样，没多没少没换");
    assert_eq!(std::fs::read_to_string(media.join(MANIFEST)).unwrap(), manifest, "清单也没变");

    std::fs::write(media.join("logo.png"), "别人的图").unwrap();
    let before = snapshot(&media);
    let e = export_with(Format::Fcpxml, &q, &proj, &root.join("店.fcpxml"), None, &both(), &Reporter::silent()).unwrap_err();
    assert!(e.message.contains("「logo.png」") && e.message.contains("不盖"), "{}", e.message);
    assert_eq!(std::fs::read_to_string(media.join("logo.png")).unwrap(), "别人的图");
    assert_eq!(snapshot(&media), before);
    assert!(!root.join("店.fcpxml").exists());
    std::fs::copy(proj.join("media/logo.png"), media.join("logo.png")).unwrap();
    let r = export_with(Format::Fcpxml, &q, &proj, &root.join("店.fcpxml"), None, &both(), &Reporter::silent()).unwrap();
    assert!(r.changed.join("").contains("这次新拷 0 个，上次拷好、没变的直接用 2 个"), "{:?}", r.changed);
    assert!(!std::fs::read_to_string(media.join(MANIFEST)).unwrap().contains("logo.png"));

    let r = export_with(Format::Premiere, &p, &proj, &root.join("原样.xml"), None, &Extras::default(), &Reporter::silent()).unwrap();
    assert!(r.media.is_none() && !media_dir(&root.join("原样.xml")).exists());
    assert!(r.left_out.join("").contains("纯色块"), "不画时照旧报带不过去");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn multiple_sequences_share_media_with_unique_xml_ids_and_sidecars() {
    let root = scratch("sequences");
    let proj = root.join("草稿");
    let mut p = project(&proj);
    p.push_timeline("竖版 & 文字", p.clone()).unwrap();
    let options = Extras { collect: true, timelines: true, fps: Some(yunxin_core::Fps::new(30000, 1001)), ..Default::default() };
    let export = |format, name: &str| export_with(format, &p, &proj, &root.join(name), None, &options, &Reporter::silent());
    for (format, name) in [(Format::Premiere, "多条.xml"), (Format::Fcpxml, "多条.fcpxml")] {
        let report = export(format, name).unwrap();
        let doc = std::fs::read_to_string(&report.file).unwrap();
        let xml = roxmltree::Document::parse_with_options(&doc, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).unwrap();
        assert_eq!(xml.descendants().filter(|n| n.has_tag_name("sequence")).count(), 2);
        assert!(doc.contains("竖版 &amp; 文字"));
        let mut ids = std::collections::HashSet::new();
        for n in xml.descendants().filter(|n| n.attribute("id").is_some() && !(n.has_tag_name("file") && !n.has_children())) {
            assert!(ids.insert(n.attribute("id").unwrap()), "重复的 id：{n:?}");
        }
        for n in xml.descendants().filter_map(|n| n.attribute("ref").or_else(|| n.attribute("format"))) {
            assert!(ids.contains(n), "没有对应的资源：{n}");
        }
        if format == Format::Fcpxml {
            assert_eq!(xml.descendants().filter(|n| n.has_tag_name("project")).count(), 2);
            assert!(doc.contains("frameDuration=\"1001/30000s\""));
            assert_eq!(report.subtitles, None);
        } else {
            assert_eq!(xml.descendants().filter(|n| n.has_tag_name("project")).count(), 1);
            assert!(doc.contains("<ntsc>TRUE</ntsc>"));
            assert!(report.subtitles.unwrap().is_file());
            for (i, t) in p.timelines.iter().enumerate() {
                let file = root.join(format!("多条 - {} {}.srt", i + 1, t.name));
                assert!(std::fs::read_to_string(&file).unwrap().contains("大家好"));
            }
        }
        let media = report.media.unwrap();
        assert_eq!(snapshot(&media).len(), 2, "同一段素材两个时间线共用一份和一张清单");
        assert!(referenced(format, &report.file).iter().all(|f| f == &media.join("门头 a.mp4")));
    }
    assert!(export(Format::Otio, "不支持.otio").is_err());
    let conflict = root.join("冲突 - 2 竖版 & 文字.srt");
    std::fs::write(&conflict, "保留原字幕").unwrap();
    assert!(export(Format::Premiere, "冲突.xml").is_err());
    assert_eq!(std::fs::read_to_string(conflict).unwrap(), "保留原字幕");
    assert!(!root.join(format!("冲突 - 1 {}.srt", p.timelines[0].name)).exists());
    assert!(!root.join("冲突.xml").exists() && !root.join("冲突 素材").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn png_and_mixed_audio_are_real_files_at_the_selected_rate() {
    let root = scratch("png-stems");
    let proj = root.join("草稿");
    let mut p = project(&proj);
    p.tracks.truncate(2);
    let options = Extras { render: true, png: true, stems: true, fps: Some(yunxin_core::Fps::new(25, 1)), ..Default::default() };
    let report = export_with(Format::Otio, &p, &proj, &root.join("导出.otio"), None, &options, &Reporter::silent()).unwrap();
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(report.file).unwrap()).unwrap();
    assert_eq!(doc["metadata"]["yunxin"]["fps"].as_f64(), Some(25.0));
    let audio: Vec<_> = doc["tracks"]["children"].as_array().unwrap().iter().filter(|t| t["kind"] == "Audio").collect();
    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0]["name"], "原片声");
    assert_eq!(audio[0]["children"][0]["media_references"]["MAIN"]["target_url"], "导出 素材/原片声.wav");
    let media = report.media.unwrap();
    assert!(std::fs::metadata(media.join("原片声.wav")).unwrap().len() > 300_000);
    let video = media.join("透明 s.mov");
    assert_eq!(probe(&video, "stream=codec_name,pix_fmt,r_frame_rate"), "png,rgba,25/1");
    assert_eq!(frames(&video), 25);
    std::fs::remove_dir_all(root).unwrap();
}
