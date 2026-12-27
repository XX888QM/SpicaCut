
use crate::session::{io_err, oops, Reply, Session};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yunxin_core::{secs, to_secs, Project, Reporter, Result, TrackKind, Us};

pub const MAX_SCENES: usize = 120;
pub const MAX_AT: usize = 200;
const MAX_DIM: u32 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpg,
    Zip,
    Pdf,
    Pptx,
}

impl Format {
    pub const ALL: [&'static str; 5] = ["png", "jpg", "zip", "pdf", "pptx"];
    pub fn parse(s: &str) -> Option<Format> {
        Some(match s {
            "png" => Format::Png,
            "jpg" => Format::Jpg,
            "zip" => Format::Zip,
            "pdf" => Format::Pdf,
            "pptx" => Format::Pptx,
            _ => return None,
        })
    }
    fn image(self) -> &'static str {
        match self {
            Format::Jpg | Format::Pdf | Format::Pptx => "jpg",
            _ => "png",
        }
    }
}

fn even(n: f64) -> u32 {
    (((n / 2.0).round() * 2.0) as u32).max(2)
}

pub fn size_for(stage: (u32, u32), short: u32) -> (u32, u32) {
    let r = stage.0 as f64 / stage.1.max(1) as f64;
    let (mut w, mut h) = if r >= 1.0 {
        let h = even(short as f64);
        (even(h as f64 * r), h)
    } else {
        let w = even(short as f64);
        (w, even(w as f64 / r))
    };
    if w > MAX_DIM || h > MAX_DIM {
        let k = (MAX_DIM as f64 / w as f64).min(MAX_DIM as f64 / h as f64);
        (w, h) = (even(w as f64 * k), even(h as f64 * k));
    }
    (w, h)
}

pub fn moments(p: &Project, at: Option<&[f64]>) -> Vec<(Us, String)> {
    let length = yunxin_core::duration(p);
    let end = (length - 1_000).max(0);
    let mut cuts: Vec<(Us, Us, String)> = p
        .tracks
        .iter()
        .filter(|t| !t.hidden && matches!(t.kind, TrackKind::Video | TrackKind::Text | TrackKind::Sticker))
        .flat_map(|t| &t.clips)
        .filter(|c| !c.disabled)
        .map(|c| (c.start, c.end(), c.source.path().filter(|_| c.name.is_empty()).and_then(|f| Path::new(f).file_stem()).map_or_else(|| yunxin_core::query::display_name(c), |n| n.to_string_lossy().into_owned())))
        .collect();
    cuts.sort_by_key(|c| c.0);
    let scene_at = |t: Us| cuts.iter().rev().find(|c| c.0 <= t && t < c.1).map(|c| c.2.clone()).unwrap_or_default();
    if let Some(at) = at.filter(|a| !a.is_empty()) {
        return at.iter().map(|&s| secs(s).clamp(0, end)).map(|t| (t, scene_at(t))).collect();
    }
    let mut out = Vec::new();
    let mut last = Us::MIN / 2;
    for (a, b, name) in &cuts {
        if b <= a || *a >= length || a - last < 400_000 {
            continue;
        }
        last = *a;
        out.push((a.midpoint((*b).min(length)).min(end.max(*a)), name.clone()));
    }
    if out.is_empty() {
        out.push((length / 2, String::new()));
    }
    out.truncate(MAX_SCENES);
    out
}

pub(crate) fn safe(text: &str, or: &str) -> String {
    let s: String = text.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s: String = s.chars().take(80).collect();
    let s = s.trim_end_matches(['.', ' ']).to_string();
    if s.is_empty() {
        or.to_string()
    } else {
        s
    }
}

fn free(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    (1..).map(|n| dir.join(if n == 1 { format!("{stem}{ext}") } else { format!("{stem} {n}{ext}") })).find(|p| !p.exists()).unwrap_or_default()
}

fn esc(t: &str) -> String {
    t.chars()
        .filter(|c| matches!(c, '\t' | '\n' | '\r') || (!c.is_control() && !matches!(c, '\u{fffe}' | '\u{ffff}')))
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            c => c.to_string(),
        })
        .collect()
}

fn now_utc() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, rem) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CT: &str = "application/vnd.openxmlformats-officedocument";
const GROUP: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#;
const CLR_MAP: &str = r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>"#;
const APP: &str = "SpicaCut";

