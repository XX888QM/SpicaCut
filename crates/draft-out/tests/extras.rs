
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_core::{Editor, Fps, Op, Project, Reporter};
use yunxin_draft_out::{export_jianying_with, Extras, MEDIA};

const W: u32 = 320;
const H: u32 = 568;

fn scratch() -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-draft-out-x-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("proj/media")).unwrap();
    std::fs::create_dir_all(d.join("lib/music")).unwrap();
    d
}

fn ffmpeg(args: &[&str], out: &Path) {
    let ok = Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(out).status().unwrap();
    assert!(ok.success());
}

fn probe(f: &Path, what: &str) -> String {
    let o = Command::new("ffprobe").args(["-v", "error", "-count_packets", "-select_streams", "v:0", "-show_entries", what, "-of", "csv=p=0"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn hz(f: &Path) -> f64 {
    let o = Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-i"]).arg(f).args(["-f", "f32le", "-ac", "1", "-ar", "48000", "-"]).output().unwrap();
    let x: Vec<f32> = o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    x.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count() as f64 / (x.len() as f64 / 48000.0) / 2.0
}

fn project(root: &Path) -> Project {
    ffmpeg(&["-f", "lavfi", "-i", &format!("testsrc2=size={W}x{H}:rate=30"), "-f", "lavfi", "-i", "sine=f=300:r=48000", "-t", "2", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"], &root.join("proj/media/门头.mp4"));
    ffmpeg(&["-f", "lavfi", "-i", "sine=f=600:r=48000:d=2", "-ac", "2"], &root.join("lib/music/song.wav"));
    let first = Project::from_json(&format!(
        r##"{{"version":1,"name":"带进剪映","stage":{{"width":{W},"height":{H},"fps":{{"num":30,"den":1}}}},"tracks":[
        {{"id":"t1","kind":"video","main":true,"clips":[{{"id":"a","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"video","path":"media/门头.mp4","duration":2000000}}}}]}},
        {{"id":"t2","kind":"video","clips":[{{"id":"s","start":400000,"src_in":0,"src_out":1000000,"source":{{"type":"solid","color":"#ff8000"}},"visual":{{"transform":{{"scale_x":0.5,"scale_y":0.5}}}}}}]}},
        {{"id":"t3","kind":"sticker","clips":[{{"id":"h","start":1000000,"src_in":0,"src_out":800000,"source":{{"type":"sticker","name":"heart"}},"visual":{{"transform":{{"y":150,"scale_x":0.5,"scale_y":0.5}}}}}}]}},
        {{"id":"t4","kind":"text","clips":[{{"id":"x","start":200000,"src_in":0,"src_out":1000000,"source":{{"type":"text","text":"云鑫","word_art":"gold","style":{{"size":90}}}},"visual":{{"transform":{{"y":-150}}}}}}]}},
        {{"id":"t6","kind":"caption","caption_style":{{"highlight":"#ffdc00"}},"clips":[{{"id":"q","start":0,"src_in":0,"src_out":1500000,"source":{{"type":"cue","text":"大家好"}}}}]}},
        {{"id":"t7","kind":"audio","clips":[{{"id":"m","start":0,"src_in":0,"src_out":2000000,"source":{{"type":"audio","path":"{}"}}}}]}}]}}"##,
        root.join("lib/music/song.wav").display()
    ))
    .unwrap_or_else(|e| panic!("{}", e.message));
    let mut ed = Editor::new(first);
    let ops: Vec<Op> = serde_json::from_value(serde_json::json!([{"op": "add_timeline", "name": "竖版"}])).unwrap();
    ed.apply(&ops, "第二条").unwrap();
    let main = ed.project.tracks.iter().find(|t| t.main).unwrap().id.0.clone();
    let ops: Vec<Op> = serde_json::from_value(serde_json::json!([{"op": "add_clip", "track": main, "clip": {"id": "z", "start": 0, "src_in": 0, "src_out": 1000000, "source": {"type": "solid", "color": "#0050ff"}}}])).unwrap();
    ed.apply(&ops, "放纯色").unwrap();
    ed.project
}

fn read(f: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap()
}

fn segment_of<'a>(info: &'a Value, file: &Path) -> &'a Value {
    let id = info["materials"]["videos"].as_array().unwrap().iter().find(|v| Path::new(v["path"].as_str().unwrap()) == file).unwrap_or_else(|| panic!("草稿里没有 {}", file.display()))["id"].as_str().unwrap();
    info["tracks"].as_array().unwrap().iter().flat_map(|t| t["segments"].as_array().unwrap()).find(|s| s["material_id"] == id).unwrap()
}

fn track_of<'a>(info: &'a Value, seg: &Value) -> &'a Value {
    info["tracks"].as_array().unwrap().iter().find(|t| t["segments"].as_array().unwrap().iter().any(|s| s["id"] == seg["id"])).unwrap()
}

#[test]
fn layers_media_stems_and_timelines_go_into_the_draft() {
    if yunxin_media::Tools::locate(None).is_err() {
        return;
    }
    let root = scratch();
    let p = project(&root);
    let out = root.join("剪映草稿").join("带进剪映");
    let all = Extras { render: true, collect: true, stems: true, timelines: true, fps: Some(Fps::new(25, 1)), font_dirs: Vec::new(), masks_ok: false };
    let r = match export_jianying_with(&p, &root.join("proj"), &out, None, &all, &Reporter::silent()) {
        Ok(r) => r,
        Err(e) if e.message.contains("显卡") => return,
        Err(e) => panic!("{}", e.message),
    };
    println!("变了样的：{:#?}\n带不过去的：{:#?}", r.changed, r.left_out);
    let media = out.join(MEDIA);
    let proj = read(&out.join("Timelines/project.json"));
    let names: Vec<&str> = proj["timelines"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 2, "{proj}");
    assert!(names.contains(&"竖版"));
    assert!(out.join("timeline_layout.json").is_file());
    let first_id = proj["main_timeline_id"].as_str().unwrap();
    let info = read(&out.join("draft_info.json"));
    assert_eq!(info["id"], first_id, "草稿自己的就是第一条");
    assert_eq!(info, read(&out.join("Timelines").join(first_id).join("draft_info.json")));
    assert_eq!(info["fps"], 25, "帧率照选的");
    let other = proj["timelines"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap()).find(|id| *id != first_id).unwrap();
    let second = read(&out.join("Timelines").join(other).join("draft_info.json"));
    let meta = read(&out.join("draft_meta_info.json"));
    let lib: Vec<&str> = meta["draft_materials"][0]["value"].as_array().unwrap().iter().map(|v| v["file_Path"].as_str().unwrap()).collect();
    assert!(lib.iter().any(|f| f.contains("透明 2-z.mov")), "素材库合在一起：{lib:?}");

    for (id, start, len) in [("s", 400_000, 1_000_000), ("h", 1_000_000, 800_000), ("x", 200_000, 1_000_000), ("q", 0, 1_500_000)] {
        let file = media.join(format!("透明 1-{id}.mov"));
        assert!(file.is_file(), "没画 {id}");
        let facts = probe(&file, "stream=codec_name,pix_fmt,width,height,r_frame_rate,nb_read_packets");
        assert_eq!(facts, format!("png,{W},{H},rgba,25/1,{}", (len * 25 + 500_000) / 1_000_000), "{id}：{facts}");
        let seg = segment_of(&info, &file);
        assert_eq!((seg["target_timerange"]["start"].as_i64(), seg["target_timerange"]["duration"].as_i64()), (Some(start), Some(len)), "{id}");
        assert_eq!(track_of(&info, seg)["type"], "video");
    }
    let o = Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-i"]).arg(media.join("透明 1-s.mov")).args(["-vf", "select=eq(n\\,5)", "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"]).output().unwrap();
    let at = |x: u32, y: u32| o.stdout[((y * W + x) * 4) as usize..((y * W + x) * 4 + 4) as usize].to_vec();
    assert_eq!(at(W / 2, H / 2), [255, 128, 0, 255], "纯色块正中");
    assert_eq!(at(4, 4)[3], 0, "角上透明");
    let tracks = info["tracks"].as_array().unwrap();
    let subs = tracks.iter().find(|t| t["type"] == "text" && t["segments"].as_array().unwrap().iter().any(|s| info["materials"]["texts"].as_array().unwrap().iter().any(|m| m["id"] == s["material_id"] && m["type"] == "subtitle"))).expect("字幕轨还在");
    assert_eq!(subs["attribute"], 1, "原来的字幕轨关着");
    assert!(!tracks.iter().any(|t| t["type"] == "text" && t["segments"].as_array().unwrap().iter().any(|s| info["materials"]["texts"].as_array().unwrap().iter().any(|m| m["id"] == s["material_id"] && m["type"] == "text"))), "花字那段不再是剪映的文字（画成了视频）");
    assert!(r.changed.iter().any(|l| l.contains("纯色块：画成了带透明的视频带过去")), "{:?}", r.changed);
    assert!(!r.left_out.iter().any(|l| l.contains("花字") || l.contains("逐字高亮") || l.contains("贴纸") || l.contains("纯色")), "画过去的不算带不过去：{:?}", r.left_out);

    for kind in ["videos", "audios"] {
        for m in info["materials"][kind].as_array().unwrap() {
            let f = PathBuf::from(m["path"].as_str().unwrap());
            assert!(f.starts_with(&media) && f.is_file(), "{kind} 指着 {}", f.display());
        }
    }
    assert!(media.join("门头.mp4").is_file());
    let audio: Vec<&Value> = tracks.iter().filter(|t| t["type"] == "audio").collect();
    let stems: Vec<&str> = audio.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(stems, ["原片声", "配乐"]);
    for (name, want) in [("原片声", 300.0), ("配乐", 600.0)] {
        let f = media.join(format!("1 {name}.wav"));
        let got = hz(&f);
        assert!((got - want).abs() < 30.0, "{name}：{got:.0} Hz");
    }
    let video = segment_of(&info, &media.join("门头.mp4"));
    assert_eq!(video["volume"], 0, "视频自己的声音在原片声那轨里，这里关掉");
    assert!(second["tracks"].as_array().unwrap().iter().any(|t| t["type"] == "video"));
    let left: Vec<String> = std::fs::read_dir(out.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(left, ["带进剪映"]);
    assert!(std::fs::read_dir(&media).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(".SpicaCut正在导")));

    let stop = Reporter::silent();
    stop.cancel();
    let out2 = root.join("剪映草稿").join("停了");
    let e = export_jianying_with(&p, &root.join("proj"), &out2, None, &all, &stop).unwrap_err();
    assert_eq!(e.code, yunxin_core::ErrorCode::Cancelled, "{}", e.message);
    let left: Vec<String> = std::fs::read_dir(out.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(left, ["带进剪映"], "停了不留半截");
    let _ = std::fs::remove_dir_all(&root);
}
