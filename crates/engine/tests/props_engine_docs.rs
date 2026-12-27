
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use yunxin_core::{Clip, Id, Op, Reporter, Source, Speed, Us};
use yunxin_engine::{Config, Session};


struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo) as u64 + 1) as i64
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn pick<T: Clone>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize].clone()
    }
}


fn root(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-docs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn session(d: &Path) -> Session {
    Session::create(&d.join("草稿"), "属性", Config { speech_dir: None, library_dir: None, ..Config::from_env() }).unwrap()
}

fn files_of(got: &yunxin_engine::Reply) -> Vec<String> {
    got.data["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).collect()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

type Img = (u32, u32, Vec<u8>);
fn png_at(f: &str) -> Img {
    yunxin_render::harness::read_png(Path::new(f)).unwrap()
}
fn px(img: &Img, x: u32, y: u32) -> [u8; 3] {
    let k = ((y * img.0 + x) * 4) as usize;
    [img.2[k], img.2[k + 1], img.2[k + 2]]
}
fn near(p: [u8; 3], c: [u8; 3], tol: i32) -> bool {
    (0..3).all(|i| (p[i] as i32 - c[i] as i32).abs() <= tol)
}

fn png_bytes(dir: &Path, rgb: [u8; 3], (w, h): (u32, u32)) -> Vec<u8> {
    let f = dir.join(format!("c{:02x}{:02x}{:02x}-{w}x{h}.png", rgb[0], rgb[1], rgb[2]));
    let px: Vec<u8> = (0..w * h).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect();
    yunxin_render::harness::write_png(&f, w, h, &px).unwrap();
    std::fs::read(f).unwrap()
}

fn tree(d: &Path) -> BTreeSet<String> {
    fn walk(base: &Path, d: &Path, out: &mut BTreeSet<String>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                walk(base, &p, out);
            } else {
                out.insert(p.strip_prefix(base).unwrap().to_string_lossy().into_owned());
            }
        }
    }
    let mut s = BTreeSet::new();
    walk(d, d, &mut s);
    s
}


fn pdf(pages: &[(String, String)]) -> Vec<u8> {
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + 2 * i)).collect();
    let mut objs: Vec<String> = vec!["<< /Type /Catalog /Pages 2 0 R >>".into(), format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len())];
    for (attrs, content) in pages {
        let n = objs.len() + 1;
        objs.push(format!("<< /Type /Page /Parent 2 0 R {attrs} /Contents {} 0 R >>", n + 1));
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

fn pdf_one(rgb: &str) -> Vec<u8> {
    pdf(&[("/MediaBox [0 0 300 400]".into(), format!("{rgb} rg 0 0 300 400 re f"))])
}

fn dims_ok((w, h): (u32, u32), (vw, vh): (f64, f64), short: u32) -> Result<(), String> {
    let (lo, hi) = (w.min(h), w.max(h));
    if hi > 4096 {
        return Err(format!("长边 {hi} 超过 4096"));
    }
    if lo != short && hi != 4096 {
        return Err(format!("短边 {lo} 不是 {short}（长边也没顶到 4096）"));
    }
    if lo > short {
        return Err(format!("短边 {lo} 比要的 {short} 还大"));
    }
    if (w as f64 * vh - h as f64 * vw).abs() > vw.max(vh) {
        return Err(format!("比例不对：{w}×{h} 对 {vw}×{vh}"));
    }
    Ok(())
}


const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const RT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const GRP: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;
const ANIM: &str = r#"<p:timing><p:tnLst><p:par><p:cTn id="1" nodeType="tmRoot"><p:childTnLst><p:par><p:cTn id="2" presetClass="entr" presetID="10"/></p:par></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#;
const SW: i64 = 12_192_000;
const SH: i64 = 6_858_000;
const TITLE: [i64; 4] = [838_200, 365_125, 10_515_600, 1_325_563];

fn xfrm([x, y, w, h]: [i64; 4], flip: &str) -> String {
    format!(r#"<a:xfrm{flip}><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm>"#)
}
fn title(text: &str) -> String {
    format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="标题"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#)
}
fn tb(at: Option<[i64; 4]>, flip: &str, body_pr: &str, paras: &str) -> String {
    format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="5" name="字"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody>{body_pr}<a:lstStyle/>{paras}</p:txBody></p:sp>"#, at.map_or(String::new(), |b| xfrm(b, flip)))
}
fn para(text: &str, algn: &str, sz: i64, rgb: &str, bold: bool) -> String {
    format!(r#"<a:p><a:pPr algn="{algn}"/><a:r><a:rPr lang="zh-CN" sz="{sz}" b="{}"><a:solidFill><a:srgbClr val="{rgb}"/></a:solidFill></a:rPr><a:t>{text}</a:t></a:r></a:p>"#, u8::from(bold))
}
fn pic(rid: &str, at: [i64; 4]) -> String {
    format!(r#"<p:pic><p:nvPicPr><p:cNvPr id="4" name="图"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#, xfrm(at, ""))
}
fn rect(at: [i64; 4], rgb: &str) -> String {
    format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="6" name="块"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{rgb}"/></a:solidFill></p:spPr></p:sp>"#, xfrm(at, ""))
}
fn frame(kind: &str) -> String {
    format!(r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="7" name="{kind}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="838200" y="1825625"/><a:ext cx="10515600" cy="4351338"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/{kind}"/></a:graphic></p:graphicFrame>"#)
}
fn group([x, y, w, h]: [i64; 4], (cx, cy): (i64, i64), flip: &str, inner: &str) -> String {
    format!(r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="20" name="组"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm{flip}><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/><a:chOff x="{cx}" y="{cy}"/><a:chExt cx="{w}" cy="{h}"/></a:xfrm></p:grpSpPr>{inner}</p:grpSp>"#)
}
fn flip_attr(fh: bool, fv: bool) -> String {
    format!("{}{}", if fh { r#" flipH="1""# } else { "" }, if fv { r#" flipV="1""# } else { "" })
}

struct Slide {
    xml: String,
    rels: Vec<(String, String, String, bool)>,
}
fn slide(bg: &str, body: &str, tail: &str, hidden: bool) -> Slide {
    let show = if hidden { r#" show="0""# } else { "" };
    let bg = if bg.is_empty() { String::new() } else { format!("<p:bg>{bg}</p:bg>") };
    Slide {
        xml: format!(r#"<?xml version="1.0"?><p:sld {NS}{show}><p:cSld>{bg}<p:spTree>{GRP}{body}</p:spTree></p:cSld>{tail}</p:sld>"#),
        rels: vec![("rId1".into(), "slideLayout".into(), "../slideLayouts/slideLayout1.xml".into(), false), ("rId2".into(), "image".into(), "../media/pic.png".into(), false)],
    }
}

struct Deck {
    slides: Vec<Slide>,
    files: Vec<(String, Vec<u8>)>,
    master_bg: String,
    layout_bg: String,
}
impl Deck {
    fn new(slides: Vec<Slide>) -> Deck {
        Deck { slides, files: Vec::new(), master_bg: String::new(), layout_bg: String::new() }
    }
}

fn rels_xml(items: &[(String, String, String, bool)]) -> String {
    let r: String = items.iter().map(|(id, ty, t, ext)| format!(r#"<Relationship Id="{id}" Type="{RT}/{ty}" Target="{t}"{}/>"#, if *ext { r#" TargetMode="External""# } else { "" })).collect();
    format!(r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{r}</Relationships>"#)
}
fn rel(id: &str, ty: &str, t: &str) -> (String, String, String, bool) {
    (id.into(), ty.into(), t.into(), false)
}

fn parts(d: &Deck) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut put = |name: &str, s: String| out.push((name.to_string(), s.into_bytes()));
    put("[Content_Types].xml", r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#.into());
    let n = d.slides.len();
    let ids: String = (0..n).map(|i| format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + i, 10 + i)).collect();
    put("ppt/presentation.xml", format!(r#"<?xml version="1.0"?><p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="{SW}" cy="{SH}"/><p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr></p:defaultTextStyle></p:presentation>"#));
    let mut prels = vec![rel("rId1", "slideMaster", "slideMasters/slideMaster1.xml")];
    prels.extend((0..n).map(|i| rel(&format!("rId{}", 10 + i), "slide", &format!("slides/slide{}.xml", i + 1))));
    put("ppt/_rels/presentation.xml.rels", rels_xml(&prels));
    let clr: String = [("dk1", "203864"), ("lt1", "FFFFFF"), ("dk2", "44546A"), ("lt2", "E7E6E6"), ("accent1", "C00000"), ("accent2", "ED7D31"), ("accent3", "A5A5A5"), ("accent4", "FFC000"), ("accent5", "5B9BD5"), ("accent6", "70AD47"), ("hlink", "0563C1"), ("folHlink", "954F72")].iter().map(|(k, v)| format!(r#"<a:{k}><a:srgbClr val="{v}"/></a:{k}>"#)).collect();
    let font = r#"<a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Hans" typeface="等线"/>"#;
    let ph = |m: &str| format!(r#"<a:schemeClr val="phClr">{m}</a:schemeClr>"#);
    let solid = format!("<a:solidFill>{}</a:solidFill>", ph(""));
    let grad = format!(r#"<a:gradFill><a:gsLst><a:gs pos="0">{}</a:gs><a:gs pos="100000">{}</a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill>"#, ph(r#"<a:tint val="40000"/>"#), ph(r#"<a:shade val="60000"/>"#));
    let fmt = format!(r#"<a:fmtScheme name="f"><a:fillStyleLst>{solid}{solid}{solid}</a:fillStyleLst><a:lnStyleLst/><a:effectStyleLst/><a:bgFillStyleLst>{solid}{grad}<a:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></a:bgFillStyleLst></a:fmtScheme>"#);
    put("ppt/theme/theme1.xml", format!(r#"<?xml version="1.0"?><a:theme {NS} name="t"><a:themeElements><a:clrScheme name="c">{clr}</a:clrScheme><a:fontScheme name="f"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme>{fmt}</a:themeElements></a:theme>"#));
    put("ppt/theme/_rels/theme1.xml.rels", rels_xml(&[rel("rId1", "image", "../media/bgtheme.png")]));
    let holder = |id: u32, ph: &str, at: Option<[i64; 4]>, body: &str, text: &str| format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="占位"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>{}</p:spPr><p:txBody>{body}<a:lstStyle/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#, at.map_or(String::new(), |b| xfrm(b, "")));
    let bar = format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="4" name="底条"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></p:spPr></p:sp>"#, xfrm([0, 6_600_000, SW, 258_000], ""));
    let master_bg = if d.master_bg.is_empty() { r#"<p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef>"#.to_string() } else { d.master_bg.clone() };
    put("ppt/slideMasters/slideMaster1.xml", format!(
        r#"<?xml version="1.0"?><p:sldMaster {NS}><p:cSld><p:bg>{master_bg}</p:bg><p:spTree>{GRP}{}{}{bar}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="4400" b="1"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mj-lt"/><a:ea typeface="+mj-ea"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr marL="342900" indent="-342900"><a:buFont typeface="Arial"/><a:buChar char="•"/><a:defRPr sz="2000"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:lvl1pPr></p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr sz="1800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>"#,
        holder(2, r#"<p:ph type="title"/>"#, Some(TITLE), r#"<a:bodyPr anchor="ctr"/>"#, "母版标题"),
        holder(3, r#"<p:ph type="body" idx="1"/>"#, Some([838_200, 1_825_625, 10_515_600, 4_351_338]), "<a:bodyPr/>", "母版正文"),
    ));
    put("ppt/slideMasters/_rels/slideMaster1.xml.rels", rels_xml(&[rel("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"), rel("rId2", "theme", "../theme/theme1.xml")]));
    let layout_bg = if d.layout_bg.is_empty() { String::new() } else { format!("<p:bg>{}</p:bg>", d.layout_bg) };
    put("ppt/slideLayouts/slideLayout1.xml", format!(r#"<?xml version="1.0"?><p:sldLayout {NS}><p:cSld>{layout_bg}<p:spTree>{GRP}{}{}</p:spTree></p:cSld></p:sldLayout>"#, holder(2, r#"<p:ph type="title"/>"#, None, "<a:bodyPr/>", "版式标题"), holder(3, r#"<p:ph idx="1"/>"#, None, "<a:bodyPr/>", "版式正文")));
    put("ppt/slideLayouts/_rels/slideLayout1.xml.rels", rels_xml(&[rel("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")]));
    for (i, s) in d.slides.iter().enumerate() {
        put(&format!("ppt/slides/slide{}.xml", i + 1), s.xml.clone());
        put(&format!("ppt/slides/_rels/slide{}.xml.rels", i + 1), rels_xml(&s.rels));
    }
    out.extend(d.files.iter().cloned());
    out
}

fn write_zip(path: &Path, parts: &[(String, Vec<u8>)]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, bytes) in parts {
        z.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap();
}

fn write_deck(path: &Path, d: &Deck) {
    write_zip(path, &parts(d));
}

fn on_page([x, y, w, h]: [i64; 4], pad: f64) -> [u32; 4] {
    let k = 1920.0 / SW as f64;
    let c = |v: f64, hi: f64| v.clamp(0.0, hi) as u32;
    [c(x as f64 * k - pad, 1920.0), c(y as f64 * k - pad, 1080.0), c(((x + w) as f64 * k + pad).ceil(), 1920.0), c(((y + h) as f64 * k + pad).ceil(), 1080.0)]
}

fn ink_in_out(img: &Img, c: [u8; 3], tol: i32, [l, t, r, b]: [u32; 4]) -> (usize, usize) {
    let (mut inside, mut outside) = (0, 0);
    let w = img.0 as usize;
    for (i, p) in img.2.chunks_exact(4).enumerate() {
        if (p[0] as i32 - c[0] as i32).abs() <= tol && (p[1] as i32 - c[1] as i32).abs() <= tol && (p[2] as i32 - c[2] as i32).abs() <= tol {
            let (x, y) = ((i % w) as u32, (i / w) as u32);
            if x >= l && x < r && y >= t && y < b {
                inside += 1;
            } else {
                outside += 1;
            }
        }
    }
    (inside, outside)
}

fn dark_mask(img: &Img, [l, t, r, b]: [u32; 4]) -> (Vec<bool>, Vec<bool>) {
    let (w, h) = ((r - l) as usize, (b - t) as usize);
    let mut m = vec![false; w * h];
    for y in 0..h {
        let row = ((t as usize + y) * img.0 as usize + l as usize) * 4;
        for x in 0..w {
            let k = row + x * 4;
            m[y * w + x] = img.2[k] < 110 && img.2[k + 1] < 110 && img.2[k + 2] < 110;
        }
    }
    let mut grown = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            if m[y * w + x] {
                for yy in y.saturating_sub(1)..(y + 2).min(h) {
                    for xx in x.saturating_sub(1)..(x + 2).min(w) {
                        grown[yy * w + xx] = true;
                    }
                }
            }
        }
    }
    (m, grown)
}


#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Text,
    Pic,
    TextChart,
    TextAnim,
    TextTableAnim,
    Only(&'static str),
    NoPlace,
    PicChart,
}

impl Kind {
    const ALL: [Kind; 11] = [Kind::Text, Kind::Pic, Kind::TextChart, Kind::TextAnim, Kind::TextTableAnim, Kind::Only("chart"), Kind::Only("table"), Kind::Only("diagram"), Kind::Only("ole"), Kind::NoPlace, Kind::PicChart];

    fn slide(self, no: usize, hidden: bool) -> Slide {
        let t = title(&format!("第{no}页"));
        let (body, tail) = match self {
            Kind::Text => (t, ""),
            Kind::Pic => (pic("rId2", [0, 0, SW, SH]), ""),
            Kind::TextChart => (t + &frame("chart"), ""),
            Kind::TextAnim => (t, ANIM),
            Kind::TextTableAnim => (t + &frame("table"), ANIM),
            Kind::Only(k) => (frame(k), ""),
            Kind::NoPlace => (t + &tb(None, "", "<a:bodyPr/>", &para("没写位置", "l", 1800, "000000", false)), ""),
            Kind::PicChart => (pic("rId2", [0, 0, SW / 2, SH / 2]) + &frame("chart"), ""),
        };
        slide("", &body, tail, hidden)
    }
    fn lost(self) -> Vec<&'static str> {
        match self {
            Kind::TextChart | Kind::PicChart => vec!["图表"],
            Kind::TextAnim => vec!["动画（导进来是不动的）"],
            Kind::TextTableAnim => vec!["表格", "动画（导进来是不动的）"],
            _ => vec![],
        }
    }
    fn bad(self) -> Option<String> {
        let what = |k: &str| match k {
            "chart" => "图表",
            "table" => "表格",
            "diagram" => "SmartArt 图形",
            _ => "嵌入对象",
        };
        match self {
            Kind::Only(k) => Some(format!("整页只有{}这类软件画不了的东西", what(k))),
            Kind::NoPlace => Some("有文字但 PPT 里没写放在哪".into()),
            _ => None,
        }
    }
}

fn expect(kinds: &[(Kind, bool)]) -> Result<Vec<String>, String> {
    let visible: Vec<(usize, Kind)> = kinds.iter().enumerate().filter(|(_, k)| !k.1).map(|(i, k)| (i + 1, k.0)).collect();
    if visible.is_empty() {
        return Err("这个 PPT 一页都没有".into());
    }
    let bad: Vec<(usize, String)> = visible.iter().filter_map(|(no, k)| k.bad().map(|w| (*no, w))).collect();
    if !bad.is_empty() {
        let list: Vec<String> = bad.iter().take(6).map(|b| b.0.to_string()).collect();
        let more = if bad.len() > 6 { format!("等 {} 页", bad.len()) } else { String::new() };
        let mut why: Vec<&str> = Vec::new();
        for (_, w) in &bad {
            if !why.contains(&w.as_str()) {
                why.push(w);
            }
        }
        return Err(format!("这个 PPT 第 {} 页{more}软件画不出来（{}）。", list.join("、"), why.join("；")));
    }
    Ok(visible.iter().filter(|(_, k)| !k.lost().is_empty()).map(|(no, k)| format!("第 {no} 页的{}", k.lost().join("、"))).collect())
}

#[test]
fn b232_任意组合的ppt_整份导或整份不导_页号原因对得上() {
    let d = root("b232");
    let mut s = session(&d);
    let r = Reporter::silent();
    let pic_png = png_bytes(&d, [10, 200, 30], (64, 36));
    let mut cases: Vec<Vec<(Kind, bool)>> = vec![vec![(Kind::Text, false), (Kind::TextAnim, false), (Kind::TextChart, false)], vec![(Kind::Text, false), (Kind::Only("table"), false)]];
    let mut g = Rng::new(232);
    for _ in 0..34 {
        let n = g.range(1, 7) as usize;
        cases.push((0..n).map(|_| (g.pick(&Kind::ALL), g.chance(15))).collect());
    }
    for (case, kinds) in cases.iter().enumerate() {
        let src = d.join(format!("d{case}.pptx"));
        let slides = kinds.iter().enumerate().map(|(i, (k, h))| k.slide(i + 1, *h)).collect();
        let mut deck = Deck::new(slides);
        deck.files.push(("ppt/media/pic.png".into(), pic_png.clone()));
        write_deck(&src, &deck);
        let fail = |why: String| panic!("第 {case} 组（种子 232）{kinds:?}：{why}");
        let folders = || std::fs::read_dir(d.join("草稿/assets/文档")).into_iter().flatten().map(|e| e.unwrap().file_name()).collect::<BTreeSet<_>>();
        let before = folders();
        match (expect(kinds), s.docs_import(&src, None, 1, &r)) {
            (Err(want), Err(e)) => {
                if !e.message.starts_with(&want) || (want.contains("画不出来") && !e.message.contains("导出为 PDF")) {
                    fail(format!("报错不对：要「{want}…」，实际「{}」", e.message));
                }
                assert_eq!(folders(), before, "第 {case} 组（种子 232）失败后文档目录有变动");
            }
            (Ok(missing), Ok(got)) => {
                let files = files_of(&got);
                let visible: Vec<Kind> = kinds.iter().filter(|k| !k.1).map(|k| k.0).collect();
                if files.len() != visible.len() {
                    fail(format!("{} 页可见，出了 {} 张：{files:?}", visible.len(), files.len()));
                }
                for (i, (f, k)) in files.iter().zip(&visible).enumerate() {
                    if !f.ends_with(&format!("p{:03}.png", i + 1)) {
                        fail(format!("第 {} 张的名字不对：{f}", i + 1));
                    }
                    if *k == Kind::Pic && std::fs::read(f).unwrap() != pic_png {
                        fail(format!("整页图的第 {} 张不是原图", i + 1));
                    }
                }
                if strings(&got.data["missing"]) != missing {
                    fail(format!("没带过来的要 {missing:?}，实际 {}", got.data["missing"]));
                }
                let want_size = if visible[0] == Kind::Pic { (64, 36) } else { (1920, 1080) };
                if (got.data["width"].as_u64().unwrap(), got.data["height"].as_u64().unwrap()) != want_size {
                    fail(format!("第一页大小不对：{}×{}", got.data["width"], got.data["height"]));
                }
                let again = s.docs_import(&src, None, 1, &r).unwrap();
                if again.data["cached"] != json!(true) || files_of(&again) != files || again.data["missing"] != got.data["missing"] {
                    fail(format!("再导跟第一次不一样：{} 对 {}", again.data, got.data));
                }
            }
            (want, got) => fail(format!("要 {want:?}，实际 {:?}", got.map(|g| g.data).map_err(|e| e.message))),
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}

fn bad_pages(msg: &str) -> (Vec<usize>, Vec<String>) {
    let pages = msg.split_once("第 ").and_then(|(_, r)| r.split_once(" 页")).map(|(l, _)| l.split('、').filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
    let why = msg.split_once("画不出来（").and_then(|(_, r)| r.split_once("）。")).map(|(w, _)| w.split('；').map(String::from).collect()).unwrap_or_default();
    (pages, why)
}

#[test]
fn b232_干跑和真画对每页的结论一样() {
    let d = root("b232-dry");
    let mut s = session(&d);
    let r = Reporter::silent();
    let pic_png = png_bytes(&d, [10, 200, 30], (64, 36));
    let mut g = Rng::new(2321);
    for case in 0..24 {
        let n = g.range(1, 5) as usize;
        let kinds: Vec<Kind> = (0..n).map(|_| g.pick(&Kind::ALL)).collect();
        let build = |extra: bool, name: &str| {
            let mut slides: Vec<Slide> = Vec::new();
            if extra {
                slides.push(Kind::Only("chart").slide(0, false));
            }
            slides.extend(kinds.iter().enumerate().map(|(i, k)| k.slide(i + 1, false)));
            let mut deck = Deck::new(slides);
            deck.files.push(("ppt/media/pic.png".into(), pic_png.clone()));
            let f = d.join(name);
            write_deck(&f, &deck);
            f
        };
        let (a, b) = (build(false, &format!("a{case}.pptx")), build(true, &format!("b{case}.pptx")));
        let (wet, wet_why) = match s.docs_import(&a, None, 1, &r) {
            Ok(_) => (vec![], vec![]),
            Err(e) => bad_pages(&e.message),
        };
        let e = s.docs_import(&b, None, 1, &r).expect_err("第一页只有图表，必须整份不导");
        let (dry, dry_why) = bad_pages(&e.message);
        let want: Vec<usize> = std::iter::once(1).chain(wet.iter().map(|p| p + 1)).collect();
        let mut want_why = vec!["整页只有图表这类软件画不了的东西".to_string()];
        for w in wet_why {
            if !want_why.contains(&w) {
                want_why.push(w);
            }
        }
        assert_eq!((dry.clone(), dry_why.clone()), (want, want_why), "第 {case} 组（种子 2321）{kinds:?}：干跑 {dry:?} {dry_why:?}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn b232_文本框的字都画出来了_只在自己的框里() {
    let d = root("b232-box");
    let mut s = session(&d);
    let pool: Vec<char> = "年度总结增长季度汇报ABCDEFGHxyz0123456789FQ".chars().collect();
    let mut g = Rng::new(2322);
    let mut boxes = Vec::new();
    let mut slides = Vec::new();
    for _ in 0..20 {
        let n = g.range(1, 8) as usize;
        let text: String = (0..n).map(|_| g.pick(&pool)).collect();
        let sz = g.range(1000, 6000);
        let fpx = sz as f64 / 100.0 * 2.0;
        let need_w = (n as f64 * fpx * 1.25 + 29.0 + 6.0) / (1920.0 / SW as f64);
        let need_h = (fpx * 1.6 + 15.0 + 6.0) / (1920.0 / SW as f64);
        let w = g.range(need_w as i64, (need_w as i64).max(SW / 2));
        let h = g.range(need_h as i64, (need_h as i64) * 2);
        let x = g.range(0, SW - w);
        let y = g.range(0, (SH - 300_000 - h).max(0));
        let at = [x, y, w, h];
        let algn = g.pick(&["l", "ctr", "r"]);
        let anchor = g.pick(&["t", "ctr", "b"]);
        let body = format!(r#"<a:bodyPr anchor="{anchor}"/>"#);
        boxes.push((at, text.clone(), sz, algn, anchor));
        slides.push(slide("", &tb(Some(at), "", &body, &para(&text, algn, sz, "FF00FF", g.chance(50))), "", false));
    }
    let src = d.join("框.pptx");
    write_deck(&src, &Deck::new(slides));
    let got = s.docs_import(&src, None, 1, &Reporter::silent()).unwrap();
    for (i, f) in files_of(&got).iter().enumerate() {
        let img = png_at(f);
        let (inside, outside) = ink_in_out(&img, [255, 0, 255], 90, on_page(boxes[i].0, 3.0));
        assert!(inside > 20 && outside == 0, "第 {i} 个框（种子 2322）{:?}：框里 {inside} 个字的像素、框外 {outside} 个", boxes[i]);
    }
    std::fs::remove_dir_all(&d).unwrap();
}


#[test]
fn b233_换画面大小再导_图跟着画面_缓存只在短边一样时用() {
    let d = root("b233");
    let mut s = session(&d);
    let r = Reporter::silent();
    let (ppt, doc) = (d.join("汇报.pptx"), d.join("讲稿.pdf"));
    write_deck(&ppt, &Deck::new(vec![slide("", &title("封面"), "", false)]));
    std::fs::write(&doc, pdf_one("1 0 0")).unwrap();
    let mut stages: Vec<(u32, u32)> = vec![(1080, 1920), (3840, 2160)];
    let pool = [(1080, 1920), (1920, 1080), (720, 1280), (1, 1), (1440, 2560), (2160, 3840), (3840, 2160), (2304, 4096), (5000, 3000), (1080, 1080), (2000, 1999)];
    let mut g = Rng::new(233);
    stages.extend((0..10).map(|_| g.pick(&pool)));
    let (mut seen_pdf, mut seen_ppt) = (BTreeSet::new(), BTreeSet::new());
    for (step, (w, h)) in stages.iter().enumerate() {
        s.apply(&[Op::SetProject { path: "/stage/width".into(), value: (*w).into() }, Op::SetProject { path: "/stage/height".into(), value: (*h).into() }], "换画面").unwrap();
        let short = (*w).min(*h).clamp(1080, 4096);
        for (file, page, seen) in [(&doc, (300.0, 400.0), &mut seen_pdf), (&ppt, (SW as f64, SH as f64), &mut seen_ppt)] {
            let got = s.docs_import(file, None, 1, &r).unwrap();
            let img = png_at(&files_of(&got)[0]);
            let cached = got.data["cached"].as_bool().unwrap();
            let ctx = format!("第 {step} 步（种子 233）画面 {w}×{h}，{}", file.display());
            assert_eq!(cached, seen.contains(&short), "{ctx}：cached={cached}，以前导过的短边 {seen:?}");
            dims_ok((img.0, img.1), page, short).unwrap_or_else(|e| panic!("{ctx}：{e}"));
            seen.insert(short);
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}


fn into_group(b: [i64; 4], (g, (cx, cy), fh, fv): ([i64; 4], (i64, i64), bool, bool)) -> [i64; 4] {
    let [mut x, mut y, w, h] = b;
    if fh {
        x = 2 * g[0] + g[2] - x - w;
    }
    if fv {
        y = 2 * g[1] + g[3] - y - h;
    }
    [x - g[0] + cx, y - g[1] + cy, w, h]
}

#[test]
fn b234_任意套几层翻过的组合_字去到翻过去的位置但不反() {
    let d = root("b234");
    let mut s = session(&d);
    let mut g = Rng::new(234);
    let words = |sz: i64| para("左上角 F7", "l", sz, "000000", true);
    let mut slides = Vec::new();
    let mut cases = Vec::new();
    let g0 = [838_200i64, 1_825_625, 10_515_600, 4_351_338];
    let mut specs: Vec<([i64; 4], Vec<([i64; 4], (i64, i64), bool, bool)>, String, i64)> = vec![([1_000_000, 2_000_000, 4_000_000, 800_000], vec![(g0, (g0[0], g0[1]), true, false)], String::new(), 4000)];
    for _ in 0..11 {
        let sz = g.range(2800, 3600);
        let (w, h) = (g.range(3_500_000, 6_000_000), g.range(700_000, 1_200_000));
        let b = [g.range(0, SW - w), g.range(0, SH - 400_000 - h), w, h];
        let layers: Vec<_> = (0..g.range(1, 3))
            .map(|_| {
                let (gw, gh) = (g.range(1_000_000, SW), g.range(1_000_000, SH));
                let gf = [g.range(0, SW - gw), g.range(0, SH - gh), gw, gh];
                (gf, (gf[0] + g.range(-2_000_000, 2_000_000), gf[1] + g.range(-2_000_000, 2_000_000)), g.chance(70), g.chance(40))
            })
            .collect();
        let own = flip_attr(g.chance(30), g.chance(30));
        specs.push((b, layers, own, sz));
    }
    for (b, layers, own, sz) in &specs {
        let mut inner_box = *b;
        for l in layers {
            inner_box = into_group(inner_box, *l);
        }
        let mut xml = tb(Some(inner_box), own, "<a:bodyPr/>", &words(*sz));
        for (gf, ch, fh, fv) in layers.iter().rev() {
            xml = group(*gf, *ch, &flip_attr(*fh, *fv), &xml);
        }
        slides.push(slide("", &tb(Some(*b), "", "<a:bodyPr/>", &words(*sz)), "", false));
        slides.push(slide("", &xml, "", false));
        cases.push((*b, layers.clone(), own.clone()));
    }
    let src = d.join("翻.pptx");
    write_deck(&src, &Deck::new(slides));
    let got = s.docs_import(&src, None, 1, &Reporter::silent()).unwrap();
    let pages: Vec<Img> = files_of(&got).iter().map(|f| png_at(f)).collect();
    for (i, (b, layers, own)) in cases.iter().enumerate() {
        let (direct, grouped) = (&pages[2 * i], &pages[2 * i + 1]);
        let [l, t, r, btm] = on_page(*b, 2.0);
        let ((da, ga), (db, gb)) = (dark_mask(direct, [l, t, r, btm]), dark_mask(grouped, [l, t, r, btm]));
        let w = (r - l) as usize;
        let ink = da.iter().filter(|a| **a).count();
        let diff = (0..da.len()).filter(|&k| (da[k] && !gb[k]) || (db[k] && !ga[k])).count();
        let mirrored = (0..da.len()).filter(|&k| da[k] && !ga[k - k % w + (w - 1 - k % w)]).count();
        let ctx = format!("第 {i} 组（种子 234）框 {b:?}，组合 {layers:?}，文本框自己 {own:?}");
        assert!(ink > 300, "{ctx}：直接摆的字没画出来（{ink}）");
        assert!(mirrored > ink / 4, "{ctx}：样本字左右对称，测不出反没反（{mirrored} / {ink}）");
        assert!(diff * 20 < ink, "{ctx}：组合里的字跟直接摆的不一样（周围一圈都对不上的 {diff} / {ink}），字反了或者位置错了");
        let (_, outside) = ink_in_out(grouped, [0, 0, 0], 100, on_page(*b, 3.0));
        assert_eq!(outside, 0, "{ctx}：组合里的字跑出了它该去的框");
    }
    std::fs::remove_dir_all(&d).unwrap();
}


#[derive(Debug, Clone, Copy, PartialEq)]
enum Bg {
    None,
    Solid,
    Grad,
    Theme,
    Missing,
}

fn bg_of(idx: &str) -> Bg {
    let n = idx.trim().parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0) as usize;
    match n {
        0 | 1000 => Bg::None,
        1..=3 | 1001 => Bg::Solid,
        1002 => Bg::Grad,
        1003 => Bg::Theme,
        _ => Bg::Missing,
    }
}

#[test]
fn b235_主题背景样式_每种编号任意颜色都照画() {
    let d = root("b235");
    let mut s = session(&d);
    let r = Reporter::silent();
    let theme_png = png_bytes(&d, [0, 128, 255], (64, 36));
    let idxs = ["0", "1", "2", "3", "4", "999", "1000", "1001", "1002", "1003", "1004", "1005", "5000", "-3", "abc", "2.7", "1001.9", "1e30"];
    let mut g = Rng::new(235);
    let mut list: Vec<(String, [u8; 3])> = ["1002", "1003", "1005"].iter().map(|i| (i.to_string(), [0xc0, 0, 0])).collect();
    for i in idxs {
        list.push((i.to_string(), [g.below(256) as u8, g.below(256) as u8, g.below(256) as u8]));
    }
    let hex = |c: [u8; 3]| format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
    let bgref = |idx: &str, c: [u8; 3]| format!(r#"<p:bgRef idx="{idx}"><a:srgbClr val="{}"/></p:bgRef>"#, hex(c));
    let check = |img: &Img, want: Bg, c: [u8; 3], ctx: &str| {
        let (mid, top, low) = (px(img, 100, 540), px(img, 960, 2), px(img, 960, 1030));
        let f = |x: u8, k: f64, o: f64| ((x as f64 / 255.0 * k + o) * 255.0).round().clamp(0.0, 255.0) as u8;
        let ok = match want {
            Bg::None => near(mid, [255, 255, 255], 2),
            Bg::Solid | Bg::Missing => near(mid, c, 3),
            Bg::Theme => near(mid, [0, 128, 255], 2),
            Bg::Grad => near(top, c.map(|x| f(x, 0.4, 0.6)), 6) && near(low, c.map(|x| f(x, 0.6, 0.0)), 14),
        };
        assert!(ok, "{ctx}：要 {want:?}（颜色 {c:?}），实际 中间 {mid:?} 上 {top:?} 下 {low:?}");
    };
    let mut slides: Vec<Slide> = list.iter().map(|(i, c)| slide(&bgref(i, *c), "", "", false)).collect();
    let solid_c = [g.below(256) as u8, g.below(256) as u8, g.below(256) as u8];
    slides.push(slide(&format!(r#"<p:bgPr><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:effectLst/></p:bgPr>"#, hex(solid_c)), "", "", false));
    slides.push(slide(&bgref("1001", solid_c), "", "", false));
    let mut deck = Deck::new(slides);
    deck.files.push(("ppt/media/bgtheme.png".into(), theme_png.clone()));
    let src = d.join("页上.pptx");
    write_deck(&src, &deck);
    let got = s.docs_import(&src, None, 1, &r).unwrap();
    let pages: Vec<Img> = files_of(&got).iter().map(|f| png_at(f)).collect();
    let mut want_missing = Vec::new();
    for (i, (idx, c)) in list.iter().enumerate() {
        let want = bg_of(idx);
        check(&pages[i], want, *c, &format!("页上 idx={idx}（种子 235）"));
        if want == Bg::Missing {
            want_missing.push(format!("第 {} 页的主题里的填充样式（按纯色画了）", i + 1));
        }
    }
    assert_eq!(strings(&got.data["missing"]), want_missing, "（种子 235）没带过来的");
    let n = list.len();
    assert_eq!(pages[n].2, pages[n + 1].2, "bgPr 纯色和 bgRef 纯色画出来不一样（{solid_c:?}）");
    for (case, (idx, c)) in list.iter().enumerate().filter(|(i, _)| i % 4 == 0) {
        for on_layout in [true, false] {
            let page_c = [g.below(256) as u8, g.below(256) as u8, g.below(256) as u8];
            let mut deck = Deck::new(vec![slide("", "", "", false), slide(&bgref("1", page_c), "", "", false)]);
            deck.files.push(("ppt/media/bgtheme.png".into(), theme_png.clone()));
            if on_layout {
                deck.layout_bg = bgref(idx, *c);
            } else {
                deck.master_bg = bgref(idx, *c);
            }
            let f = d.join(format!("上一级{case}-{on_layout}.pptx"));
            write_deck(&f, &deck);
            let got = s.docs_import(&f, None, 1, &r).unwrap();
            let pages: Vec<Img> = files_of(&got).iter().map(|f| png_at(f)).collect();
            let ctx = format!("{} idx={idx}（种子 235）", if on_layout { "版式上" } else { "母版上" });
            check(&pages[0], bg_of(idx), *c, &ctx);
            check(&pages[1], Bg::Solid, page_c, &format!("{ctx} 页上自己写了的"));
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}


#[test]
fn b236_关系表和zip里的路径随便写_出不了包() {
    let d = root("b236-path");
    let mut s = session(&d);
    let r = Reporter::silent();
    let ok_png = png_bytes(&d, [1, 2, 3], (16, 16));
    let mark = format!("yx-esc-{}", std::process::id());
    let segs = ["..", "../..", "../../../../../..", ".", "", "media", "ppt", "slides", "%2e%2e", "..\\..", "C:", "~", "x"];
    let mut g = Rng::new(236);
    let mut targets: Vec<(String, bool)> = vec![("../../../../../逃出去.png".into(), false)];
    for _ in 0..40 {
        let n = g.range(1, 6);
        let mut t: String = (0..n).map(|_| g.pick(&segs)).collect::<Vec<_>>().join("/");
        if g.chance(30) {
            t = format!("/{t}");
        }
        t.push_str(g.pick(&["/ok.png", "/media/ok.png", &format!("/{mark}.png"), "", "/"]));
        targets.push((t, g.chance(10)));
    }
    targets.push(("file:///etc/passwd".into(), true));
    targets.push(("/ppt/media/ok.png".into(), false));
    targets.push(("../../../../ppt/media/ok.png".into(), false));
    let outside = || -> usize {
        [d.parent().unwrap(), d.parent().unwrap().parent().unwrap()].iter().flat_map(|p| std::fs::read_dir(p).into_iter().flatten().flatten()).filter(|e| { let n = e.file_name().to_string_lossy().into_owned(); n.contains(&mark) || n.contains("逃出去") }).count()
    };
    let before_parent = outside();
    for (case, (target, external)) in targets.iter().enumerate() {
        let mut sl = slide("", &(rect([100_000, 100_000, 500_000, 500_000], "0000FF") + &pic("rId3", [6_400_800, 1_825_625, 3_000_000, 2_000_000])), "", false);
        sl.rels.push(("rId3".into(), "image".into(), target.clone(), *external));
        let mut deck = Deck::new(vec![sl]);
        deck.files.push(("ppt/media/ok.png".into(), ok_png.clone()));
        for name in [format!("../../{mark}.png"), format!("/{mark}-abs.png"), "../../逃出去.png".into(), format!("ppt/../../{mark}-2.png")] {
            deck.files.push((name, ok_png.clone()));
        }
        let src = d.join(format!("穿越{case}.pptx"));
        write_deck(&src, &deck);
        let before = tree(&d);
        let got = s.docs_import(&src, None, 1, &r).unwrap_or_else(|e| panic!("第 {case} 组（种子 236）Target={target:?}：页上有别的东西，该照导，却报 {}", e.message));
        let new: Vec<String> = tree(&d).difference(&before).filter(|f| !f.starts_with(&format!("草稿/assets/文档/穿越{case}-"))).cloned().collect();
        assert!(new.is_empty(), "第 {case} 组（种子 236）Target={target:?}：多出了 {new:?}");
        assert_eq!(files_of(&got).len(), 1);
    }
    assert_eq!(before_parent, outside(), "测试文件夹外面多了逃出去的文件");
    assert!(!Path::new(&format!("/{mark}-abs.png")).exists());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn b236_任何一个零件带dtd_一律不导() {
    let d = root("b236-dtd");
    let mut s = session(&d);
    let r = Reporter::silent();
    let secret = d.join("机密.txt");
    std::fs::write(&secret, "机密内容").unwrap();
    let dtds = [
        format!(r#"<!DOCTYPE x [<!ENTITY e SYSTEM "file://{}">]>"#, secret.display()),
        r#"<!DOCTYPE x [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;"><!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;">]>"#.to_string(),
        r#"<!DOCTYPE x SYSTEM "http://127.0.0.1:9/x.dtd">"#.to_string(),
    ];
    let names = [
        "ppt/presentation.xml",
        "ppt/_rels/presentation.xml.rels",
        "ppt/slides/slide1.xml",
        "ppt/slides/_rels/slide1.xml.rels",
        "ppt/slideLayouts/slideLayout1.xml",
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        "ppt/slideMasters/slideMaster1.xml",
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        "ppt/theme/theme1.xml",
        "ppt/theme/_rels/theme1.xml.rels",
    ];
    for (k, dtd) in dtds.iter().enumerate() {
        for name in names {
            let mut ps = parts(&Deck::new(vec![slide("", &(title("实体") + &tb(Some([838_200, 3_000_000, 6_000_000, 800_000]), "", "<a:bodyPr/>", &para("&amp;", "l", 1800, "000000", false))), "", false)]));
            let p = ps.iter_mut().find(|p| p.0 == name).unwrap();
            let x = String::from_utf8(p.1.clone()).unwrap().replacen("?>", &format!("?>{dtd}"), 1);
            p.1 = x.into_bytes();
            let src = d.join(format!("实体{k}-{}.pptx", name.replace('/', "_")));
            write_zip(&src, &ps);
            let e = s.docs_import(&src, None, 1, &r).err().unwrap_or_else(|| panic!("DTD #{k} 放在 {name}：导进来了"));
            assert!(e.message.contains("坏了"), "DTD #{k} 放在 {name}：{}", e.message);
        }
    }
    let left: Vec<String> = std::fs::read_dir(d.join("草稿/assets/文档")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(left.is_empty(), "留下了 {left:?}");
    std::fs::remove_dir_all(&d).unwrap();
}

fn header(mime: &str, w: u32, h: u32, tail: &[u8]) -> Vec<u8> {
    let mut b = match mime {
        "png" => {
            let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
            b.extend(w.to_be_bytes());
            b.extend(h.to_be_bytes());
            b
        }
        "gif" => {
            let mut b = b"GIF89a".to_vec();
            b.extend((w as u16).to_le_bytes());
            b.extend((h as u16).to_le_bytes());
            b
        }
        "jpeg" => {
            let mut b = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0, 0, 0xff, 0xc0, 0x00, 0x11, 8];
            b.extend((h as u16).to_be_bytes());
            b.extend((w as u16).to_be_bytes());
            b.extend([3, 0, 0]);
            b
        }
        _ => {
            let mut b = b"RIFF\0\0\0\0WEBPVP8X\0\0\0\0\0\0\0\0".to_vec();
            let (a, c) = (w.saturating_sub(1).min(0xff_ffff), h.saturating_sub(1).min(0xff_ffff));
            b.extend(&a.to_le_bytes()[..3]);
            b.extend(&c.to_le_bytes()[..3]);
            b
        }
    };
    b.extend_from_slice(tail);
    b
}

fn small_enough(mime: &str, w: u64, h: u64) -> bool {
    let px = w * h;
    px > 0
        && px <= 64_000_000
        && match mime {
            "png" => px * 4 <= 64 << 20,
            "gif" => px * 4 <= 50_000_000,
            _ => w.max(h) <= 16_384,
        }
}

#[test]
fn b236_图片文件头说多大都不崩_超上限的列成太大() {
    let d = root("b236-big");
    let mut s = session(&d);
    let edges: [u32; 16] = [0, 1, 2, 4000, 4096, 4097, 8000, 8192, 16_384, 16_385, 20_000, 30_000, 65_535, 65_536, 1 << 24, u32::MAX];
    let mut g = Rng::new(2363);
    let mut slides = Vec::new();
    let mut want: Vec<Vec<String>> = Vec::new();
    let mut seen_cases = Vec::new();
    for page in 0..10 {
        let mut body = title("图");
        let mut sl_rels = Vec::new();
        let mut lost: Vec<String> = Vec::new();
        for k in 0..8 {
            let mime = g.pick(&["png", "gif", "jpeg", "webp"]);
            let (w, h) = if page == 0 && k == 0 { (30_000, 30_000) } else if g.chance(60) { (g.pick(&edges), g.pick(&edges)) } else { (g.range(1, 70_000) as u32, g.range(1, 70_000) as u32) };
            let (rw, rh) = match mime {
                "gif" | "jpeg" => ((w & 0xffff) as u64, (h & 0xffff) as u64),
                "webp" => (w.saturating_sub(1).min(0xff_ffff) as u64 + 1, h.saturating_sub(1).min(0xff_ffff) as u64 + 1),
                _ => (w as u64, h as u64),
            };
            let tail: Vec<u8> = (0..g.below(40)).map(|_| g.below(256) as u8).collect();
            let bytes = header(mime, w, h, &tail);
            let name = format!("ppt/media/h{page}-{k}.{mime}");
            let id = format!("rId{}", 20 + k);
            sl_rels.push((id.clone(), name.clone(), bytes));
            body += &pic(&id, [g.range(0, SW / 2), g.range(1_500_000, SH / 2), 1_000_000, 800_000]);
            if !small_enough(mime, rw, rh) {
                let w = format!("图片（{rw}×{rh}，太大）");
                if !lost.contains(&w) {
                    lost.push(w);
                }
            }
            seen_cases.push((page, k, mime, rw, rh));
        }
        let mut sl = slide("", &body, "", false);
        for (id, name, _) in &sl_rels {
            sl.rels.push((id.clone(), "image".into(), format!("../media/{}", name.rsplit('/').next().unwrap()), false));
        }
        slides.push((sl, sl_rels));
        want.push(lost);
    }
    let mut deck = Deck::new(Vec::new());
    for (sl, files) in slides {
        deck.slides.push(sl);
        deck.files.extend(files.into_iter().map(|(_, n, b)| (n, b)));
    }
    let src = d.join("大图.pptx");
    write_deck(&src, &deck);
    let got = s.docs_import(&src, None, 1, &Reporter::silent()).unwrap();
    let missing = strings(&got.data["missing"]);
    for (page, lost) in want.iter().enumerate() {
        let line = missing.iter().find(|m| m.starts_with(&format!("第 {} 页的", page + 1))).cloned().unwrap_or_default();
        for w in lost {
            assert!(line.contains(w.as_str()), "第 {} 页（种子 2363）该列「{w}」：{line}", page + 1);
        }
        let too_big = line.matches("，太大）").count();
        assert_eq!(too_big, lost.len(), "第 {} 页（种子 2363）列成太大的个数不对：要 {lost:?}，实际 {line}；这页的图 {:?}", page + 1, seen_cases.iter().filter(|c| c.0 == page).collect::<Vec<_>>());
    }
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn b236_页数上限_可见的200页整好能导_201不导_隐藏的不算() {
    let d = root("b236-pages");
    let mut s = session(&d);
    let r = Reporter::silent();
    let pic_png = png_bytes(&d, [10, 20, 30], (32, 18));
    for (visible, hidden) in [(1usize, 0usize), (2, 7), (199, 3), (200, 0), (200, 9), (201, 0), (201, 4), (0, 3)] {
        let mut kinds: Vec<bool> = std::iter::repeat_n(false, visible).chain(std::iter::repeat_n(true, hidden)).collect();
        let mut g = Rng::new(2364 + visible as u64 * 31 + hidden as u64);
        for i in (1..kinds.len()).rev() {
            kinds.swap(i, g.below(i as u64 + 1) as usize);
        }
        let mut deck = Deck::new(kinds.iter().map(|h| Kind::Pic.slide(0, *h)).collect());
        deck.files.push(("ppt/media/pic.png".into(), pic_png.clone()));
        let src = d.join(format!("页{visible}-{hidden}.pptx"));
        write_deck(&src, &deck);
        let got = s.docs_import(&src, None, 1, &r);
        match visible {
            1..=200 => assert_eq!(got.map(|g| files_of(&g).len()).map_err(|e| e.message), Ok(visible), "可见 {visible} 页、隐藏 {hidden} 页"),
            0 => assert!(got.unwrap_err().message.contains("一页都没有"), "一页都看不见"),
            _ => assert!(got.unwrap_err().message.contains("一次最多导 200 页"), "可见 {visible} 页"),
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn b236_组合套0到40层_32层以内照画_再深列出来() {
    let d = root("b236-deep");
    let mut s = session(&d);
    let at = [838_200, 3_000_000, 6_000_000, 900_000];
    let slides: Vec<Slide> = (0..=40)
        .map(|depth| {
            let mut xml = rect(at, "FF00FF");
            for _ in 0..depth {
                xml = group([0, 0, SW, SH], (0, 0), "", &xml);
            }
            slide("", &(rect([100_000, 100_000, 500_000, 500_000], "0000FF") + &xml), "", false)
        })
        .collect();
    let src = d.join("深.pptx");
    write_deck(&src, &Deck::new(slides));
    let got = s.docs_import(&src, None, 1, &Reporter::silent()).unwrap();
    let missing = strings(&got.data["missing"]);
    for (depth, f) in files_of(&got).iter().enumerate() {
        let (inside, _) = ink_in_out(&png_at(f), [255, 0, 255], 90, on_page(at, 3.0));
        let deep = missing.iter().any(|m| m.starts_with(&format!("第 {} 页的", depth + 1)) && m.contains("套得太深的组合"));
        if depth <= 32 {
            assert!(inside > 100 && !deep, "套 {depth} 层：该照画（{inside}），不该说太深（{deep}）");
        } else {
            assert!(inside == 0 && deep, "套 {depth} 层：不该画（{inside}），该列成太深（{deep}）");
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}


type Lay = (bool, Us, f64);

fn lay_ops(s: &Session, lays: &[Lay]) -> Vec<Op> {
    let main = s.project().tracks[yunxin_core::main_index(s.project()).unwrap()].id.clone();
    let mut t: Us = 0;
    lays.iter()
        .enumerate()
        .map(|(i, &(video, len, speed))| {
            let mut c = if video {
                Clip::new(Id::default(), Source::Video { path: format!("v{i}.mp4"), duration: Some(60_000_000) }, t, 1_000_000, 1_000_000 + len)
            } else {
                Clip::new(Id::default(), Source::Image { path: format!("i{i}.png") }, t, 0, len)
            };
            c.speed = Speed::Constant(speed);
            t = c.end();
            Op::AddClip { track: main.clone(), clip: c }
        })
        .collect()
}

type InsertCase = (Vec<Lay>, Us, Us, usize);

fn random_case(g: &mut Rng) -> InsertCase {
    let lays: Vec<Lay> = (0..g.range(0, 3))
        .map(|_| {
            let video = g.chance(60);
            let speed = if video && g.chance(50) { g.pick(&[0.1, 0.25, 0.3, 0.5, 1.5, 2.0, 3.0]) } else { 1.0 };
            (video, g.pick(&[1_000_000, 2_000_000, 1_234_567, 333_333, 5_000_000]), speed)
        })
        .collect();
    let lens: Vec<Us> = lays.iter().map(|l| (l.1 as f64 / l.2).round() as Us).collect();
    let starts: Vec<Us> = lens.iter().scan(0, |t, l| { let s = *t; *t += l; Some(s) }).collect();
    let end: Us = lens.iter().sum();
    let at = match g.below(5) {
        0 => g.range(-3_000_000, -1),
        1 if !lens.is_empty() => { let i = g.below(lens.len() as u64) as usize; starts[i] + g.range(1, (lens[i] - 1).max(1)) }
        2 if !lens.is_empty() => g.pick(&starts),
        3 => end + g.range(0, 2_000_000),
        _ => g.range(0, end + 1),
    };
    (lays, at, g.pick(&[1, 33_333, 1_000_000, 3_000_000, 600_000_000]), g.range(1, 3) as usize)
}

fn insert_cases(seed: u64, first: &[InsertCase], check: &dyn Fn(&yunxin_core::Project, usize, Us, &yunxin_engine::Reply, &yunxin_core::Project) -> Vec<String>) -> Vec<String> {
    let d = root(&format!("insert-{seed}"));
    let mut s = session(&d);
    let r = Reporter::silent();
    let srcs: Vec<PathBuf> = (1..=3)
        .map(|n| {
            let f = d.join(format!("讲稿{n}.pdf"));
            std::fs::write(&f, pdf(&(0..n).map(|i| ("/MediaBox [0 0 300 400]".to_string(), format!("0.{i} 0.5 0.5 rg 0 0 300 400 re f"))).collect::<Vec<_>>())).unwrap();
            f
        })
        .collect();
    let mut g = Rng::new(seed);
    let mut cases: Vec<InsertCase> = first.to_vec();
    cases.extend((0..60).map(|_| random_case(&mut g)));
    let mut found = Vec::new();
    for (case, (lays, at, per, n)) in cases.iter().enumerate() {
        let ops = lay_ops(&s, lays);
        if !ops.is_empty() {
            s.apply(&ops, "摆好").unwrap();
        }
        let p = s.project().clone();
        let before = serde_json::to_string(&p).unwrap();
        let ctx = format!("第 {case} 组（种子 {seed}）主轨 (视频?, 素材长, 倍速)={lays:?}，at={at}，每页 {per}，{n} 页");
        let got = s.docs_import(&srcs[n - 1], Some(*at), *per, &r).unwrap_or_else(|e| panic!("{ctx}：{}", e.message));
        let mut problems = check(&p, *n, *per, &got, s.project());
        s.undo().unwrap();
        if serde_json::to_string(s.project()).unwrap() != before {
            problems.push("撤销以后跟导入前不一样".into());
        }
        if !problems.is_empty() {
            found.push(format!("{ctx}：{}", problems.join("；")));
        }
        if !ops.is_empty() {
            s.undo().unwrap();
        }
    }
    drop(s);
    std::fs::remove_dir_all(&d).unwrap();
    found
}

fn main_clips(p: &yunxin_core::Project) -> Vec<Clip> {
    let mut v = p.tracks[yunxin_core::main_index(p).unwrap()].clips.clone();
    v.sort_by_key(|c| c.start);
    v
}
fn page_no(c: &Clip) -> Option<usize> {
    let p = c.source.path().filter(|p| p.starts_with("assets/文档/"))?;
    p.rsplit('/').next()?.strip_prefix('p')?.split('.').next()?.parse().ok()
}

#[test]
fn 插进主轨_原片段不少_每页总长对_不重叠不为负_撤销逐字节回原样() {
    let found = insert_cases(2400, &[], &|before, n, per, _, after| {
        let mut problems = Vec::new();
        let clips = main_clips(after);
        for i in 1..=n {
            let total: Us = clips.iter().filter(|c| page_no(c) == Some(i)).map(|c| c.len()).sum();
            if total != per {
                problems.push(format!("第 {i} 页在主轨上一共 {total}，要 {per}"));
            }
        }
        for w in clips.windows(2) {
            if w[0].end() > w[1].start {
                problems.push(format!("主轨片段重叠：{}–{} 和 {}–{}", w[0].start, w[0].end(), w[1].start, w[1].end()));
            }
        }
        if clips.iter().any(|c| c.start < 0) {
            problems.push("有片段从负的时间开始".into());
        }
        let (old, now): (Us, Us) = (main_clips(before).iter().map(|c| c.len()).sum(), clips.iter().filter(|c| page_no(c).is_none()).map(|c| c.len()).sum());
        if old != now {
            problems.push(format!("原来的片段总长变了：{old} → {now}"));
        }
        problems
    });
    assert!(found.is_empty(), "{} 组不对：\n{}", found.len(), found.join("\n"));
}

#[test]
fn 插进主轨_页按页序各是一整段首尾相接_中间不夹东西() {
    let found = insert_cases(2402, &[(vec![(true, 1_000_000, 0.5)], 333_333, 3_000_000, 2)], &|_, n, _, _, after| {
        let clips = main_clips(after);
        let seq: Vec<(Option<usize>, Us, Us)> = clips.iter().map(|c| (page_no(c), c.start, c.end())).collect();
        let pages: Vec<&(Option<usize>, Us, Us)> = seq.iter().filter(|c| c.0.is_some()).collect();
        let order: Vec<usize> = pages.iter().map(|c| c.0.unwrap()).collect();
        let joined = pages.windows(2).all(|w| w[0].2 == w[1].1);
        let between = match (pages.first(), pages.last()) {
            (Some(a), Some(b)) => seq.iter().filter(|c| c.0.is_none() && c.1 < b.2 && c.2 > a.1).count(),
            _ => 0,
        };
        if order == (1..=n).collect::<Vec<_>>() && joined && between == 0 {
            vec![]
        } else {
            vec![format!("主轨上（第几页, 起, 止）依次是 {:?}", seq.iter().filter(|c| pages.first().is_some_and(|a| c.2 > a.1 - 10) && pages.last().is_some_and(|b| c.1 < b.2 + 10)).collect::<Vec<_>>())]
        }
    });
    assert!(found.is_empty(), "{} 组不对：\n{}", found.len(), found.join("\n"));
}

#[test]
fn 回话里的clips正好是放上去的页_按页序() {
    let found = insert_cases(2401, &[(vec![(false, 5_000_000, 1.0)], 1_000_000, 3_000_000, 2)], &|_, _, _, got, after| {
        let clips = main_clips(after);
        let mut pages: Vec<&Clip> = clips.iter().filter(|c| page_no(c).is_some()).collect();
        pages.sort_by_key(|c| (page_no(c), c.start));
        pages.dedup_by_key(|c| page_no(c));
        let pages: Vec<String> = pages.iter().map(|c| c.id.to_string()).collect();
        let said = strings(&got.data["clips"]);
        if said == pages {
            return vec![];
        }
        let extra: Vec<String> = said.iter().filter(|id| !pages.contains(id)).map(|id| format!("{id}={:?}", clips.iter().find(|c| c.id.as_str() == id).map(|c| (c.start, c.end(), c.source.path().unwrap_or("").to_string())))).collect();
        vec![format!("data.clips={said:?}，主轨上的页={pages:?}，多出来的 {extra:?}")]
    });
    assert!(found.is_empty(), "{} 组不对：\n{}", found.len(), found.join("\n"));
}


#[test]
fn pdf_任意页框和转角_方向和大小都对() {
    let d = root("pdf-rot");
    let mut s = session(&d);
    let mut g = Rng::new(2500);
    let mut pages = Vec::new();
    let mut spec = Vec::new();
    for _ in 0..40 {
        let rot = g.pick(&[0, 90, 180, 270, -90, -270, 450, 360, 720]);
        let (bw, bh) = (g.range(60, 1400), g.range(60, 1400));
        let (bx, by) = (g.range(-500, 500), g.range(-500, 500));
        let crop = g.chance(50);
        let attrs = if crop { format!("/MediaBox [{} {} {} {}] /CropBox [{bx} {by} {} {}] /Rotate {rot}", bx - 50, by - 50, bx + bw + 50, by + bh + 50, bx + bw, by + bh) } else { format!("/MediaBox [{bx} {by} {} {}] /Rotate {rot}", bx + bw, by + bh) };
        let (qw, qh) = (bw as f64 / 4.0, bh as f64 / 4.0);
        let content = format!(
            "0 0 0 rg {} {} {} {} re f 1 1 1 rg {bx} {by} {bw} {bh} re f 1 0 0 rg {bx} {} {qw} {qh} re f 0 0 1 rg {} {by} {qw} {qh} re f",
            bx - 50, by - 50, bw + 100, bh + 100,
            by as f64 + 3.0 * qh, bx as f64 + 3.0 * qw
        );
        pages.push((attrs, content));
        spec.push((rot, bw, bh, bx, by, crop));
    }
    let src = d.join("转.pdf");
    std::fs::write(&src, pdf(&pages)).unwrap();
    let got = s.docs_import(&src, None, 1, &Reporter::silent()).unwrap();
    for (i, f) in files_of(&got).iter().enumerate() {
        let (rot, bw, bh, ..) = spec[i];
        let img = png_at(f);
        let r = (rot as i64).rem_euclid(360);
        let (vw, vh) = if r % 180 == 90 { (bh as f64, bw as f64) } else { (bw as f64, bh as f64) };
        let ctx = format!("第 {} 页（种子 2500）{:?}", i + 1, spec[i]);
        dims_ok((img.0, img.1), (vw, vh), 1080).unwrap_or_else(|e| panic!("{ctx}：{e}"));
        let (w, h) = (img.0, img.1);
        let corner = |k: usize| match k % 4 {
            0 => px(&img, w / 8, h / 8),
            1 => px(&img, w - 1 - w / 8, h / 8),
            2 => px(&img, w - 1 - w / 8, h - 1 - h / 8),
            _ => px(&img, w / 8, h - 1 - h / 8),
        };
        let red_at = (r / 90) as usize;
        let got_corners: Vec<[u8; 3]> = (0..4).map(corner).collect();
        assert!(near(corner(red_at), [255, 0, 0], 8), "{ctx}：红块该在第 {red_at} 个角，四个角 {got_corners:?}");
        assert!(near(corner(red_at + 2), [0, 0, 255], 8), "{ctx}：蓝块该在对角，四个角 {got_corners:?}");
        assert!(near(corner(red_at + 1), [255, 255, 255], 8) && near(corner(red_at + 3), [255, 255, 255], 8), "{ctx}：另两个角该是白的，四个角 {got_corners:?}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn pdf_图正好是页框那块_四条边都是页面的颜色() {
    let d = root("pdf-edge");
    let mut s = session(&d);
    let mut g = Rng::new(2501);
    let mut spec: Vec<(i64, i64, i64, i64, i64, bool)> = vec![(0, 64, 444, 0, 0, false)];
    for _ in 0..40 {
        let tall = g.chance(50);
        let (a, b) = (g.range(40, 300), g.range(300, 1400));
        let (bw, bh) = if tall { (a, b) } else { (b, a) };
        spec.push((g.pick(&[0, 90, 180, 270]), bw, bh, g.range(-300, 300), g.range(-300, 300), g.chance(50)));
    }
    let pages: Vec<(String, String)> = spec
        .iter()
        .map(|&(rot, bw, bh, bx, by, crop)| {
            let attrs = if crop { format!("/MediaBox [{} {} {} {}] /CropBox [{bx} {by} {} {}] /Rotate {rot}", bx - 50, by - 50, bx + bw + 50, by + bh + 50, bx + bw, by + bh) } else { format!("/MediaBox [{bx} {by} {} {}] /Rotate {rot}", bx + bw, by + bh) };
            (attrs, format!("0 0 0 rg {} {} {} {} re f 1 0 0 rg {bx} {by} {bw} {bh} re f", bx - 50, by - 50, bw + 100, bh + 100))
        })
        .collect();
    let src = d.join("边.pdf");
    std::fs::write(&src, pdf(&pages)).unwrap();
    let got = s.docs_import(&src, None, 1, &Reporter::silent()).unwrap();
    let mut found = Vec::new();
    for (i, f) in files_of(&got).iter().enumerate() {
        let img = png_at(f);
        let (w, h) = (img.0, img.1);
        let edge: Vec<(u32, u32)> = (0..w).flat_map(|x| [(x, 0), (x, h - 1)]).chain((0..h).flat_map(|y| [(0, y), (w - 1, y)])).collect();
        let bad: Vec<(u32, u32, [u8; 3])> = edge.into_iter().map(|(x, y)| (x, y, px(&img, x, y))).filter(|p| !near(p.2, [255, 0, 0], 127)).collect();
        if !bad.is_empty() {
            let rows: BTreeSet<u32> = bad.iter().map(|b| b.1).collect();
            found.push(format!("第 {} 页（种子 2501）(转角, 宽, 高, x, y, 有 CropBox)={:?} 画成 {w}×{h}：{} 个边上的像素不是红的，比如 {:?}，在第 {:?} 行", i + 1, spec[i], bad.len(), bad[0], rows.iter().take(4).collect::<Vec<_>>()));
        }
    }
    assert!(found.is_empty(), "{} 页不对：\n{}", found.len(), found.join("\n"));
    std::fs::remove_dir_all(&d).unwrap();
}


fn jpeg(tools: &yunxin_media::Tools, dir: &Path, rgb: u32, (w, h): (u32, u32)) -> Vec<u8> {
    let f = dir.join(format!("j{rgb:06x}-{w}x{h}.jpg"));
    let ok = std::process::Command::new(&tools.ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i", &format!("color=c=0x{rgb:06x}:s={w}x{h}"), "-frames:v", "1"])
        .arg(&f)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg 没做出 JPEG");
    std::fs::read(f).unwrap()
}

#[test]
fn 导出的ppt再导回来_每页原样() {
    let d = root("roundtrip");
    let mut s = session(&d);
    let tools = s.tools().unwrap();
    let r = Reporter::silent();
    let shapes = [(1920, 1080), (1080, 1920), (64, 4096), (4096, 64), (100, 100), (1440, 1080)];
    let colors = [0xff0000u32, 0x00ff00, 0x0000ff, 0x808080];
    let jpegs: Vec<Vec<Vec<u8>>> = shapes.iter().map(|sh| colors.iter().map(|c| jpeg(&tools, &d, *c, *sh)).collect()).collect();
    let words = ["片段一", "a&b<c>\"d'", "", "多\n行", "  空格  ", "emoji😀", "第 3 页"];
    let mut g = Rng::new(2600);
    for case in 0..16 {
        let k = g.below(shapes.len() as u64) as usize;
        let n = g.range(1, 12) as usize;
        let pages: Vec<(Vec<u8>, u32, u32, String)> = (0..n).map(|i| (jpegs[k][i % 4].clone(), shapes[k].0, shapes[k].1, g.pick(&words).to_string())).collect();
        let title = g.pick(&words);
        let src = d.join(format!("回{case}.pptx"));
        write_zip(&src, &yunxin_engine::slides::pptx_parts(&pages, title));
        let ctx = format!("第 {case} 组（种子 2600）{n} 页 {:?}，标题 {title:?}", shapes[k]);
        let got = s.docs_import(&src, None, 1, &r).unwrap_or_else(|e| panic!("{ctx}：{}", e.message));
        let files = files_of(&got);
        assert_eq!(files.len(), n, "{ctx}");
        for (i, f) in files.iter().enumerate() {
            assert!(f.ends_with(&format!("p{:03}.jpeg", i + 1)), "{ctx}：第 {} 页不是原图拷出来的：{f}", i + 1);
            assert!(std::fs::read(f).unwrap() == pages[i].0, "{ctx}：第 {} 页的字节变了", i + 1);
        }
        assert_eq!(got.data["missing"], json!([]), "{ctx}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}


#[test]
fn b232_带动画的页都说动画没带过来_整页图的也一样() {
    let d = root("b232-anim");
    let mut s = session(&d);
    let pic_png = png_bytes(&d, [10, 200, 30], (64, 36));
    let mut sl = Kind::Pic.slide(1, false);
    sl.xml = sl.xml.replace("</p:cSld>", &format!("</p:cSld>{ANIM}"));
    let mut deck = Deck::new(vec![sl, Kind::TextAnim.slide(2, false)]);
    deck.files.push(("ppt/media/pic.png".into(), pic_png));
    let src = d.join("动.pptx");
    write_deck(&src, &deck);
    let got = s.docs_import(&src, None, 1, &Reporter::silent()).unwrap();
    let missing = strings(&got.data["missing"]);
    for page in [1, 2] {
        assert!(missing.iter().any(|m| m.starts_with(&format!("第 {page} 页的")) && m.contains("动画")), "第 {page} 页带动画，没带过来里没说：{missing:?}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn b236_整页图坏了_导进来的每页都读得出画面() {
    let d = root("b236-badpic");
    let mut s = session(&d);
    let good = png_bytes(&d, [10, 200, 30], (64, 36));
    let mut g = Rng::new(2365);
    let mut found = Vec::new();
    for case in 0..6 {
        let bad: Vec<u8> = if case == 0 { header("png", 64, 36, &[7; 32]) } else { (0..g.range(0, 200)).map(|_| g.below(256) as u8).collect() };
        let mut s2 = Kind::Pic.slide(2, false);
        s2.rels[1].2 = "../media/bad.png".into();
        let mut deck = Deck::new(vec![Kind::Pic.slide(1, false), s2]);
        deck.files.push(("ppt/media/pic.png".into(), good.clone()));
        deck.files.push(("ppt/media/bad.png".into(), bad.clone()));
        let src = d.join(format!("坏{case}.pptx"));
        write_deck(&src, &deck);
        let before = tree(&d);
        let result = s.docs_import(&src, Some(0), 1, &Reporter::silent());
        if let Ok(got) = result {
            let tools = s.tools().unwrap();
            for (i, rel) in strings(&got.data["pages"]).iter().enumerate() {
                let frame = yunxin_media::Source::open(&tools, &s.abs(rel)).and_then(|m| m.frame_at(0.0, &yunxin_media::FrameOpts::rgba(16, 16)));
                if frame.is_err() {
                    found.push(format!("第 {case} 组（种子 2365）坏图 {} 字节：第 {} 页 {rel} 读不出画面，却导进来了", bad.len(), i + 1));
                }
            }
        } else {
            assert_eq!(tree(&d), before);
            assert!(main_clips(s.project()).is_empty());
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn 同名同大小内容变了_再导拿到新内容() {
    let d = root("cache-key");
    let mut s = session(&d);
    let r = Reporter::silent();
    let page = |rgb: &str| pdf(&[("/MediaBox [0 0 300 400]".into(), format!("%{}\n{rgb} rg 0 0 300 400 re f\n%{}", "x".repeat(100_000), "y".repeat(200_000)))]);
    let (red, green) = (page("1 0 0"), page("0 1 0"));
    assert_eq!(red.len(), green.len());
    let src = d.join("讲稿.pdf");
    std::fs::write(&src, &red).unwrap();
    let first = s.docs_import(&src, None, 1, &r).unwrap();
    assert_eq!(px(&png_at(&files_of(&first)[0]), 540, 720), [255, 0, 0]);
    std::fs::write(&src, &green).unwrap();
    let again = s.docs_import(&src, None, 1, &r).unwrap();
    let got = px(&png_at(&files_of(&again)[0]), 540, 720);
    assert_eq!(got, [0, 255, 0], "文件内容变了（红 → 绿），再导拿到的还是 {got:?}（cached={}）", again.data["cached"]);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn pptx_隐藏页和母版布尔值_继承图片按来源关系表_混排有提醒() {
    let d = root("pptx-layout");
    let mut s = session(&d);
    let mut hidden = Kind::Only("chart").slide(1, true);
    hidden.xml = hidden.xml.replace(r#"show="0""#, r#"show="false""#);
    let mut shown = Kind::Text.slide(2, false);
    shown.xml = shown.xml.replace("<p:sld ", r#"<p:sld showMasterSp="false" "#)
        .replace("</a:p>", r#"<a:r><a:rPr i="1" u="sng"/><a:t>标记</a:t></a:r></a:p>"#);
    let mut deck = Deck::new(vec![hidden, shown, Kind::Text.slide(3, false)]);
    deck.files.push(("ppt/media/pic.png".into(), png_bytes(&d, [255, 0, 0], (32, 18))));
    deck.files.push(("ppt/media/banner.png".into(), png_bytes(&d, [0, 255, 0], (32, 18))));
    let mut xml = parts(&deck);
    for (path, data) in &mut xml {
        if path == "ppt/slideLayouts/slideLayout1.xml" {
            *data = String::from_utf8(data.clone()).unwrap().replacen("</p:spPr>", r#"<a:blipFill><a:blip r:embed="rId2"/></a:blipFill></p:spPr>"#, 1).into_bytes();
        } else if path == "ppt/slideLayouts/_rels/slideLayout1.xml.rels" {
            *data = rels_xml(&[rel("rId1", "slideMaster", "../slideMasters/slideMaster1.xml"), rel("rId2", "image", "../media/banner.png")]).into_bytes();
        }
    }
    let src = d.join("布尔.pptx");
    write_zip(&src, &xml);
    let got = s.docs_import(&src, None, 1, &Reporter::silent()).unwrap();
    let pages = files_of(&got);
    assert_eq!(pages.len(), 2);
    let first = png_at(&pages[0]);
    assert_eq!(px(&first, 160, 100), [0, 255, 0]);
    assert_eq!(px(&first, 960, 1070), [255; 3]);
    assert_eq!(px(&png_at(&pages[1]), 960, 1070), [192, 0, 0]);
    let missing = strings(&got.data["missing"]);
    assert_eq!(missing.len(), 1);
    assert!(missing[0].starts_with("第 2 页的") && missing[0].contains("斜体") && missing[0].contains("下划线"));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn pptx_分节引用不算页_主列表缺关系整份拒绝() {
    let d = root("sections");
    let mut s = session(&d);
    let src = d.join("分节.pptx");
    let mut xml = parts(&Deck::new(vec![Kind::Text.slide(1, false), Kind::Text.slide(2, false)]));
    let idx = xml.iter().position(|(name, _)| name == "ppt/presentation.xml").unwrap();
    let pres = String::from_utf8(xml[idx].1.clone()).unwrap().replace("</p:presentation>",
        r#"<p:extLst><p:ext><p14:sectionLst xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main"><p14:section><p14:sldIdLst><p14:sldId id="256"/></p14:sldIdLst></p14:section></p14:sectionLst></p:ext></p:extLst></p:presentation>"#);
    xml[idx].1 = pres.as_bytes().to_vec();
    write_zip(&src, &xml);
    let r = Reporter::silent();
    assert_eq!(files_of(&s.docs_import(&src, None, 1, &r).unwrap()).len(), 2);
    xml[idx].1 = pres.replace(r#"r:id="rId11""#, r#"r:id="rId999""#).into_bytes();
    write_zip(&src, &xml);
    assert!(s.docs_import(&src, Some(0), 1, &r).unwrap_err().message.contains("第 2 页"));
    assert!(main_clips(s.project()).is_empty());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn pptx_背景画不了不导空白页_缺页的缓存不能入轨() {
    let d = root("pptx-incomplete");
    let mut s = session(&d);
    let src = d.join("背景.pptx");
    let bg = r#"<p:bgPr><a:blipFill><a:blip r:embed="rId2"/></a:blipFill></p:bgPr>"#;
    let mut deck = Deck::new(vec![Kind::Text.slide(1, false), slide(bg, "", "", false)]);
    let r = Reporter::silent();
    for mime in ["", "png", "gif", "jpeg", "webp"] {
        if !mime.is_empty() {
            deck.files = vec![("ppt/media/pic.png".into(), header(mime, 20, 20, &[0; 20]))];
        }
        write_deck(&src, &deck);
        let err = s.docs_import(&src, Some(0), 1, &r).unwrap_err();
        assert!(err.message.contains("第 2 页") && err.message.contains("图片"), "{}", err.message);
        assert!(main_clips(s.project()).is_empty());
        assert_eq!(std::fs::read_dir(s.abs("assets/文档")).unwrap().count(), 0);
    }
    deck.files[0].1 = png_bytes(&d, [0, 255, 0], (32, 18));
    write_deck(&src, &deck);
    let got = s.docs_import(&src, None, 1, &r).unwrap();
    let pages = files_of(&got);
    std::fs::remove_file(&pages[1]).unwrap();
    let rebuilt = s.docs_import(&src, Some(0), 1, &r).unwrap();
    assert_eq!(rebuilt.data["cached"], false);
    assert_eq!(main_clips(s.project()).len(), 2);
    let replaced = files_of(&rebuilt);
    assert_ne!(replaced[0], pages[0]);
    assert_eq!(px(&png_at(&replaced[1]), 960, 540), [0, 255, 0]);
    let again = s.docs_import(&src, None, 1, &r).unwrap();
    assert_eq!(again.data["cached"], true);
    assert_eq!(files_of(&again), replaced);
    assert!(Path::new(&pages[0]).is_file());
    std::fs::remove_dir_all(&d).unwrap();
}
