
use serde_json::json;
use std::io::Read;
use std::path::{Path, PathBuf};
use yunxin_core::{Clip, Id, Op, Reporter, Source, TrackKind};
use yunxin_engine::{Config, Session};

fn fresh(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-slides-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn solid(path: &Path, rgb: [u8; 3]) {
    let px: Vec<u8> = (0..64 * 36).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect();
    yunxin_render::harness::write_png(path, 64, 36, &px).unwrap();
}

fn film(name: &str) -> (Session, PathBuf) {
    let d = fresh(name);
    let mut s = Session::create(&d.join("草稿"), "画面", Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap();
    for (f, c) in [("红.png", [255, 0, 0]), ("绿.png", [0, 255, 0]), ("蓝.png", [0, 0, 255]), ("白.png", [255, 255, 255])] {
        solid(&d.join("草稿/assets").join(f), c);
    }
    let main = s.project().tracks[0].id.clone();
    let img = |f: &str, start: i64, len: i64| Clip::new(Id::default(), Source::Image { path: format!("assets/{f}") }, start, 0, len);
    let mut ops: Vec<Op> = ["红.png", "绿.png", "蓝.png"].iter().enumerate().map(|(i, f)| Op::AddClip { track: main.clone(), clip: img(f, i as i64 * 2_000_000, 2_000_000) }).collect();
    ops.push(Op::AddTrack { kind: TrackKind::Video, at: None, name: String::new(), id: Some(Id::from("t9")) });
    ops.push(Op::AddClip { track: Id::from("t9"), clip: img("白.png", 200_000, 500_000) });
    s.apply(&ops, "样片").unwrap();
    (s, d)
}

fn rgb_at(img: &(u32, u32, Vec<u8>), x: u32, y: u32) -> [i32; 3] {
    let k = ((y * img.0 + x) * 4) as usize;
    [img.2[k] as i32, img.2[k + 1] as i32, img.2[k + 2] as i32]
}

fn near(a: [i32; 3], b: [i32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 24)
}

fn reference_parts(n: usize) -> Vec<String> {
    let mut v: Vec<String> = [
        "[Content_Types].xml",
        "_rels/.rels",
        "docProps/core.xml",
        "docProps/app.xml",
        "ppt/presentation.xml",
        "ppt/_rels/presentation.xml.rels",
        "ppt/presProps.xml",
        "ppt/viewProps.xml",
        "ppt/tableStyles.xml",
        "ppt/theme/theme1.xml",
        "ppt/theme/theme2.xml",
        "ppt/slideMasters/slideMaster1.xml",
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        "ppt/slideLayouts/slideLayout1.xml",
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        "ppt/notesMasters/notesMaster1.xml",
        "ppt/notesMasters/_rels/notesMaster1.xml.rels",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for k in 1..=n {
        v.extend([format!("ppt/slides/slide{k}.xml"), format!("ppt/slides/_rels/slide{k}.xml.rels"), format!("ppt/media/image{k}.jpeg"), format!("ppt/notesSlides/notesSlide{k}.xml"), format!("ppt/notesSlides/_rels/notesSlide{k}.xml.rels")]);
    }
    v
}

#[test]
fn ppt_零件跟现版一字不差() {
    let want: Vec<(String, String)> = serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/pptx-现版零件.json")).unwrap()).unwrap();
    let jpeg = vec![0xff, 0xd8, 0xff, 0xd9];
    let pages = vec![(jpeg.clone(), 1920, 1080, "scene-a".to_string()), (jpeg, 1920, 1080, String::new())];
    let got: Vec<(String, String)> = yunxin_engine::slides::pptx_parts(&pages, "Deck")
        .into_iter()
        .map(|(n, b)| {
            let text = if n.ends_with(".jpeg") { format!("<{} bytes>", b.len()) } else { String::from_utf8(b).unwrap() };
            let text = text.split("W3CDTF\">").enumerate().map(|(i, s)| if i == 0 { s.to_string() } else { format!("TIME{}", &s[s.find('<').unwrap()..]) }).collect::<Vec<_>>().join("W3CDTF\">");
            (n, text)
        })
        .collect();
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(&want) {
        assert_eq!(g, w, "{} 跟现版不一样", w.0);
    }
}

#[test]
fn ppt_pdf_导出再导回来_页数画面对得上() {
    let (mut s, d) = film("round");
    let r = Reporter::silent();
    let got = s.run("yunxin.export-slides", &json!({ "format": "pptx" }), &r).unwrap();
    assert_eq!(got.data["pages"], 3, "{got:?}");
    assert_eq!(got.data["labels"], json!(["红", "绿", "蓝"]));
    assert_eq!(got.data["times"], json!([1.0, 3.0, 5.0]));
    assert_eq!((got.data["width"].as_u64(), got.data["height"].as_u64()), (Some(1080), Some(1920)));
    let pptx = PathBuf::from(got.data["file"].as_str().unwrap());
    assert_eq!(pptx, d.join("草稿/导出/画面.pptx"));
    let mut z = zip::ZipArchive::new(std::fs::File::open(&pptx).unwrap()).unwrap();
    let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().to_string()).collect();
    assert_eq!(names, reference_parts(3));
    let mut media = Vec::new();
    for n in &names {
        let mut b = Vec::new();
        z.by_name(n).unwrap().read_to_end(&mut b).unwrap();
        if n.ends_with(".jpeg") {
            media.push(b);
        } else {
            let text = String::from_utf8(b).unwrap();
            roxmltree::Document::parse(&text).unwrap_or_else(|e| panic!("{n} 不是好的 XML：{e}"));
            if n == "ppt/notesSlides/notesSlide2.xml" {
                assert!(text.contains("<a:t>绿</a:t>"), "备注里写片段名");
            }
            if n == "ppt/presentation.xml" {
                assert!(text.contains(r#"<p:sldSz cx="6858000" cy="12192000"/>"#), "竖的页：{text}");
            }
        }
    }
    let again = s.run("yunxin.export-slides", &json!({ "format": "pptx" }), &r).unwrap();
    assert_eq!(PathBuf::from(again.data["file"].as_str().unwrap()), d.join("草稿/导出/画面 2.pptx"));

    let back = s.docs_import(&pptx, None, 1_000_000, &r).unwrap();
    let files: Vec<PathBuf> = back.data["files"].as_array().unwrap().iter().map(|f| PathBuf::from(f.as_str().unwrap())).collect();
    assert_eq!(files.len(), 3);
    for (f, m) in files.iter().zip(&media) {
        assert_eq!(&std::fs::read(f).unwrap(), m);
    }
    let jpgs: Vec<_> = files.iter().map(|f| yunxin_render::harness::read_image_any(f).unwrap()).collect();
    for (img, c) in jpgs.iter().zip([[255, 0, 0], [0, 255, 0], [0, 0, 255]]) {
        assert!(near(rgb_at(img, 540, 960), c), "{:?} 不是 {c:?}", rgb_at(img, 540, 960));
    }

    let pdf = s.run("yunxin.export-slides", &json!({ "format": "pdf" }), &r).unwrap();
    let pdf = PathBuf::from(pdf.data["file"].as_str().unwrap());
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
    let back = s.docs_import(&pdf, None, 1_000_000, &r).unwrap();
    let pages: Vec<_> = back.data["files"].as_array().unwrap().iter().map(|f| yunxin_render::harness::read_png(Path::new(f.as_str().unwrap())).unwrap()).collect();
    assert_eq!(pages.len(), 3);
    for (p, j) in pages.iter().zip(&jpgs) {
        assert_eq!((p.0, p.1), (1080, 1920));
        let diff: u64 = p.2.iter().zip(&j.2).map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs() as u64).sum();
        let mean = diff as f64 / p.2.len() as f64;
        assert!(mean < 3.0, "PDF 导回来的跟导出的图差太多：平均 {mean}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn 图片文件夹_zip_挑时刻_停了不留半截() {
    let (s, d) = film("files");
    let r = Reporter::silent();
    let got = s.export_slides(yunxin_engine::slides::Format::Png, None, None, None, &r).unwrap();
    let dir = PathBuf::from(got.data["file"].as_str().unwrap());
    assert_eq!(dir, d.join("草稿/导出/画面 画面"));
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["01 红.png", "02 绿.png", "03 蓝.png"]);
    let first = yunxin_render::harness::read_png(&dir.join("01 红.png")).unwrap();
    assert_eq!((first.0, first.1), (1080, 1920));
    assert!(near(rgb_at(&first, 540, 960), [255, 0, 0]));
    let out = d.join("别处");
    std::fs::create_dir_all(&out).unwrap();
    let got = s.export_slides(yunxin_engine::slides::Format::Zip, Some(&out), Some(360), Some(&[0.5, 4.5]), &r).unwrap();
    assert_eq!(got.data["labels"], json!(["白", "蓝"]), "0.5 秒时开头最晚的是叠着的白图");
    let zip = PathBuf::from(got.data["file"].as_str().unwrap());
    assert_eq!(zip, out.join("画面 画面.zip"));
    let mut z = zip::ZipArchive::new(std::fs::File::open(&zip).unwrap()).unwrap();
    assert_eq!(z.len(), 2);
    let mut b = Vec::new();
    z.by_name("01 白.png").unwrap().read_to_end(&mut b).unwrap();
    std::fs::write(d.join("x.png"), &b).unwrap();
    assert_eq!(yunxin_render::harness::read_png(&d.join("x.png")).unwrap().0, 360);
    let foreign = out.join(".画面.pdf.part");
    std::fs::create_dir(&foreign).unwrap();
    std::fs::write(foreign.join("用户文件"), b"keep").unwrap();
    std::fs::write(out.join(".画面.pdf.tmp"), b"keep").unwrap();
    let stop = Reporter::silent();
    stop.cancel();
    let e = s.export_slides(yunxin_engine::slides::Format::Pdf, Some(&out), None, None, &stop).unwrap_err();
    assert_eq!(e.code, yunxin_core::ErrorCode::Cancelled);
    assert_eq!(std::fs::read(foreign.join("用户文件")).unwrap(), b"keep");
    assert_eq!(std::fs::read(out.join(".画面.pdf.tmp")).unwrap(), b"keep");
    std::fs::remove_dir_all(foreign).unwrap();
    std::fs::remove_file(out.join(".画面.pdf.tmp")).unwrap();
    let left: Vec<String> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(left, ["画面 画面.zip"], "留下了半截：{left:?}");
    let mut s = s;
    assert!(s.run("yunxin.export-slides", &json!({ "format": "gif" }), &r).unwrap_err().message.contains("format"));
    std::fs::remove_dir_all(&d).unwrap();
}