fn rels_xml(rels: &[(&str, &str, String)]) -> String {
    let r: String = rels.iter().map(|(id, ty, target)| format!(r#"<Relationship Id="{id}" Type="{}" Target="{target}"/>"#, if ty.starts_with("http") { ty.to_string() } else { format!("{REL}/{ty}") })).collect();
    format!(r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{r}</Relationships>"#)
}

fn theme_xml(name: &str) -> String {
    let colors: String = [("dk1", "000000"), ("lt1", "FFFFFF"), ("dk2", "1F2937"), ("lt2", "F3F4F6"), ("accent1", "2F9E63"), ("accent2", "3CBC93"), ("accent3", "55BFD0"), ("accent4", "1A93FE"), ("accent5", "D97706"), ("accent6", "DC2626"), ("hlink", "1A93FE"), ("folHlink", "7A7A7A")]
        .iter()
        .map(|(k, v)| format!(r#"<a:{k}><a:srgbClr val="{v}"/></a:{k}>"#))
        .collect();
    let font = r#"<a:latin typeface="Helvetica Neue"/><a:ea typeface=""/><a:cs typeface=""/>"#;
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    let line = |w: u32| format!(r#"<a:ln w="{w}" cap="flat" cmpd="sng" algn="ctr">{fill}<a:prstDash val="solid"/><a:miter lim="800000"/></a:ln>"#);
    format!(
        r#"{HEAD}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="{}"><a:themeElements><a:clrScheme name="{APP}">{colors}</a:clrScheme><a:fontScheme name="{APP}"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name="{APP}"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst><a:lnStyleLst>{}{}{}</a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>"#,
        esc(name),
        line(6350),
        line(12700),
        line(19050)
    )
}

fn placeholder(id: u32, name: &str, ph: &str, box_: Option<[i64; 4]>, text: Option<&str>) -> String {
    let locks = if ph.contains("sldImg") { r#"<a:spLocks noGrp="1" noRot="1" noChangeAspect="1"/>"# } else { r#"<a:spLocks noGrp="1"/>"# };
    let xfrm = box_.map_or(String::new(), |[x, y, w, h]| format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#));
    let body = match text {
        None => String::new(),
        Some("") => r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody>"#.into(),
        Some(t) => format!("<p:txBody><a:bodyPr/><a:lstStyle/>{}</p:txBody>", t.split('\n').map(|l| format!(r#"<a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>{}</a:t></a:r></a:p>"#, esc(l))).collect::<String>()),
    };
    format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr>{locks}</p:cNvSpPr><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>{xfrm}</p:spPr>{body}</p:sp>"#)
}

pub fn pptx_parts(pages: &[(Vec<u8>, u32, u32, String)], title: &str) -> Vec<(String, Vec<u8>)> {
    let (fw, fh) = pages.first().map_or((1920, 1080), |p| (p.1, p.2));
    let long = 12_192_000f64;
    let clamp = |n: f64| (n.round() as i64).clamp(914_400, 51_206_400);
    let (cx, cy) = if fw >= fh { (clamp(long), clamp(long * fh as f64 / fw as f64)) } else { (clamp(long * fw as f64 / fh as f64), clamp(long)) };
    let (nw, nh) = (6_858_000i64, 9_144_000i64);
    let img_w = nw - 2 * 685_800;
    let img_h = ((img_w * cy) as f64 / cx as f64).round() as i64;
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut put = |name: &str, s: String| parts.push((name.to_string(), s.into_bytes()));

    let mut over: Vec<(String, String)> = [
        ("/ppt/presentation.xml", "presentationml.presentation.main+xml"),
        ("/ppt/slideMasters/slideMaster1.xml", "presentationml.slideMaster+xml"),
        ("/ppt/slideLayouts/slideLayout1.xml", "presentationml.slideLayout+xml"),
        ("/ppt/notesMasters/notesMaster1.xml", "presentationml.notesMaster+xml"),
        ("/ppt/theme/theme1.xml", "theme+xml"),
        ("/ppt/theme/theme2.xml", "theme+xml"),
        ("/ppt/presProps.xml", "presentationml.presProps+xml"),
        ("/ppt/viewProps.xml", "presentationml.viewProps+xml"),
        ("/ppt/tableStyles.xml", "presentationml.tableStyles+xml"),
    ]
    .iter()
    .map(|(a, b)| (a.to_string(), format!("{CT}.{b}")))
    .collect();
    over.push(("/docProps/core.xml".into(), "application/vnd.openxmlformats-package.core-properties+xml".into()));
    over.push(("/docProps/app.xml".into(), format!("{CT}.extended-properties+xml")));
    for i in 1..=pages.len() {
        over.push((format!("/ppt/slides/slide{i}.xml"), format!("{CT}.presentationml.slide+xml")));
        over.push((format!("/ppt/notesSlides/notesSlide{i}.xml"), format!("{CT}.presentationml.notesSlide+xml")));
    }
    let over: String = over.iter().map(|(p, t)| format!(r#"<Override PartName="{p}" ContentType="{t}"/>"#)).collect();
    put("[Content_Types].xml", format!(r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="jpeg" ContentType="image/jpeg"/>{over}</Types>"#));
    put("_rels/.rels", rels_xml(&[("rId1", "officeDocument", "ppt/presentation.xml".into()), ("rId2", "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", "docProps/core.xml".into()), ("rId3", "extended-properties", "docProps/app.xml".into())]));
    let now = now_utc();
    put("docProps/core.xml", format!(r#"{HEAD}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>{}</dc:title><dc:creator>{APP}</dc:creator><dcterms:created xsi:type="dcterms:W3CDTF">{now}</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">{now}</dcterms:modified></cp:coreProperties>"#, esc(title)));
    let n = pages.len();
    put("docProps/app.xml", format!(r#"{HEAD}<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>{APP}</Application><Slides>{n}</Slides><Notes>{n}</Notes></Properties>"#));

    let ids: String = (0..n).map(|i| format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + i, 10 + i)).collect();
    put("ppt/presentation.xml", format!(r#"{HEAD}<p:presentation {NS} saveSubsetFonts="1"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:notesMasterIdLst><p:notesMasterId r:id="rId2"/></p:notesMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="{cx}" cy="{cy}"/><p:notesSz cx="{nw}" cy="{nh}"/></p:presentation>"#));
    let mut prels: Vec<(String, &str, String)> = vec![
        ("rId1".into(), "slideMaster", "slideMasters/slideMaster1.xml".into()),
        ("rId2".into(), "notesMaster", "notesMasters/notesMaster1.xml".into()),
        ("rId3".into(), "theme", "theme/theme1.xml".into()),
        ("rId4".into(), "presProps", "presProps.xml".into()),
        ("rId5".into(), "viewProps", "viewProps.xml".into()),
        ("rId6".into(), "tableStyles", "tableStyles.xml".into()),
    ];
    prels.extend((0..n).map(|i| (format!("rId{}", 10 + i), "slide", format!("slides/slide{}.xml", i + 1))));
    put("ppt/_rels/presentation.xml.rels", rels_xml(&prels.iter().map(|(a, b, c)| (a.as_str(), *b, c.clone())).collect::<Vec<_>>()));
    put("ppt/presProps.xml", format!("{HEAD}<p:presentationPr {NS}/>"));
    put("ppt/viewProps.xml", format!(r#"{HEAD}<p:viewPr {NS}><p:normalViewPr><p:restoredLeft sz="15620"/><p:restoredTop sz="94660"/></p:normalViewPr><p:gridSpacing cx="76200" cy="76200"/></p:viewPr>"#));
    put("ppt/tableStyles.xml", format!(r#"{HEAD}<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}}"/>"#));
    put("ppt/theme/theme1.xml", theme_xml(APP));
    put("ppt/theme/theme2.xml", theme_xml(&format!("{APP} 备注")));
    put("ppt/slideMasters/slideMaster1.xml", format!(r#"{HEAD}<p:sldMaster {NS}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>{GROUP}</p:spTree></p:cSld>{CLR_MAP}<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle/><p:bodyStyle/><p:otherStyle/></p:txStyles></p:sldMaster>"#));
    put("ppt/slideMasters/_rels/slideMaster1.xml.rels", rels_xml(&[("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml".into()), ("rId2", "theme", "../theme/theme1.xml".into())]));
    put("ppt/slideLayouts/slideLayout1.xml", format!(r#"{HEAD}<p:sldLayout {NS} type="blank" preserve="1"><p:cSld name="Blank"><p:spTree>{GROUP}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#));
    put("ppt/slideLayouts/_rels/slideLayout1.xml.rels", rels_xml(&[("rId1", "slideMaster", "../slideMasters/slideMaster1.xml".into())]));
    let notes_image = [685_800, 685_800, img_w, img_h];
    let notes_body = [685_800, 685_800 + img_h + 457_200, img_w, (nh - img_h - 2 * 685_800 - 457_200).max(914_400)];
    put(
        "ppt/notesMasters/notesMaster1.xml",
        format!(
            r#"{HEAD}<p:notesMaster {NS}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>{GROUP}{}{}</p:spTree></p:cSld>{CLR_MAP}</p:notesMaster>"#,
            placeholder(2, "Slide Image Placeholder 1", r#"<p:ph type="sldImg" idx="2"/>"#, Some(notes_image), None),
            placeholder(3, "Notes Placeholder 2", r#"<p:ph type="body" sz="quarter" idx="3"/>"#, Some(notes_body), Some(""))
        ),
    );
    put("ppt/notesMasters/_rels/notesMaster1.xml.rels", rels_xml(&[("rId1", "theme", "../theme/theme2.xml".into())]));
    for (i, (jpeg, _, _, label)) in pages.iter().enumerate() {
        let k = i + 1;
        let shown = if label.is_empty() { format!("第 {k} 页") } else { label.clone() };
        parts.push((
            format!("ppt/slides/slide{k}.xml"),
            format!(
                r#"{HEAD}<p:sld {NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{GROUP}<p:pic><p:nvPicPr><p:cNvPr id="2" name="Picture 1" descr="{}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#,
                esc(&shown)
            )
            .into_bytes(),
        ));
        parts.push((format!("ppt/slides/_rels/slide{k}.xml.rels"), rels_xml(&[("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml".into()), ("rId2", "image", format!("../media/image{k}.jpeg")), ("rId3", "notesSlide", format!("../notesSlides/notesSlide{k}.xml"))]).into_bytes()));
        parts.push((format!("ppt/media/image{k}.jpeg"), jpeg.clone()));
        parts.push((
            format!("ppt/notesSlides/notesSlide{k}.xml"),
            format!(
                r#"{HEAD}<p:notes {NS}><p:cSld><p:spTree>{GROUP}{}{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#,
                placeholder(2, "Slide Image Placeholder 1", r#"<p:ph type="sldImg"/>"#, None, None),
                placeholder(3, "Notes Placeholder 2", r#"<p:ph type="body" idx="1"/>"#, None, Some(label))
            )
            .into_bytes(),
        ));
        parts.push((format!("ppt/notesSlides/_rels/notesSlide{k}.xml.rels"), rels_xml(&[("rId1", "notesMaster", "../notesMasters/notesMaster1.xml".into()), ("rId2", "slide", format!("../slides/slide{k}.xml"))]).into_bytes()));
    }
    parts
}

fn write_zip(out: &Path, parts: &[(String, Vec<u8>)], r: &Reporter) -> Result<()> {
    let f = std::fs::File::create(out).map_err(|e| io_err(format!("写不了 {}", out.display()), e))?;
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default();
    for (name, bytes) in parts {
        r.check()?;
        z.start_file(name, opt).map_err(|e| io_err("打包出错", e))?;
        z.write_all(bytes).map_err(|e| io_err("打包出错", e))?;
    }
    z.finish().map_err(|e| io_err("打包出错", e))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn write_pdf(out: &Path, pages: &[(Vec<u8>, u32, u32, String)]) -> Result<()> {
    use crate::docs::cg::*;
    use std::os::unix::ffi::OsStrExt;
    let bytes = out.as_os_str().as_bytes();
    let rect = |w: u32, h: u32| Rect { x: 0.0, y: 0.0, w: w as f64 * 0.75, h: h as f64 * 0.75 };
    unsafe {
        let url = Owned(CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, 0), CFRelease);
        if url.0.is_null() {
            return Err(oops(format!("路径不对：{}", out.display())));
        }
        let first = pages.first().map_or(rect(1920, 1080), |p| rect(p.1, p.2));
        let ctx = Owned(CGPDFContextCreateWithURL(url.0, &first, std::ptr::null()), CGContextRelease);
        if ctx.0.is_null() {
            return Err(oops(format!("写不了 PDF：{}", out.display())));
        }
        for (i, (jpeg, w, h, _)) in pages.iter().enumerate() {
            let data = Owned(CFDataCreate(std::ptr::null(), jpeg.as_ptr(), jpeg.len() as isize), CFRelease);
            let provider = Owned(CGDataProviderCreateWithCFData(data.0), CGDataProviderRelease);
            let image = Owned(CGImageCreateWithJPEGDataProvider(provider.0, std::ptr::null(), true, 0), CGImageRelease);
            if image.0.is_null() {
                CGPDFContextClose(ctx.0);
                return Err(oops(format!("第 {} 页的图读不了", i + 1)));
            }
            let r = rect(*w, *h);
            CGContextBeginPage(ctx.0, &r);
            CGContextDrawImage(ctx.0, r, image.0);
            CGContextEndPage(ctx.0);
        }
        CGPDFContextClose(ctx.0);
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn write_pdf(_: &Path, _: &[(Vec<u8>, u32, u32, String)]) -> Result<()> {
    Err(oops("这个系统上还不能导出 PDF"))
}

pub(crate) fn temp_dir(parent: &Path) -> Result<PathBuf> {
    for i in 0..1000 {
        let path = parent.join(format!(".yx-slides-{}-{i}", std::process::id()));
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_err("建不了画面临时目录", e)),
        }
    }
    Err(oops("无法分配画面临时目录"))
}

impl Session {
    pub fn export_slides(&self, format: Format, path: Option<&Path>, size: Option<u32>, at: Option<&[f64]>, r: &Reporter) -> Result<Reply> {
        self.slides_framed(format, path, size, at, None, yunxin_export::Fill::Contain, r)
    }

    fn slides_framed(&self, format: Format, path: Option<&Path>, size: Option<u32>, at: Option<&[f64]>, frame: Option<(u32, u32)>, fill: yunxin_export::Fill, r: &Reporter) -> Result<Reply> {
        let p = self.project();
        if yunxin_core::duration(p) <= 0 {
            return Err(oops("片子是空的，没有画面可导"));
        }
        let stage = (p.stage.width.max(2), p.stage.height.max(2));
        let doc = matches!(format, Format::Pdf | Format::Pptx);
        let short = size.unwrap_or(if doc { 1080 } else { stage.0.min(stage.1) });
        if !(64..=MAX_DIM).contains(&short) {
            return Err(oops(format!("size 是短边的像素，64–{MAX_DIM}")));
        }
        if at.is_some_and(|a| a.len() > MAX_AT) {
            return Err(oops(format!("at 最多 {MAX_AT} 个")));
        }
        let (w, h) = size_for(frame.unwrap_or(stage), short);
        let picks = moments(p, at);
        let base = safe(&p.name, "成片");
        let (stem, ext) = match format {
            Format::Png | Format::Jpg => (format!("{base} 画面"), String::new()),
            Format::Zip => (format!("{base} 画面"), ".zip".to_string()),
            Format::Pdf => (base.clone(), ".pdf".to_string()),
            Format::Pptx => (base.clone(), ".pptx".to_string()),
        };
        let out = match path {
            Some(d) if d.is_dir() => free(d, &stem, &ext),
            Some(f) => {
                let f = if ext.is_empty() || f.to_string_lossy().to_lowercase().ends_with(&ext) { f.to_path_buf() } else { PathBuf::from(format!("{}{ext}", f.display())) };
                let (dir, name) = (f.parent().map(Path::to_path_buf).unwrap_or_default(), f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                let name = name.strip_suffix(&ext).unwrap_or(&name).to_string();
                free(&dir, &name, &ext)
            }
            None => free(&self.dir.join("导出"), &stem, &ext),
        };
        let parent = out.parent().map(Path::to_path_buf).unwrap_or_default();
        std::fs::create_dir_all(&parent).map_err(|e| io_err(format!("建不了 {}", parent.display()), e))?;
        let part = temp_dir(&parent)?;
        let done = self.slides_into(format, &out, &part, (w, h), &picks, fill, r);
        if done.is_err() { let _ = std::fs::remove_dir_all(&part); }
        let warnings = done?;
        let n = picks.len();
        let what = match format {
            Format::Png | Format::Jpg => "一个文件夹",
            Format::Zip => "一个 ZIP",
            Format::Pdf => "PDF",
            Format::Pptx => "PPT（备注里写着片段名）",
        };
        let mut lines = vec![format!("画面导出好了：{}（{n} 张，{w}×{h}，{what}）", out.display())];
        lines.extend(warnings);
        let labels: Vec<&str> = picks.iter().map(|m| m.1.as_str()).collect();
        let times: Vec<f64> = picks.iter().map(|m| to_secs(m.0)).collect();
        Ok(Reply::new(lines, json!({ "file": out, "pages": n, "width": w, "height": h, "labels": labels, "times": times })))
    }

    fn slides_into(&self, format: Format, out: &Path, part: &Path, (w, h): (u32, u32), picks: &[(Us, String)], fill: yunxin_export::Fill, r: &Reporter) -> Result<Vec<String>> {
        let tools = self.tools()?;
        let gpu = yunxin_render::Gpu::new().map_err(|e| oops(format!("显卡用不了：{e}")))?;
        let p = self.project();
        let mut video = yunxin_export::ExportOptions::new(out).video_settings(p);
        (video.width, video.height) = (w, h);
        video.fill = fill;
        let mut frames = yunxin_export::ProjectFrames::new(&tools, &gpu, Arc::new(p.clone()), &self.dir, &video, &self.config.font_dirs);
        let ext = format.image();
        let mut files = Vec::new();
        let mut gate = crate::out::StillGate::new(p, &self.dir, &self.config.font_dirs, crate::out::FaceCheck::Auto(&self.config));
        let pic = yunxin_export::picture_size((p.stage.width, p.stage.height), (w, h), fill);
        for (i, (t, label)) in picks.iter().enumerate() {
            r.check()?;
            r.report("导出画面", i as u64, picks.len() as u64, &format!("第 {} / {} 张", i + 1, picks.len()));
            let name = if label.is_empty() { format!("{:02}.{ext}", i + 1) } else { format!("{:02} {}.{ext}", i + 1, safe(label, "")) };
            let f = part.join(&name);
            frames = frames.starting_at(*t);
            yunxin_export::cover(&tools, &mut frames, 0, w, h, &f).map_err(|e| oops(format!("第 {} 张画不出来：{e}", i + 1)))?;
            gate.check_file(*t, &f, pic, r).map_err(|e| yunxin_core::Error::new(e.code, format!("第 {} 张：{}", i + 1, e.message)))?;
            files.push((name, f, label.clone()));
        }
        r.check()?;
        r.report("导出画面", picks.len() as u64, picks.len() as u64, "打包");
        let read = |f: &Path| std::fs::read(f).map_err(|e| io_err(format!("读不了 {}", f.display()), e));
        let tmp = part.join("output.tmp");
        match format {
            Format::Png | Format::Jpg => return std::fs::rename(part, out).map(|_| frames.warnings()).map_err(|e| io_err("存不了导出的画面", e)),
            Format::Zip => write_zip(&tmp, &files.iter().map(|(n, f, _)| Ok((n.clone(), read(f)?))).collect::<Result<Vec<_>>>()?, r)?,
            Format::Pdf | Format::Pptx => {
                let pages = files.iter().map(|(_, f, l)| Ok((read(f)?, w, h, l.clone()))).collect::<Result<Vec<_>>>()?;
                if format == Format::Pdf {
                    write_pdf(&tmp, &pages)?;
                } else {
                    write_zip(&tmp, &pptx_parts(&pages, &self.project().name), r)?;
                }
            }
        }
        yunxin_export::install_new(&tmp, out).map_err(|e| io_err("存不了导出的文件", e))?;
        let _ = std::fs::remove_dir_all(part);
        Ok(frames.warnings())
    }
}

pub(crate) fn slides_action(s: &Session, input: &Value, r: &Reporter) -> Result<Reply> {
    let f = input.get("format").and_then(Value::as_str).unwrap_or("");
    let format = Format::parse(f).ok_or_else(|| oops(format!("format 要写 {}，不认识 {f}", Format::ALL.join(" / "))))?;
    let path = input.get("path").and_then(Value::as_str).filter(|p| !p.trim().is_empty()).map(PathBuf::from);
    let size = input.get("size").and_then(Value::as_u64).map(|n| n as u32);
    let at: Option<Vec<f64>> = input.get("at").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect());
    let frame = input.get("frame").map(|v| yunxin_export::parse_frame(v.as_str().unwrap_or("")).map_err(|e| oops(e.to_string()))).transpose()?;
    let fill = match input.get("fill").and_then(Value::as_str) {
        None | Some("contain") => yunxin_export::Fill::Contain,
        Some("cover") => yunxin_export::Fill::Cover,
        _ => return Err(oops("fill 要写 contain 或 cover")),
    };
    s.slides_framed(format, path.as_deref(), size, at.as_deref(), frame, fill, r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_names_dates() {
        assert_eq!(size_for((1080, 1920), 1080), (1080, 1920));
        assert_eq!(size_for((1920, 1080), 720), (1280, 720));
        assert_eq!(size_for((1000, 100), 1080), (4096, 410));
        assert_eq!(safe(" a/b:c. ", "x"), "a b c");
        assert_eq!(safe("...", "成片"), "成片");
        assert_eq!(esc("a<b&\"c\u{1}"), "a&lt;b&amp;&quot;c");
        let t = now_utc();
        assert!(t.len() == 20 && t.ends_with('Z') && t.starts_with("20"), "{t}");
    }
}
