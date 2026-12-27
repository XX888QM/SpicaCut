
use std::path::{Path, PathBuf};
use std::process::Command;
use yunxin_core as core;
use yunxin_render::*;
use yunxin_render_text::FontLib;

fn ffmpeg(args: &[&str]) {
    let ok = Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).status().expect("要装 ffmpeg");
    assert!(ok.success(), "{args:?}");
}

fn dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(prepare).clone()
}

fn prepare() -> PathBuf {
    let d = std::env::temp_dir().join("yunxin-render-cutout");
    std::fs::create_dir_all(&d).unwrap();
    let tv = ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"];
    let src = d.join("person.mp4");
    if !src.exists() {
        let mut a = vec!["-f", "lavfi", "-i", "color=c=0x00C000:s=320x568:r=30", "-t", "1", "-vf", "drawbox=x=100:y=150:w=120:h=300:color=0xE02020:t=fill,scale=out_color_matrix=bt709:out_range=tv", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-qp", "10"];
        a.extend(tv);
        a.push(src.to_str().unwrap());
        ffmpeg(&a);
    }
    let matte = d.join("matte.mp4");
    if !matte.exists() {
        let box_ = format!("drawbox=x={}:y={}:w={}:h={}:color=white:t=fill,format=gray,scale=in_range=pc:out_range=tv,format=yuv420p", 100 * 192 / 320, 150 * 336 / 568, 120 * 192 / 320, 300 * 336 / 568);
        let mut a = vec!["-f", "lavfi", "-i", "color=c=black:s=192x336:r=30", "-t", "1", "-vf", &box_, "-c:v", "libx264", "-crf", "12"];
        a.extend(tv);
        a.push(matte.to_str().unwrap());
        ffmpeg(&a);
    }
    d
}

fn project(effects: &str, matte: bool) -> core::Project {
    let parts = if matte { r#","matte":[{"from":0,"to":1000000,"file":"matte.mp4"}]"# } else { "" };
    core::Project::from_json(&format!(
        r##"{{"version":1,"stage":{{"width":320,"height":568}},"tracks":[
 {{"id":"t1","kind":"video","main":true,"clips":[{{"id":"bg","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"solid","color":"#0000FF"}}}}]}},
 {{"id":"t2","kind":"video","clips":[{{"id":"p","start":0,"src_in":0,"src_out":1000000,"source":{{"type":"video","path":"person.mp4"}},
   "visual":{{"effects":{effects}}}{parts}}}]}}]}}"##
    ))
    .unwrap()
}

fn draw(p: &core::Project, d: &Path) -> Vec<u8> {
    let gpu = Gpu::new().unwrap();
    let mut r = ProjectRenderer::new(&gpu, FontLib::new());
    let mut src = FileSources::new(d);
    r.render_at(p, 500_000, (320, 568), &mut src).unwrap();
    r.compositor().read_rgba().unwrap()
}

fn px(rgba: &[u8], x: usize, y: usize) -> [u8; 3] {
    let i = (y * 320 + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

#[test]
fn background_goes_subject_stays() {
    let d = dir();
    let on = draw(&project(r#"[{"name":"cutout","params":{"softness":0.3}}]"#, true), &d);
    for (x, y) in [(20, 20), (300, 540), (60, 300), (260, 100)] {
        let c = px(&on, x, y);
        assert!(c[2] > 230 && c[1] < 20 && c[0] < 20, "({x},{y}) 该露出蓝底：{c:?}");
    }
    for (x, y) in [(160, 300), (115, 170), (205, 430)] {
        let c = px(&on, x, y);
        assert!(c[0] > 190 && c[1] < 60 && c[2] < 60, "({x},{y}) 该是人：{c:?}");
    }
    let edge = px(&on, 100, 300);
    assert!(edge[1] < 60, "边上不该发绿：{edge:?}");
    for p in [project("[]", true), project(r#"[{"name":"cutout"}]"#, false)] {
        let c = px(&draw(&p, &d), 20, 20);
        assert!(c[1] > 150 && c[2] < 40, "没抠的应该还是绿底：{c:?}");
    }
    let _ = harness::write_png(&d.join("cutout.png"), 320, 568, &on);
}

#[test]
fn chroma_without_matte_and_edge_controls_change_pixels() {
    let d = dir();
    let chroma = draw(&project(r#"[{"name":"cutout","params":{"mode":3,"color_rgb":49152}}]"#, false), &d);
    assert!(px(&chroma, 20, 20)[2] > 230, "{:?}", px(&chroma, 20, 20));
    assert!(px(&chroma, 160, 300)[0] > 190);
    let red = draw(&project(r#"[{"name":"cutout","params":{"mode":3,"color_rgb":14688288}}]"#, false), &d);
    assert!(px(&red, 20, 20)[1] > 150);
    assert!(px(&red, 160, 300)[2] > 230);
    let edge = |shrink: f32, despill: f32| {
        let fx = format!(r#"[{{"name":"cutout","params":{{"softness":0.7,"shrink":{shrink},"despill":{despill}}}}}]"#);
        draw(&project(&fx, true), &d)
    };
    let smaller = edge(1., 0.);
    let larger = edge(-1., 0.);
    assert!(px(&smaller, 101, 300)[2] > 210 && px(&larger, 101, 300)[2] < 40);
    let dirty = edge(0., 0.);
    let clean = edge(0., 1.);
    assert!((95..105).any(|x| px(&dirty, x, 300)[1] > px(&clean, x, 300)[1].saturating_add(15)), "{:?}", (95..105).map(|x| (px(&dirty,x,300),px(&clean,x,300))).collect::<Vec<_>>());
}
