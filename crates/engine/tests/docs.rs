
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};
use yunxin_core::{Reporter, Source};
use yunxin_engine::{Config, Session};

fn fresh(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-docs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn session(name: &str) -> (Session, PathBuf) {
    let d = fresh(name);
    let s = Session::create(&d.join("草稿"), name, Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap();
    (s, d)
}

fn pdf(pages: &[(&str, &str, &str)]) -> Vec<u8> {
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + 2 * i)).collect();
    let mut objs: Vec<String> = vec!["<< /Type /Catalog /Pages 2 0 R >>".into(), format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len())];
    for (mb, extra, content) in pages {
        let n = objs.len() + 1;
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox {mb} {extra}/Contents {} 0 R >>", n + 1));
        objs.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offs = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offs.push(out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offs {
        out.extend(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

fn pdf3(path: &Path) {
    let p = pdf(&[
        ("[0 0 300 400]", "", "1 0 0 rg 50 50 200 300 re f"),
        ("[0 0 400 300]", "", "0 1 0 rg 50 50 300 200 re f"),
        ("[0 0 300 400]", "/Rotate 90 ", "0 0 1 rg 0 200 150 200 re f"),
    ]);
    std::fs::write(path, p).unwrap();
}

fn px(img: &(u32, u32, Vec<u8>), x: u32, y: u32) -> [u8; 3] {
    let k = ((y * img.0 + x) * 4) as usize;
    [img.2[k], img.2[k + 1], img.2[k + 2]]
}

#[test]
fn pdf_每页一张图_顺序大小方向对_再导不重画_排上主轨一步撤销() {
    let (mut s, d) = session("pdf");
    let src = d.join("讲稿.pdf");
    pdf3(&src);
    let r = Reporter::silent();
    let got = s.docs_import(&src, None, yunxin_engine::docs::PER_PAGE, &r).unwrap();
    let files: Vec<String> = got.data["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).collect();
    assert_eq!(files.len(), 3, "{got:?}");
    assert!(files[0].contains("/assets/文档/讲稿-") && files[0].ends_with("-1080/p001.png"), "{files:?}");
    assert!(s.project().tracks.iter().all(|t| t.clips.is_empty()), "没给 at 不上时间线");
    let img: Vec<_> = files.iter().map(|f| yunxin_render::harness::read_png(Path::new(f)).unwrap()).collect();
    let sizes: Vec<(u32, u32)> = img.iter().map(|i| (i.0, i.1)).collect();
    assert_eq!(sizes, [(1080, 1440), (1440, 1080), (1440, 1080)]);
    assert_eq!(px(&img[0], 540, 720), [255, 0, 0]);
    assert_eq!(px(&img[1], 720, 540), [0, 255, 0]);
    assert_eq!(px(&img[0], 5, 5), [255, 255, 255]);
    assert_eq!(px(&img[1], 1435, 1075), [255, 255, 255]);
    assert_eq!(px(&img[2], 1300, 100), [0, 0, 255]);
    assert_eq!(px(&img[2], 100, 1000), [255, 255, 255]);
    assert_eq!(px(&img[2], 100, 100), [255, 255, 255]);

    let before = std::fs::metadata(&files[0]).unwrap().modified().unwrap();
    let again = s.run("yunxin.docs-import", &json!({ "path": src.display().to_string(), "at": 0, "perPage": 2 }), &r).unwrap();
    assert_eq!(again.data["cached"], true);
    assert_eq!(std::fs::metadata(&files[0]).unwrap().modified().unwrap(), before);
    let main = &s.project().tracks[yunxin_core::main_index(s.project()).unwrap()];
    let laid: Vec<(i64, i64, String)> = main.clips.iter().map(|c| (c.start, c.end(), c.source.path().unwrap_or_default().to_string())).collect();
    assert_eq!(laid.len(), 3);
    for (i, (start, end, path)) in laid.iter().enumerate() {
        assert_eq!((*start, *end), (i as i64 * 2_000_000, (i as i64 + 1) * 2_000_000));
        assert!(path.ends_with(&format!("p00{}.png", i + 1)), "{path}");
        assert!(matches!(main.clips[i].source, Source::Image { .. }));
    }
    assert_eq!(again.data["clips"].as_array().unwrap().len(), 3);
    s.undo().unwrap();
    assert!(s.project().tracks.iter().all(|t| t.clips.is_empty()));
    s.run("yunxin.docs-import", &json!({ "path": src.display().to_string(), "at": 0 }), &r).unwrap();
    s.run("yunxin.docs-import", &json!({ "path": src.display().to_string(), "at": 3, "perPage": 1 }), &r).unwrap();
    let main = &s.project().tracks[yunxin_core::main_index(s.project()).unwrap()];
    let ends: Vec<i64> = main.clips.iter().map(|c| c.end()).collect();
    assert_eq!(ends, [3_000_000, 4_000_000, 5_000_000, 6_000_000, 9_000_000, 12_000_000]);
    let bad = s.run("yunxin.docs-import", &json!({ "path": src.display().to_string(), "perPage": 0.1 }), &r).unwrap_err();
    assert!(bad.message.contains("perPage"), "{bad:?}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn 真文字的_pdf_每页都有字() {
    let (mut s, d) = session("text");
    std::fs::create_dir_all(&d).unwrap();
    let txt = d.join("t.txt");
    std::fs::write(&txt, "page one 第一页\n\x0cpage two 第二页\n\x0cpage three 第三页\n").unwrap();
    if !Path::new("/usr/sbin/cupsfilter").exists() {
        return;
    }
    let out = std::process::Command::new("/usr/sbin/cupsfilter").args(["-m", "application/pdf"]).arg(&txt).stderr(std::process::Stdio::null()).output().unwrap();
    assert!(out.status.success() && out.stdout.starts_with(b"%PDF"), "cupsfilter 没出 PDF");
    let src = d.join("字.pdf");
    std::fs::write(&src, out.stdout).unwrap();
    let got = s.docs_import(&src, None, yunxin_engine::docs::PER_PAGE, &Reporter::silent()).unwrap();
    let files = got.data["files"].as_array().unwrap();
    assert_eq!(files.len(), 3);
    for f in files {
        let img = yunxin_render::harness::read_png(Path::new(f.as_str().unwrap())).unwrap();
        assert_eq!(img.0, 1080);
        let dark = img.2.chunks(4).filter(|p| p[0] < 100 && p[1] < 100 && p[2] < 100).count();
        assert!(dark > 200, "{f} 上没画出字（深色像素 {dark}）");
    }
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn 停了不留半截() {
    let (mut s, d) = session("stop");
    let src = d.join("a.pdf");
    pdf3(&src);
    let r = Reporter::silent();
    r.cancel();
    let e = s.docs_import(&src, Some(0), yunxin_engine::docs::PER_PAGE, &r).unwrap_err();
    assert_eq!(e.code, yunxin_core::ErrorCode::Cancelled);
    let left: Vec<_> = std::fs::read_dir(d.join("草稿/assets/文档")).unwrap().flatten().collect();
    assert!(left.is_empty(), "留下了 {:?}", left.iter().map(|e| e.file_name()).collect::<Vec<_>>());
    assert!(s.project().tracks.iter().all(|t| t.clips.is_empty()));
    std::fs::write(d.join("坏.pdf"), b"not a pdf").unwrap();
    assert!(s.docs_import(&d.join("坏.pdf"), None, 1, &Reporter::silent()).unwrap_err().message.contains("打不开"));
    std::fs::write(d.join("旧.ppt"), b"x").unwrap();
    assert!(s.docs_import(&d.join("旧.ppt"), None, 1, &Reporter::silent()).unwrap_err().message.contains("导出为 PDF"));
    std::fs::write(d.join("k.key"), b"x").unwrap();
    assert!(s.docs_import(&d.join("k.key"), None, 1, &Reporter::silent()).unwrap_err().message.contains("Keynote"));
    std::fs::remove_dir_all(&d).unwrap();
}

fn pptx(path: &Path, slides: &[(Option<&[u8]>, bool, bool)]) {
    const P: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let mut put = |name: &str, bytes: &[u8]| {
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(bytes).unwrap();
    };
    put("[Content_Types].xml", br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#);
    let n = slides.len();
    let ids: String = (0..n).map(|i| format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + i, 10 + i)).collect();
    put("ppt/presentation.xml", format!(r#"<?xml version="1.0"?><p:presentation {P}><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#).as_bytes());
    let rels: String = (0..n).map(|i| format!(r#"<Relationship Id="rId{}" Type="{REL}/slide" Target="slides/slide{}.xml"/>"#, 10 + i, n - i)).collect();
    put("ppt/_rels/presentation.xml.rels", format!(r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#).as_bytes());
    for (i, (img, text, hidden)) in slides.iter().enumerate() {
        let file = n - i;
        let pic = img.map_or(String::new(), |_| {
            r#"<p:pic><p:nvPicPr><p:cNvPr id="2" name="图"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:srcRect/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="12192000" cy="6858000"/></a:xfrm></p:spPr></p:pic>"#.to_string()
        });
        let title = r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="标题"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>"#.to_string() + if *text { "年度总结" } else { " " } + "</a:t></a:r></a:p></p:txBody></p:sp>";
        let show = if *hidden { r#" show="0""# } else { "" };
        put(&format!("ppt/slides/slide{file}.xml"), format!(r#"<?xml version="1.0"?><p:sld {P}{show}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{title}{pic}</p:spTree></p:cSld></p:sld>"#).as_bytes());
        put(&format!("ppt/slides/_rels/slide{file}.xml.rels"), format!(r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/slideLayout" Target="../slideLayouts/slideLayout1.xml"/><Relationship Id="rId2" Type="{REL}/image" Target="../media/image{file}.png"/></Relationships>"#).as_bytes());
        if let Some(b) = img {
            put(&format!("ppt/media/image{file}.png"), b);
        }
    }
    z.finish().unwrap();
}

fn png(dir: &Path, name: &str, rgb: [u8; 3]) -> Vec<u8> {
    let f = dir.join(name);
    let px: Vec<u8> = (0..64 * 36).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect();
    yunxin_render::harness::write_png(&f, 64, 36, &px).unwrap();
    std::fs::read(f).unwrap()
}

#[test]
fn pptx_图片型的每页一张_有字的整份不导() {
    let (mut s, d) = session("ppt");
    let (red, green, blue) = (png(&d, "r.png", [255, 0, 0]), png(&d, "g.png", [0, 255, 0]), png(&d, "b.png", [0, 0, 255]));
    let deck = d.join("图片.pptx");
    pptx(&deck, &[(Some(&red), false, false), (Some(&green), false, false), (Some(&blue), true, true), (Some(&blue), false, false)]);
    let got = s.run("yunxin.docs-import", &json!({ "path": deck.display().to_string(), "at": 0 }), &Reporter::silent()).unwrap();
    let files: Vec<&str> = got.data["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    assert_eq!(files.len(), 3, "隐藏的那页不要：{files:?}");
    assert_eq!(std::fs::read(files[0]).unwrap(), red, "页的顺序照目录");
    assert_eq!(std::fs::read(files[1]).unwrap(), green);
    assert_eq!(std::fs::read(files[2]).unwrap(), blue);
    let main = &s.project().tracks[yunxin_core::main_index(s.project()).unwrap()];
    assert_eq!(main.clips.len(), 3);
    assert_eq!(main.clips[2].end(), 9_000_000, "默认每页 3 秒");
    assert_eq!((s.project().stage.width, s.project().stage.height), (1920, 1080));

    let text = d.join("文字.pptx");
    pptx(&text, &[(Some(&red), false, false), (None, true, false), (Some(&green), true, false)]);
    let e = s.run("yunxin.docs-import", &json!({ "path": text.display().to_string() }), &Reporter::silent()).unwrap_err();
    assert!(e.message.contains("第 2、3") && e.message.contains("导出为 PDF"), "{}", e.message);
    std::fs::write(d.join("坏.pptx"), b"PK not really").unwrap();
    assert!(s.docs_import(&d.join("坏.pptx"), None, 1, &Reporter::silent()).unwrap_err().message.contains("打不开"));
    std::fs::remove_dir_all(&d).unwrap();
}


const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const RT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const GRP: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;
const TITLE: [i64; 4] = [838_200, 365_125, 10_515_600, 1_325_563];
const BODY: [i64; 4] = [838_200, 1_825_625, 5_181_600, 4_351_338];
const PIC: [i64; 4] = [6_400_800, 1_825_625, 4_953_000, 3_000_000];
const NOTE: [i64; 4] = [838_200, 6_000_000, 4_000_000, 500_000];
const ANIM: &str = r#"<p:timing><p:tnLst><p:par><p:cTn id="1" nodeType="tmRoot"><p:childTnLst><p:par><p:cTn id="2" presetClass="entr" presetID="10"/></p:par></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#;

fn xfrm([x, y, w, h]: [i64; 4]) -> String {
    format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm>"#)
}
fn sld(body: &str, tail: &str) -> String {
    format!(r#"<?xml version="1.0"?><p:sld {NS}><p:cSld><p:spTree>{GRP}{body}</p:spTree></p:cSld>{tail}</p:sld>"#)
}
fn sld_bg(idx: u32, body: &str) -> String {
    format!(r#"<?xml version="1.0"?><p:sld {NS}><p:cSld><p:bg><p:bgRef idx="{idx}"><a:schemeClr val="accent1"/></p:bgRef></p:bg><p:spTree>{GRP}{body}</p:spTree></p:cSld></p:sld>"#)
}
fn sp(ph: &str, at: Option<[i64; 4]>, paras: &str) -> String {
    format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="框"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>{}</p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{paras}</p:txBody></p:sp>"#, at.map_or(String::new(), xfrm))
}
fn pic(rid: &str, at: [i64; 4], crop: &str) -> String {
    format!(r#"<p:pic><p:nvPicPr><p:cNvPr id="4" name="图"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{rid}"/>{crop}<a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#, xfrm(at))
}
fn frame(kind: &str) -> String {
    format!(r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="7" name="{kind}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="838200" y="1825625"/><a:ext cx="10515600" cy="4351338"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/{kind}"/></a:graphic></p:graphicFrame>"#)
}

fn deck(path: &Path, slides: &[String], files: &[(&str, Vec<u8>)], rel3: &str) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let mut put = |name: &str, bytes: &[u8]| {
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(bytes).unwrap();
    };
    let rels = |items: &[(&str, &str, String)]| {
        let r: String = items.iter().map(|(id, ty, t)| format!(r#"<Relationship Id="{id}" Type="{RT}/{ty}" Target="{t}"/>"#)).collect();
        format!(r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{r}</Relationships>"#)
    };
    put("[Content_Types].xml", br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#);
    let ids: String = (0..slides.len()).map(|i| format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + i, 10 + i)).collect();
    put("ppt/presentation.xml", format!(r#"<?xml version="1.0"?><p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/><p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr></p:defaultTextStyle></p:presentation>"#).as_bytes());
    let mut prels = vec![("rId1".to_string(), "slideMaster", "slideMasters/slideMaster1.xml".to_string())];
    prels.extend((0..slides.len()).map(|i| (format!("rId{}", 10 + i), "slide", format!("slides/slide{}.xml", i + 1))));
    put("ppt/_rels/presentation.xml.rels", rels(&prels.iter().map(|(a, b, c)| (a.as_str(), *b, c.clone())).collect::<Vec<_>>()).as_bytes());
    let clr: String = [("dk1", "203864"), ("lt1", "FFFFFF"), ("dk2", "44546A"), ("lt2", "E7E6E6"), ("accent1", "C00000"), ("accent2", "ED7D31"), ("accent3", "A5A5A5"), ("accent4", "FFC000"), ("accent5", "5B9BD5"), ("accent6", "70AD47"), ("hlink", "0563C1"), ("folHlink", "954F72")].iter().map(|(k, v)| format!(r#"<a:{k}><a:srgbClr val="{v}"/></a:{k}>"#)).collect();
    let font = r#"<a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Hans" typeface="等线"/>"#;
    let ph = |m: &str| format!(r#"<a:schemeClr val="phClr">{m}</a:schemeClr>"#);
    let solid = format!("<a:solidFill>{}</a:solidFill>", ph(""));
    let grad = format!(r#"<a:gradFill><a:gsLst><a:gs pos="0">{}</a:gs><a:gs pos="100000">{}</a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill>"#, ph(r#"<a:tint val="40000"/>"#), ph(r#"<a:shade val="60000"/>"#));
    let fmt = format!(r#"<a:fmtScheme name="f"><a:fillStyleLst>{solid}{solid}{solid}</a:fillStyleLst><a:lnStyleLst/><a:effectStyleLst/><a:bgFillStyleLst>{solid}{grad}<a:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></a:bgFillStyleLst></a:fmtScheme>"#);
    put("ppt/theme/theme1.xml", format!(r#"<?xml version="1.0"?><a:theme {NS} name="t"><a:themeElements><a:clrScheme name="c">{clr}</a:clrScheme><a:fontScheme name="f"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme>{fmt}</a:themeElements></a:theme>"#).as_bytes());
    put("ppt/theme/_rels/theme1.xml.rels", rels(&[("rId1", "image", "../media/bgtheme.png".into())]).as_bytes());
    let ph = |id: u32, ph: &str, at: Option<[i64; 4]>, body: &str, text: &str| format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="占位"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>{}</p:spPr><p:txBody>{body}<a:lstStyle/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#, at.map_or(String::new(), xfrm));
    let bar = format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="4" name="底条"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></p:spPr></p:sp>"#, xfrm([0, 6_600_000, 12_192_000, 258_000]));
    let master_body = [838_200, 1_825_625, 10_515_600, 4_351_338];
    put("ppt/slideMasters/slideMaster1.xml", format!(
        r#"<?xml version="1.0"?><p:sldMaster {NS}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>{GRP}{}{}{bar}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="4400" b="1"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mj-lt"/><a:ea typeface="+mj-ea"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr marL="342900" indent="-342900"><a:spcBef><a:spcPts val="1000"/></a:spcBef><a:buFont typeface="Arial"/><a:buChar char="•"/><a:defRPr sz="2000"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/></a:defRPr></a:lvl1pPr></p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr sz="1800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>"#,
        ph(2, r#"<p:ph type="title"/>"#, Some(TITLE), r#"<a:bodyPr anchor="ctr"/>"#, "母版标题"),
        ph(3, r#"<p:ph type="body" idx="1"/>"#, Some(master_body), "<a:bodyPr/>", "母版正文"),
    ).as_bytes());
    put("ppt/slideMasters/_rels/slideMaster1.xml.rels", rels(&[("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml".into()), ("rId2", "theme", "../theme/theme1.xml".into())]).as_bytes());
    put("ppt/slideLayouts/slideLayout1.xml", format!(r#"<?xml version="1.0"?><p:sldLayout {NS}><p:cSld><p:spTree>{GRP}{}{}</p:spTree></p:cSld></p:sldLayout>"#, ph(2, r#"<p:ph type="title"/>"#, None, "<a:bodyPr/>", "版式标题"), ph(3, r#"<p:ph idx="1"/>"#, None, "<a:bodyPr/>", "版式正文")).as_bytes());
    put("ppt/slideLayouts/_rels/slideLayout1.xml.rels", rels(&[("rId1", "slideMaster", "../slideMasters/slideMaster1.xml".into())]).as_bytes());
    for (i, x) in slides.iter().enumerate() {
        put(&format!("ppt/slides/slide{}.xml", i + 1), x.as_bytes());
        put(&format!("ppt/slides/_rels/slide{}.xml.rels", i + 1), rels(&[("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml".into()), ("rId2", "image", "../media/pic.png".into()), ("rId3", "image", rel3.into()), ("rId4", "image", "../media/huge.png".into())]).as_bytes());
    }
    for (name, bytes) in files {
        put(name, bytes);
    }
    z.finish().unwrap();
}

fn on_page([x, y, w, h]: [i64; 4]) -> [u32; 4] {
    let k = 1920.0 / 12_192_000.0;
    [(x as f64 * k) as u32, (y as f64 * k) as u32, ((x + w) as f64 * k).ceil() as u32, ((y + h) as f64 * k).ceil() as u32]
}
fn near(p: [u8; 3], c: [u8; 3], tol: i32) -> bool {
    (0..3).map(|i| (p[i] as i32 - c[i] as i32).abs()).sum::<i32>() <= tol
}
fn ink(img: &(u32, u32, Vec<u8>), c: [u8; 3], [l, t, r, b]: [u32; 4]) -> (usize, [u32; 4], u32) {
    let (mut n, mut bb, mut rows) = (0, [u32::MAX, u32::MAX, 0, 0], Vec::new());
    for y in t..b.min(img.1) {
        let mut row = false;
        for x in l..r.min(img.0) {
            if near(px(img, x, y), c, 60) {
                n += 1;
                row = true;
                bb = [bb[0].min(x), bb[1].min(y), bb[2].max(x), bb[3].max(y)];
            }
        }
        rows.push(row);
    }
    let first = rows.iter().position(|r| *r).unwrap_or(0);
    let band = rows[first..].iter().take_while(|r| **r).count() as u32;
    (n, bb, band)
}

#[test]
fn pptx_有字的直接画_画不了的列出来() {
    let (mut s, d) = session("ppt-text");
    std::fs::create_dir_all(&d).unwrap();
    let raw: Vec<u8> = (0..36).flat_map(|_| (0..64).flat_map(|x| if x < 32 { [0, 0, 255, 255] } else { [0, 255, 0, 255] })).collect();
    yunxin_render::harness::write_png(&d.join("pic.png"), 64, 36, &raw).unwrap();
    let one = [
        sp(r#"<p:ph type="title"/>"#, None, r#"<a:p><a:r><a:rPr lang="zh-CN"/><a:t>年度总结</a:t></a:r></a:p>"#),
        sp(r#"<p:ph idx="1"/>"#, Some(BODY), "<a:p><a:r><a:t>第一季度增长</a:t></a:r></a:p><a:p><a:r><a:t>第二季度持平</a:t></a:r></a:p>"),
        pic("rId2", PIC, r#"<a:srcRect l="50000"/>"#),
        sp("", Some(NOTE), r#"<a:p><a:r><a:rPr sz="1400" b="1"><a:solidFill><a:srgbClr val="FF8000"/></a:solidFill></a:rPr><a:t>Q4 备注</a:t></a:r></a:p>"#),
    ]
    .concat();
    let two = [sp(r#"<p:ph type="title"/>"#, None, "<a:p><a:r><a:t>图表页</a:t></a:r></a:p>"), frame("chart")].concat();
    let src = d.join("汇报.pptx");
    deck(&src, &[sld(&one, ""), sld(&two, ANIM)], &[("ppt/media/pic.png", std::fs::read(d.join("pic.png")).unwrap())], "../media/pic.png");
    let got = s.run("yunxin.docs-import", &json!({ "path": src.display().to_string(), "at": 0 }), &Reporter::silent()).unwrap();
    let files: Vec<&str> = got.data["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    assert_eq!(files.len(), 2, "{got:?}");
    assert!(files[1].ends_with("p002.png"));
    assert_eq!(got.data["missing"], json!(["第 2 页的图表、动画（导进来是不动的）"]), "{got:?}");
    assert!(got.lines.iter().any(|l| l.contains("没带过来") && l.contains("图表")), "{:?}", got.lines);
    assert_eq!(s.project().tracks[yunxin_core::main_index(s.project()).unwrap()].clips.len(), 2);

    let img = yunxin_render::harness::read_png(Path::new(files[0])).unwrap();
    assert_eq!((img.0, img.1), (1920, 1080));
    let navy = [0x20, 0x38, 0x64];
    let (title, body) = (on_page(TITLE), on_page(BODY));
    let (n, bb, title_h) = ink(&img, navy, title);
    assert!(n > 500, "标题框里没有字（{n}）");
    assert!(((bb[0] + bb[2]) / 2).abs_diff(960) < 40, "标题没居中：{bb:?}");
    let (n, bb, body_h) = ink(&img, navy, body);
    assert!(n > 300 && bb[0] < body[0] + 60, "正文：{n} {bb:?}");
    assert!(title_h as f64 > body_h as f64 * 1.6 && body_h > 10, "大小不对：标题 {title_h}、正文 {body_h}");
    let stray = (0..img.1).flat_map(|y| (0..img.0).map(move |x| (x, y))).filter(|&(x, y)| near(px(&img, x, y), navy, 60)).filter(|&(x, y)| ![title, body].iter().any(|b| x >= b[0] && x < b[2] && y >= b[1] && y < b[3])).count();
    assert_eq!(stray, 0, "框外面有正文色的字");
    let p = on_page(PIC);
    assert_eq!(px(&img, (p[0] + p[2]) / 2, (p[1] + p[3]) / 2), [0, 255, 0]);
    assert_eq!(ink(&img, [0, 0, 255], p).0, 0, "裁掉的蓝露出来了");
    let (n, bb, _) = ink(&img, [0xff, 0x80, 0], on_page(NOTE));
    assert!(n > 50, "文本框的字没画出来（{n} {bb:?}）");
    assert!(near(px(&img, 960, 1070), [0xc0, 0, 0], 20), "母版的红条没画：{:?}", px(&img, 960, 1070));
    let two = yunxin_render::harness::read_png(Path::new(files[1])).unwrap();
    assert!(ink(&two, navy, title).0 > 300);

    let again = s.run("yunxin.docs-import", &json!({ "path": src.display().to_string() }), &Reporter::silent()).unwrap();
    assert_eq!((again.data["cached"].clone(), again.data["missing"].clone()), (json!(true), got.data["missing"].clone()));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn pptx_整页画不了的整份不导() {
    let (mut s, d) = session("ppt-table");
    std::fs::create_dir_all(&d).unwrap();
    let src = d.join("表.pptx");
    deck(&src, &[sld(&sp(r#"<p:ph type="title"/>"#, None, "<a:p><a:r><a:t>封面</a:t></a:r></a:p>"), ""), sld(&frame("table"), "")], &[], "x.png");
    let e = s.docs_import(&src, None, 1, &Reporter::silent()).unwrap_err();
    assert!(e.message.contains("第 2 页") && e.message.contains("表格") && e.message.contains("导出为 PDF"), "{}", e.message);
    let left: Vec<_> = std::fs::read_dir(d.join("草稿/assets/文档")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(left.is_empty(), "留下了 {left:?}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn pptx_坏文件挡住() {
    let (mut s, d) = session("ppt-bad");
    std::fs::create_dir_all(&d).unwrap();
    let r = Reporter::silent();
    let mut huge = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    huge.extend(30_000u32.to_be_bytes());
    huge.extend(30_000u32.to_be_bytes());
    huge.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    let one = [sp(r#"<p:ph type="title"/>"#, None, "<a:p><a:r><a:t>安全</a:t></a:r></a:p>"), pic("rId3", PIC, ""), pic("rId4", NOTE, "")].concat();
    let src = d.join("穿越.pptx");
    deck(&src, &[sld(&one, "")], &[("../../逃出去.png", png(&d, "x.png", [9, 9, 9])), ("ppt/media/huge.png", huge)], "../../../../../逃出去.png");
    let got = s.docs_import(&src, None, 1, &r).unwrap();
    let missing = got.data["missing"][0].as_str().unwrap_or_default();
    assert!(missing.contains("图片（PPT 里找不到") && missing.contains("30000×30000，太大"), "{missing}");
    assert!(!d.join("逃出去.png").exists() && !d.parent().unwrap().join("逃出去.png").exists());

    let xxe = format!(r#"<?xml version="1.0"?><!DOCTYPE p:sld [<!ENTITY x SYSTEM "file:///etc/passwd">]><p:sld {NS}><p:cSld><p:spTree>{GRP}{}</p:spTree></p:cSld></p:sld>"#, sp("", Some(NOTE), "<a:p><a:r><a:t>&x;</a:t></a:r></a:p>"));
    let bomb = sld(&" ".repeat(17 << 20), "");
    let many: Vec<String> = (0..201).map(|_| sld(&sp("", Some(NOTE), "<a:p><a:r><a:t>字</a:t></a:r></a:p>"), "")).collect();
    for (name, slides, says) in [("实体.pptx", vec![xxe], "坏了"), ("炸弹.pptx", vec![bomb], "太大"), ("多.pptx", many, "一次最多导 200 页")] {
        deck(&d.join(name), &slides, &[], "x.png");
        let e = s.docs_import(&d.join(name), None, 1, &r).unwrap_err();
        assert!(e.message.contains(says), "{name}：{}", e.message);
    }
    let left: Vec<_> = std::fs::read_dir(d.join("草稿/assets/文档")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with("穿越")).collect();
    assert!(left.is_empty(), "留下了 {left:?}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn 换了画面大小重画_不拿小图() {
    let (mut s, d) = session("size");
    std::fs::create_dir_all(&d).unwrap();
    let (ppt, pdf) = (d.join("汇报.pptx"), d.join("讲稿.pdf"));
    deck(&ppt, &[sld(&sp(r#"<p:ph type="title"/>"#, None, "<a:p><a:r><a:t>封面</a:t></a:r></a:p>"), "")], &[], "x.png");
    pdf3(&pdf);
    let r = Reporter::silent();
    let size = |s: &mut Session, f: &Path| {
        let got = s.docs_import(f, None, yunxin_engine::docs::PER_PAGE, &r).unwrap();
        let img = yunxin_render::harness::read_png(Path::new(got.data["files"][0].as_str().unwrap())).unwrap();
        ((img.0, img.1), got.data["cached"].as_bool().unwrap())
    };
    assert_eq!(size(&mut s, &ppt), ((1920, 1080), false));
    assert_eq!(size(&mut s, &pdf), ((1080, 1440), false));
    assert_eq!(size(&mut s, &ppt), ((1920, 1080), true), "同样大的画面再导直接用");
    s.apply(&[yunxin_core::Op::SetProject { path: "/stage/width".into(), value: 3840.into() }, yunxin_core::Op::SetProject { path: "/stage/height".into(), value: 2160.into() }], "换成 4K").unwrap();
    assert_eq!(size(&mut s, &ppt), ((3840, 2160), false));
    assert_eq!(size(&mut s, &pdf), ((2160, 2880), false));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn pptx_翻过的组合里字不反() {
    let (mut s, d) = session("ppt-flip");
    std::fs::create_dir_all(&d).unwrap();
    let words = r#"<a:p><a:r><a:rPr sz="4000" b="1"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:rPr><a:t>左上角 F</a:t></a:r></a:p>"#;
    let (g, b) = ([838_200i64, 1_825_625, 10_515_600, 4_351_338], [1_000_000i64, 2_000_000, 4_000_000, 800_000]);
    let inside = [2 * g[0] + g[2] - b[0] - b[2], b[1], b[2], b[3]];
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="20" name="组"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm flipH="1"><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/><a:chOff x="{}" y="{}"/><a:chExt cx="{}" cy="{}"/></a:xfrm></p:grpSpPr>{}</p:grpSp>"#,
        g[0], g[1], g[2], g[3], g[0], g[1], g[2], g[3], sp("", Some(inside), words)
    );
    let src = d.join("翻.pptx");
    deck(&src, &[sld(&sp("", Some(b), words), ""), sld(&group, "")], &[], "x.png");
    let got = s.docs_import(&src, None, 1, &Reporter::silent()).unwrap();
    let pages: Vec<_> = got.data["files"].as_array().unwrap().iter().map(|f| yunxin_render::harness::read_png(Path::new(f.as_str().unwrap())).unwrap()).collect();
    let [l, t, r, btm] = on_page(b);
    let dark = |img: &(u32, u32, Vec<u8>), x: u32, y: u32| px(img, x, y).iter().all(|c| *c < 110);
    let (mut ink, mut diff) = (0, 0);
    for y in t..btm {
        for x in l..r {
            let (a, c) = (dark(&pages[0], x, y), dark(&pages[1], x, y));
            ink += usize::from(a);
            diff += usize::from(a != c);
        }
    }
    assert!(ink > 500, "字没画出来（{ink}）");
    assert!(diff * 10 < ink, "翻过的组合里字跟直接摆的不一样（{diff} / {ink}），字反了？");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn pptx_主题背景样式照画() {
    let (mut s, d) = session("ppt-bg");
    std::fs::create_dir_all(&d).unwrap();
    let title = sp(r#"<p:ph type="title"/>"#, None, "<a:p><a:r><a:t>背景</a:t></a:r></a:p>");
    let src = d.join("背景.pptx");
    deck(&src, &[sld_bg(1002, &title), sld_bg(1003, &title), sld_bg(1005, &title)], &[("ppt/media/bgtheme.png", png(&d, "bg.png", [0, 128, 255]))], "x.png");
    let got = s.docs_import(&src, None, 1, &Reporter::silent()).unwrap();
    let pages: Vec<_> = got.data["files"].as_array().unwrap().iter().map(|f| yunxin_render::harness::read_png(Path::new(f.as_str().unwrap())).unwrap()).collect();
    let (top, low) = (px(&pages[0], 960, 3), px(&pages[0], 960, 1000));
    assert!(top[0] > 200 && top[1] > 120 && low[0] < 150 && low[1] < 40, "渐变没画：上 {top:?} 下 {low:?}");
    assert_eq!(px(&pages[1], 100, 540), [0, 128, 255]);
    assert!(near(px(&pages[2], 100, 540), [0xc0, 0, 0], 6), "{:?}", px(&pages[2], 100, 540));
    assert_eq!(got.data["missing"], json!(["第 3 页的主题里的填充样式（按纯色画了）"]), "{got:?}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn 两个任务同时导同一份只发布整套页面() {
    let (s, d) = session("parallel");
    let src = d.join("双份.pptx");
    let red = png(&d, "r.png", [255, 0, 0]);
    let blue = png(&d, "b.png", [0, 0, 255]);
    pptx(&src, &[(Some(&red), false, false), (Some(&blue), false, false)]);
    let start = std::sync::Barrier::new(2);
    let root = &s.dir;
    let results = std::thread::scope(|scope| {
        let import = || {
            let mut task = Session::open(root, Config::default()).unwrap();
            start.wait();
            task.docs_import(&src, None, 1, &Reporter::silent()).unwrap()
        };
        let a = scope.spawn(import);
        let b = scope.spawn(import);
        [a.join().unwrap(), b.join().unwrap()]
    });
    let files = &results[0].data["files"];
    assert_eq!(files, &results[1].data["files"]);
    assert_eq!(std::fs::read(files[0].as_str().unwrap()).unwrap(), red);
    assert_eq!(std::fs::read(files[1].as_str().unwrap()).unwrap(), blue);
    assert_eq!(std::fs::read_dir(s.abs("assets/文档")).unwrap().count(), 1);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn 导出片尾不足一毫秒的页_名字和画面一致() {
    let (mut s, d) = session("tiny-tail");
    let assets = s.abs("assets");
    png(&assets, "前.png", [255, 0, 0]);
    png(&assets, "尾.png", [0, 255, 0]);
    let image = |name: &str, start, len| yunxin_core::Op::AddClip {
        track: s.project().tracks[0].id.clone(),
        clip: yunxin_core::Clip::new(Default::default(), Source::Image { path: format!("assets/{name}.png") }, start, 0, len),
    };
    s.apply(&[image("前", 0, 1_010_000), image("尾", 1_010_000, 999)], "导出画面").unwrap();
    let got = s.run("yunxin.export-slides", &json!({ "format": "png", "size": 128 }), &Reporter::silent()).unwrap();
    assert_eq!(got.data["labels"], json!(["前", "尾"]));
    let dir = Path::new(got.data["file"].as_str().unwrap());
    let tail = yunxin_render::harness::read_png(&dir.join("02 尾.png")).unwrap();
    assert!(near(px(&tail, tail.0 / 2, tail.1 / 2), [0, 255, 0], 18));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn 封面旧版缓存有图有提醒也按指定微秒重新取帧() {
    use std::hash::{Hash, Hasher};
    let (mut s, d) = session("cover-recheck");
    let at = 1_010_000i64;
    let p = &mut s.editor.project;
    (p.stage.width, p.stage.height) = (320, 180);
    for (name, rgb, start, len) in [("前", [255, 0, 0], 0, at), ("尾", [0, 255, 0], at, 999)] {
        png(&s.dir.join("assets"), &format!("{name}.png"), rgb);
        let image = Source::Image { path: format!("assets/{name}.png") };
        p.tracks[0].clips.push(yunxin_core::Clip::new(yunxin_core::Id(name.into()), image, start, 0, len));
    }
    let mut old = std::collections::hash_map::DefaultHasher::new();
    (serde_json::to_string(&(&p.stage, &p.tracks)).unwrap(), at, "faces-checked").hash(&mut old);
    let cache = s.dir.join(".yunxin/cover");
    std::fs::create_dir_all(&cache).unwrap();
    let prior = cache.join(format!("frame-{:016x}.png", old.finish()));
    std::fs::copy(s.dir.join("assets/前.png"), &prior).unwrap();
    std::fs::write(prior.with_extension("json"), b"[]").unwrap();
    let design = serde_json::from_value(json!({"width":320,"height":180,"background":{"type":"frame","at":at},"layers":[]})).unwrap();
    let (rel, size) = yunxin_engine::cover::picture_of(p, &s.dir, &design, &[]).unwrap().unwrap();
    let fresh = s.dir.join(&rel);
    assert_ne!(fresh, prior);
    assert_eq!(size, (320, 180));
    let img = yunxin_render::harness::read_png(&fresh).unwrap();
    assert!(near(px(&img, 160, 90), [0, 255, 0], 18));
    assert_eq!(yunxin_engine::cover::picture_of(p, &s.dir, &design, &[]).unwrap(), Some((rel, size)));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn pptx_deep_alternate_content_and_slide_image_budget_never_crash() {
    let (mut s, d) = session("ppt-limits");
    std::fs::create_dir_all(&d).unwrap();
    let r = Reporter::silent();
    let ns_mc = r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#;
    let rect_xml = |hex: &str, at: [i64; 4]| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="5" name="r"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{hex}"/></a:solidFill></p:spPr></p:sp>"#,
            xfrm(at)
        )
    };
    let nest_alt = |depth: usize, inner: String| {
        let mut cur = inner;
        for _ in 0..depth {
            cur = format!("<mc:AlternateContent><mc:Fallback>{cur}</mc:Fallback></mc:AlternateContent>");
        }
        cur
    };
    let sld_mc = |body: &str| {
        format!(r#"<?xml version="1.0"?><p:sld {NS} {ns_mc}><p:cSld><p:spTree>{GRP}{body}</p:spTree></p:cSld></p:sld>"#)
    };
    let shallow = sld_mc(&nest_alt(10, rect_xml("FF00FF", BODY)));
    let deep = sld_mc(&(rect_xml("0000FF", TITLE) + &nest_alt(200, rect_xml("FF00FF", BODY))));

    let big_w = 1000u32;
    let big_h = 1000u32;
    let mut seed = 0x1234_5678_9abc_def1u64;
    let mut raw = Vec::with_capacity((big_w * big_h * 4) as usize);
    for _ in 0..(big_w * big_h) {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        raw.extend_from_slice(&[(seed & 255) as u8, ((seed >> 8) & 255) as u8, ((seed >> 16) & 255) as u8, 255]);
    }
    let big_png_path = d.join("big.png");
    yunxin_render::harness::write_png(&big_png_path, big_w, big_h, &raw).unwrap();
    let big_png = std::fs::read(&big_png_path).unwrap();
    assert!(big_png.len() > 2_000_000, "{}", big_png.len());
    let many_pics: String = (0..30).map(|_| pic("rId2", PIC, "")).collect();
    let heavy = sld_mc(&many_pics);

    let src = d.join("limits.pptx");
    deck(&src, &[shallow, deep, heavy], &[("ppt/media/pic.png", big_png)], "../media/pic.png");
    let got = s.docs_import(&src, None, 1, &r).unwrap();
    let files: Vec<&str> = got.data["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    assert_eq!(files.len(), 3);
    let missing: Vec<&str> = got.data["missing"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
    assert!(!missing.iter().any(|m| m.starts_with("第 1 页的")), "{missing:?}");
    assert!(missing.iter().any(|m| m.starts_with("第 2 页的") && m.contains("套得太深的对象")), "{missing:?}");
    assert!(missing.iter().any(|m| m.starts_with("第 3 页的") && m.contains("单页图片太多太大")), "{missing:?}");
    let p1 = yunxin_render::harness::read_png(Path::new(files[0])).unwrap();
    let p2 = yunxin_render::harness::read_png(Path::new(files[1])).unwrap();
    assert!(ink(&p1, [255, 0, 255], on_page(BODY)).0 > 100);
    assert_eq!(ink(&p2, [255, 0, 255], on_page(BODY)).0, 0);
    assert!(ink(&p2, [0, 0, 255], on_page(TITLE)).0 > 100);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn pptx_整页大图照样导入_超过总上限仍拒绝() {
    let (mut s, d) = session("bigpage");
    let big = d.join("big.png");
    yunxin_render::harness::write_png(&big, 5334, 3200, &vec![255; 5334 * 3200 * 4]).unwrap();
    let bytes = std::fs::read(&big).unwrap();
    let deck = d.join("大图.pptx");
    pptx(&deck, &[(Some(&bytes), false, false)]);
    let got = s.run("yunxin.docs-import", &json!({ "path": deck.display().to_string() }), &Reporter::silent()).unwrap();
    let files = got.data["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(std::fs::read(files[0].as_str().unwrap()).unwrap(), bytes);
    yunxin_render::harness::write_png(&big, 8001, 8000, &vec![255; 8001 * 8000 * 4]).unwrap();
    pptx(&deck, &[(Some(&std::fs::read(&big).unwrap()), false, false)]);
    let e = s.run("yunxin.docs-import", &json!({ "path": deck.display().to_string() }), &Reporter::silent()).unwrap_err();
    assert!(e.message.contains("太大"), "{}", e.message);
    std::fs::remove_dir_all(&d).unwrap();
}
