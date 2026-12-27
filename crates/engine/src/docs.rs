
use crate::session::{io_err, oops, Reply, Session};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use yunxin_core::{secs, to_secs, Clip, Id, Op, Reporter, Result, Source, Us};

mod pptx;

pub const DOC_EXT: [&str; 6] = ["pdf", "pptx", "ppsx", "ppt", "pps", "key"];
pub const PER_PAGE: Us = 3_000_000;
pub const MAX_PAGES: usize = 200;
const MAX_SIDE: u32 = 4096;
const COVER: f64 = 0.97;
const TO_PDF: &str = "请在 PowerPoint、WPS 或 Keynote 里「导出为 PDF」，再把 PDF 导进来（每页一张图，跟原样一模一样）";

pub fn is_doc(p: &Path) -> bool {
    ext_of(p).is_some_and(|e| DOC_EXT.contains(&e.as_str()))
}

fn ext_of(p: &Path) -> Option<String> {
    p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase)
}

fn page_px(vw: f64, vh: f64, short: u32) -> (u32, u32) {
    let mut s = short as f64 / vw.min(vh);
    if vw.max(vh) * s > MAX_SIDE as f64 {
        s = MAX_SIDE as f64 / vw.max(vh);
    }
    (((vw * s).round() as u32).max(1), ((vh * s).round() as u32).max(1))
}

fn page_transform(rot: i32, b: [f64; 4], sx: f64, sy: f64) -> [f64; 6] {
    let [bx, by, bw, bh] = b;
    match rot.rem_euclid(360) {
        90 => [0.0, -sy, sx, 0.0, -sx * by, sy * (bw + bx)],
        180 => [-sx, 0.0, 0.0, -sy, sx * (bw + bx), sy * (bh + by)],
        270 => [0.0, sy, -sx, 0.0, sx * (bh + by), -sy * bx],
        _ => [sx, 0.0, 0.0, sy, -sx * bx, -sy * by],
    }
}

#[cfg(target_os = "macos")]
pub(crate) mod cg {
    use std::ffi::{c_char, c_void};
    pub type Ref = *const c_void;
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct Rect {
        pub x: f64,
        pub y: f64,
        pub w: f64,
        pub h: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Affine {
        pub a: f64,
        pub b: f64,
        pub c: f64,
        pub d: f64,
        pub tx: f64,
        pub ty: f64,
    }
    pub const CROP_BOX: i32 = 1;
    pub const PREMULTIPLIED_LAST: u32 = 1;
    pub const HIGH: i32 = 3;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        pub fn CFURLCreateFromFileSystemRepresentation(alloc: Ref, buf: *const u8, len: isize, is_dir: u8) -> Ref;
        pub fn CFRelease(cf: Ref);
        pub fn CFDataCreate(alloc: Ref, bytes: *const u8, len: isize) -> Ref;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        pub static kCGColorSpaceSRGB: Ref;
        pub fn CGPDFDocumentCreateWithURL(url: Ref) -> Ref;
        pub fn CGPDFDocumentIsUnlocked(doc: Ref) -> bool;
        pub fn CGPDFDocumentUnlockWithPassword(doc: Ref, password: *const c_char) -> bool;
        pub fn CGPDFDocumentGetNumberOfPages(doc: Ref) -> usize;
        pub fn CGPDFDocumentGetPage(doc: Ref, n: usize) -> Ref;
        pub fn CGPDFDocumentRelease(doc: Ref);
        pub fn CGPDFPageGetBoxRect(page: Ref, box_: i32) -> Rect;
        pub fn CGPDFPageGetRotationAngle(page: Ref) -> i32;
        pub fn CGColorSpaceCreateWithName(name: Ref) -> Ref;
        pub fn CGColorSpaceRelease(cs: Ref);
        pub fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bits: usize, row: usize, cs: Ref, info: u32) -> Ref;
        pub fn CGContextRelease(c: Ref);
        pub fn CGContextSetRGBFillColor(c: Ref, r: f64, g: f64, b: f64, a: f64);
        pub fn CGContextFillRect(c: Ref, r: Rect);
        pub fn CGContextSetInterpolationQuality(c: Ref, q: i32);
        pub fn CGContextConcatCTM(c: Ref, t: Affine);
        pub fn CGContextDrawPDFPage(c: Ref, page: Ref);
        pub fn CGPDFContextCreateWithURL(url: Ref, media_box: *const Rect, info: Ref) -> Ref;
        pub fn CGPDFContextClose(c: Ref);
        pub fn CGContextBeginPage(c: Ref, media_box: *const Rect);
        pub fn CGContextEndPage(c: Ref);
        pub fn CGDataProviderCreateWithCFData(data: Ref) -> Ref;
        pub fn CGDataProviderRelease(p: Ref);
        pub fn CGImageCreateWithJPEGDataProvider(p: Ref, decode: *const f64, interpolate: bool, intent: i32) -> Ref;
        pub fn CGImageRelease(i: Ref);
        pub fn CGContextDrawImage(c: Ref, r: Rect, image: Ref);
    }

    pub struct Owned(pub Ref, pub unsafe extern "C" fn(Ref));
    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { (self.1)(self.0) }
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn render_pdf(src: &Path, out: &Path, short: u32, r: &Reporter) -> Result<usize> {
    use cg::*;
    use std::os::unix::ffi::OsStrExt;
    let bytes = src.as_os_str().as_bytes();
    unsafe {
        let url = Owned(CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, 0), CFRelease);
        if url.0.is_null() {
            return Err(oops(format!("路径不对：{}", src.display())));
        }
        let doc = Owned(CGPDFDocumentCreateWithURL(url.0), CGPDFDocumentRelease);
        if doc.0.is_null() {
            return Err(oops("这个 PDF 打不开（文件坏了，或者不是 PDF）"));
        }
        if !CGPDFDocumentIsUnlocked(doc.0) && !CGPDFDocumentUnlockWithPassword(doc.0, c"".as_ptr()) {
            return Err(oops("这个 PDF 有密码：先用「预览」输密码打开，另存一份没密码的再导"));
        }
        let n = CGPDFDocumentGetNumberOfPages(doc.0);
        if n == 0 {
            return Err(oops("这个 PDF 一页都没有"));
        }
        if n > MAX_PAGES {
            return Err(oops(format!("这个 PDF 有 {n} 页，一次最多导 {MAX_PAGES} 页，先拆成几份")));
        }
        let cs = Owned(CGColorSpaceCreateWithName(kCGColorSpaceSRGB), CGColorSpaceRelease);
        for i in 1..=n {
            r.check()?;
            r.report("导入文档", (i - 1) as u64, n as u64, &format!("第 {i} / {n} 页"));
            let page = CGPDFDocumentGetPage(doc.0, i);
            if page.is_null() {
                return Err(oops(format!("PDF 第 {i} 页读不出来")));
            }
            let b = CGPDFPageGetBoxRect(page, CROP_BOX);
            let rot = CGPDFPageGetRotationAngle(page).rem_euclid(360);
            let (bx, by, bw, bh) = (b.x.min(b.x + b.w), b.y.min(b.y + b.h), b.w.abs(), b.h.abs());
            if bw < 1.0 || bh < 1.0 {
                return Err(oops(format!("PDF 第 {i} 页是空的（没有大小）")));
            }
            let (vw, vh) = if rot % 180 == 90 { (bh, bw) } else { (bw, bh) };
            let (w, h) = page_px(vw, vh, short);
            let mut px = vec![0u8; w as usize * h as usize * 4];
            let ctx = Owned(CGBitmapContextCreate(px.as_mut_ptr().cast(), w as usize, h as usize, 8, w as usize * 4, cs.0, PREMULTIPLIED_LAST), CGContextRelease);
            if ctx.0.is_null() {
                return Err(oops(format!("PDF 第 {i} 页画不了（{w}×{h}）")));
            }
            CGContextSetRGBFillColor(ctx.0, 1.0, 1.0, 1.0, 1.0);
            CGContextFillRect(ctx.0, Rect { x: 0.0, y: 0.0, w: w as f64, h: h as f64 });
            CGContextSetInterpolationQuality(ctx.0, HIGH);
            let [a, b, c, d, tx, ty] = page_transform(rot, [bx, by, bw, bh], w as f64 / vw, h as f64 / vh);
            CGContextConcatCTM(ctx.0, Affine { a, b, c, d, tx, ty });
            CGContextDrawPDFPage(ctx.0, page);
            drop(ctx);
            yunxin_render::harness::write_png(&out.join(format!("p{i:03}.png")), w, h, &px).map_err(|e| io_err(format!("存不了 PDF 第 {i} 页"), e))?;
        }
        Ok(n)
    }
}

#[cfg(not(target_os = "macos"))]
fn render_pdf(_: &Path, _: &Path, _: u32, _: &Reporter) -> Result<usize> {
    Err(oops("这个系统上还不能导入 PDF"))
}

fn resolve(base: &str, target: &str) -> String {
    let mut parts: Vec<&str> = if target.starts_with('/') { vec![] } else { base.split('/').filter(|s| !s.is_empty()).collect() };
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn ns_attr<'a>(n: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name && a.namespace().is_some()).map(|a| a.value())
}

fn rels(xml: &str, base: &str) -> Result<std::collections::HashMap<String, String>> {
    let d = roxmltree::Document::parse(xml).map_err(|e| oops(format!("PPT 里的关系表坏了：{e}")))?;
    Ok(d.descendants().filter(|n| n.has_tag_name("Relationship") && n.attribute("TargetMode") != Some("External")).filter_map(|n| Some((n.attribute("Id")?.to_string(), resolve(base, n.attribute("Target")?)))).collect())
}

fn slide_picture(d: &roxmltree::Document, rels: &std::collections::HashMap<String, String>, (sw, sh): (f64, f64)) -> Option<String> {
    let tree = d.descendants().find(|n| n.has_tag_name("spTree"))?;
    let has_text = |n: roxmltree::Node| n.descendants().any(|t| t.tag_name().name() == "t" && t.text().is_some_and(|s| !s.trim().is_empty()));
    let mut pics = Vec::new();
    for n in tree.children().filter(|n| n.is_element()) {
        match n.tag_name().name() {
            "nvGrpSpPr" | "grpSpPr" | "extLst" => {}
            "pic" => pics.push(n),
            "sp" if n.descendants().any(|x| x.tag_name().name() == "ph") && !has_text(n) => {}
            _ => return None,
        }
    }
    let &[pic] = pics.as_slice() else { return None };
    let media = ["videoFile", "audioFile", "quickTimeFile"];
    let cropped = |x: roxmltree::Node| x.tag_name().name() == "srcRect" && ["l", "t", "r", "b"].iter().any(|k| x.attribute(*k).is_some_and(|v| v != "0"));
    if pptx::hidden(pic) || pic.descendants().any(|x| media.contains(&x.tag_name().name()) || cropped(x)) {
        return None;
    }
    let num = |n: Option<roxmltree::Node>, k: &str| n.and_then(|n| n.attribute(k)).and_then(|v| v.parse::<f64>().ok());
    let off = pic.descendants().find(|x| x.tag_name().name() == "off");
    let ext = pic.descendants().find(|x| x.tag_name().name() == "ext" && x.attribute("cx").is_some());
    let (Some(x), Some(y), Some(w), Some(h)) = (num(off, "x"), num(off, "y"), num(ext, "cx"), num(ext, "cy")) else { return None };
    let cover = ((x + w).min(sw) - x.max(0.0)).max(0.0) * ((y + h).min(sh) - y.max(0.0)).max(0.0) / (sw * sh);
    let blip = pic.descendants().find(|x| x.tag_name().name() == "blip").and_then(|b| ns_attr(b, "embed"));
    let target = blip.and_then(|id| rels.get(id)).cloned();
    let image = ["png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "webp", "heic"];
    target.filter(|t| cover >= COVER && ext_of(Path::new(t)).is_some_and(|e| image.contains(&e.as_str())))
}

fn read_pptx(src: &Path, out: &Path, short: u32, font_dirs: &[PathBuf], tools: &yunxin_media::Tools, r: &Reporter) -> Result<usize> {
    let file = std::fs::File::open(src).map_err(|e| io_err(format!("打不开 {}", src.display()), e))?;
    let mut z = zip::ZipArchive::new(file).map_err(|_| oops("这个 PPT 打不开（文件坏了，或者不是 .pptx）"))?;
    let text = pptx::text;
    let pres = text(&mut z, "ppt/presentation.xml")?;
    let order = rels(&text(&mut z, "ppt/_rels/presentation.xml.rels")?, "ppt")?;
    let d = roxmltree::Document::parse(&pres).map_err(|e| oops(format!("PPT 的目录坏了：{e}")))?;
    let size = d.descendants().find(|n| n.has_tag_name("sldSz")).and_then(|n| Some((n.attribute("cx")?.parse::<f64>().ok()?, n.attribute("cy")?.parse::<f64>().ok()?)));
    let (sw, sh) = size.filter(|s| s.0 > 0.0 && s.1 > 0.0).unwrap_or((12_192_000.0, 6_858_000.0));
    let slides = d.root_element().children().filter(|n| n.has_tag_name("sldIdLst"))
        .flat_map(|list| list.children().filter(|n| n.has_tag_name("sldId")));
    let mut pages = Vec::new();
    for (i, entry) in slides.enumerate() {
        r.check()?;
        let path = ns_attr(entry, "id").and_then(|id| order.get(id)).ok_or_else(|| oops(format!("PPT 的目录里找不到第 {} 页", i + 1)))?;
        let xml = text(&mut z, path)?;
        let sd = roxmltree::Document::parse(&xml).map_err(|e| oops(format!("PPT 第 {} 页坏了：{e}", i + 1)))?;
        if pptx::yes(sd.root_element(), "show") == Some(false) {
            continue;
        }
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        let srels = text(&mut z, &format!("{dir}/_rels/{name}.rels")).and_then(|x| rels(&x, dir)).unwrap_or_default();
        let animated = sd.root_element().children().filter(|n| n.has_tag_name("timing")).any(|t| {
            t.descendants().any(|c| c.has_tag_name("cTn") && c.attribute("presetClass").is_some())
        });
        pages.push((i + 1, path, slide_picture(&sd, &srels, (sw, sh)), animated));
    }
    if pages.is_empty() {
        return Err(oops("这个 PPT 一页都没有"));
    }
    if pages.len() > MAX_PAGES {
        return Err(oops(format!("这个 PPT 有 {} 页，一次最多导 {MAX_PAGES} 页，先拆成几份", pages.len())));
    }
    let px = page_px(sw, sh, short);
    let mut deck = pptx::Deck::new(z, (sw, sh), pres, font_dirs, tools, out);
    let (mut bad, mut missing): (Vec<(usize, String)>, Vec<String>) = (Vec::new(), Vec::new());
    for (i, (no, path, pic, animated)) in pages.iter().enumerate() {
        r.check()?;
        r.report("导入文档", i as u64, pages.len() as u64, &format!("第 {} / {} 页", i + 1, pages.len()));
        let draw = bad.is_empty();
        let mut lost = match pic {
            Some(p) if draw => {
                let bytes = pptx::bytes(&mut deck.z, p, pptx::MAX_MEDIA)?;
                std::fs::write(out.join(format!("p{:03}.{}", i + 1, ext_of(Path::new(p)).unwrap_or_default())), bytes).map_err(|e| io_err("存不了 PPT 的页", e))?;
                Vec::new()
            }
            Some(_) => continue,
            None => match deck.page(path, px, draw.then(|| out.join(format!("p{:03}.png", i + 1))).as_deref())? {
                Ok(lost) => lost,
                Err(why) => {
                    bad.push((*no, why));
                    continue;
                }
            },
        };
        if *animated {
            lost.push("动画（导进来是不动的）".into());
        }
        if !lost.is_empty() {
            missing.push(format!("第 {no} 页的{}", lost.join("、")));
        }
    }
    if !bad.is_empty() {
        let list: Vec<String> = bad.iter().take(6).map(|b| b.0.to_string()).collect();
        let more = if bad.len() > 6 { format!("等 {} 页", bad.len()) } else { String::new() };
        let mut why: Vec<&str> = Vec::new();
        for (_, w) in &bad {
            if !why.contains(&w.as_str()) {
                why.push(w);
            }
        }
        return Err(oops(format!("这个 PPT 第 {} 页{more}软件画不出来（{}）。{TO_PDF}", list.join("、"), why.join("；"))));
    }
    if !missing.is_empty() {
        std::fs::write(out.join(pptx::MISSING), missing.join("\n")).map_err(|e| io_err("存不了 PPT 的页", e))?;
    }
    Ok(pages.len())
}

fn decode_image(tools: &yunxin_media::Tools, file: &Path) -> Result<(u32, u32)> {
    let image = yunxin_media::Source::open(tools, file).map_err(crate::session::media_err)?;
    let video = image.info().video.as_ref().ok_or_else(|| oops("没有画面"))?;
    let size = video.display_size();
    let px = size.0 as u64 * size.1 as u64;
    if px == 0 || px > pptx::MAX_PX || size.0.max(size.1) > 16_384 {
        return Err(oops("图片尺寸不对或太大"));
    }
    image.frame_at(0.0, &yunxin_media::FrameOpts::rgba(16, 16)).map_err(crate::session::media_err)?;
    Ok(size)
}

fn digest(path: &Path, r: &Reporter) -> Result<[u8; 32]> {
    let err = |e| io_err(format!("读不了 {}", path.display()), e);
    let mut f = std::fs::File::open(path).map_err(err)?;
    let mut h = Sha256::new();
    let mut buf = vec![0; 65536];
    loop {
        r.check()?;
        let n = f.read(&mut buf).map_err(err)?;
        if n == 0 {
            return Ok(h.finalize().into());
        }
        h.update(&buf[..n]);
    }
}

fn pages_in(dir: &Path, made: Option<usize>, tools: &yunxin_media::Tools, r: &Reporter) -> Result<(Vec<String>, (u32, u32), Vec<String>)> {
    let invalid = || oops("文档的页不完整或已被更改");
    let err = |e| io_err("读不了文档的页", e);
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(invalid());
    }
    let marker = dir.join(".pages");
    if made.is_none() && !marker.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() == 32) {
        return Err(invalid());
    }
    let mut names = Vec::new();
    let mut missing = String::new();
    for entry in std::fs::read_dir(dir).map_err(err)? {
        let entry = entry.map_err(err)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('p') || name == pptx::MISSING || name == ".pages" {
            if !entry.file_type().map_err(err)?.is_file() {
                return Err(invalid());
            }
            if name == pptx::MISSING {
                missing = std::fs::read_to_string(entry.path()).map_err(err)?;
            } else if name != ".pages" {
                names.push(name);
            }
        }
    }
    if names.is_empty() || names.len() > MAX_PAGES || made.is_some_and(|n| n != names.len()) {
        return Err(invalid());
    }
    names.sort();
    let mut h = Sha256::new();
    h.update(missing.as_bytes());
    let mut first = (0, 0);
    let mut checked = std::collections::HashSet::new();
    for (i, name) in names.iter().enumerate() {
        let no = i + 1;
        let file = dir.join(name);
        if file.file_stem().and_then(|s| s.to_str()) != Some(&format!("p{no:03}")) {
            return Err(invalid());
        }
        let key = digest(&file, r)?;
        h.update(name.as_bytes());
        h.update(key);
        if !checked.insert((key, ext_of(&file))) {
            continue;
        }
        let size = decode_image(tools, &file).map_err(|e| e.context(format!("第 {no} 页读不出画面：")))?;
        if i == 0 {
            first = size;
        }
    }
    let sum: [u8; 32] = h.finalize().into();
    if made.is_some() {
        std::fs::write(marker, sum).map_err(|e| io_err("存不了文档页校验信息", e))?;
    } else if std::fs::read(marker).map_err(err)? != sum {
        return Err(invalid());
    }
    Ok((names, first, missing.lines().map(String::from).collect()))
}

impl Session {
    pub fn docs_import(&mut self, path: &Path, at: Option<Us>, per_page: Us, r: &Reporter) -> Result<Reply> {
        self.docs_import_with(path, at, per_page, r, |_| Ok(()))
    }

    pub fn docs_import_with(&mut self, path: &Path, at: Option<Us>, per_page: Us, r: &Reporter, ready: impl FnOnce(&[PathBuf]) -> Result<()>) -> Result<Reply> {
        let src = if path.is_absolute() { path.to_path_buf() } else { self.dir.join(path) };
        if !src.is_file() {
            return Err(oops(format!("文件不存在：{}", src.display())));
        }
        let ext = ext_of(&src).unwrap_or_default();
        let pdf = ext == "pdf";
        if !pdf && ext != "pptx" && ext != "ppsx" {
            return Err(oops(match ext.as_str() {
                "ppt" | "pps" => format!("旧版的 .{ext} 读不了。{TO_PDF}"),
                "key" => format!("Keynote 的文件读不了。{TO_PDF}"),
                _ => format!("{} 不是 PDF 或 PPT", src.display()),
            }));
        }
        if per_page <= 0 {
            return Err(oops("每页的时长要大于 0"));
        }
        let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let stem: String = src.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default().chars().take(40).collect();
        let parent = crate::cover::project_dir(&self.dir, "assets/文档")?;
        let key = digest(&src, r)?;
        let hash: String = key.iter().map(|b| format!("{b:02x}")).collect();
        let st = &self.project().stage;
        let short = st.width.min(st.height).clamp(1080, MAX_SIDE);
        let tools = self.tools()?;
        let mut rel_dir = format!("assets/文档/{stem}-{hash}-{short}");
        let mut hit = None;
        for i in 1..=1000 {
            let dir = self.abs(&rel_dir);
            if !dir.try_exists().map_err(|e| io_err("读不了文档目录", e))? {
                break;
            }
            match pages_in(&dir, None, &tools, r) {
                Ok(pages) => {
                    hit = Some(pages);
                    break;
                }
                Err(e) if e.code == yunxin_core::ErrorCode::Cancelled || i == 1000 => return Err(e),
                Err(_) => rel_dir = format!("assets/文档/{stem}-{hash}-{i}-{short}"),
            }
        }
        let dir = self.abs(&rel_dir);
        let cached = hit.is_some();
        let (names, first, missing) = if let Some(pages) = hit {
            pages
        } else {
            let part = crate::slides::temp_dir(&parent)?;
            let mut published = false;
            let made = (|| {
                let n = if pdf { render_pdf(&src, &part, short, r)? } else { read_pptx(&src, &part, short, &self.config.font_dirs, &tools, r)? };
                let pages = pages_in(&part, Some(n), &tools, r)?;
                if digest(&src, r)? != key {
                    return Err(oops("导入时原文件有变化，请重新导入"));
                }
                r.check()?;
                match std::fs::rename(&part, &dir) {
                    Ok(()) => {
                        published = true;
                        Ok(pages)
                    }
                    Err(_) if dir.is_dir() => pages_in(&dir, None, &tools, r),
                    Err(e) => Err(io_err("存不了画好的页", e)),
                }
            })();
            if !published {
                let _ = std::fs::remove_dir_all(part);
            }
            made?
        };
        let files: Vec<PathBuf> = names.iter().map(|name| dir.join(name)).collect();
        let n = files.len();
        r.report("导入文档", n as u64, n as u64, "页都好了");
        r.check()?;
        let pages: Vec<String> = names.iter().map(|name| format!("{rel_dir}/{name}")).collect();
        let kind = if pdf { "PDF" } else { "PPT" };
        let mut lines = vec![format!("「{name}」{n} 页，每页一张图（第一页 {}×{}）{}", first.0, first.1, if cached { "，以前画过，直接用" } else { "" })];
        if !missing.is_empty() {
            lines.push(format!("这些没带过来（软件画不了；要跟原样一模一样，先导出成 PDF 再导）：{}", missing.join("；")));
        }
        let mut clips = Vec::new();
        if let Some(at) = at {
            let p = self.project();
            let main = yunxin_core::main_index(p).ok_or_else(|| oops("草稿里没有主轨"))?;
            let mut ops = Vec::new();
            if p.tracks.iter().all(|t| t.clips.is_empty()) {
                let (sw, sh) = if first.1 > first.0 { (1080, 1920) } else { (1920, 1080) };
                ops.push(Op::SetProject { path: "/stage/width".into(), value: sw.into() });
                ops.push(Op::SetProject { path: "/stage/height".into(), value: sh.into() });
            }
            let track = p.tracks[main].id.clone();
            let mut at = at.max(0);
            let total = per_page.checked_mul(n as Us).ok_or_else(|| oops("文档总时长太长"))?;
            if at.max(yunxin_core::duration(p)).saturating_add(total) > Us::MAX / 2 {
                return Err(oops("文档插入时间或总时长太长"));
            }
            for (i, rel) in pages.iter().enumerate() {
                let start = at + i as Us * per_page;
                let mut clip = Clip::new(Id::default(), Source::Image { path: rel.clone() }, start, 0, per_page);
                clip.name = format!("{stem} 第{}页", i + 1);
                ops.push(Op::InsertClip { track: track.clone(), at: start, clip });
                if i == 0 && n > 1 {
                    let first = yunxin_core::apply(p, &ops)?;
                    at = first.created.first().and_then(|id| yunxin_core::query::find_clip(&first.project, id))
                        .ok_or_else(|| oops("主轨里找不到导入的第一页"))?.1.start;
                }
            }
            let label = format!("导入{kind}");
            let mut staged = self.editor.clone();
            let created = staged.apply(&ops, &label)?;
            let track = &staged.project.tracks[main].clips;
            let start = track.iter().position(|c| Some(&c.id) == created.first()).ok_or_else(|| oops("主轨里找不到导入的第一页"))?;
            at = track[start].start;
            for (i, path) in pages.iter().enumerate() {
                let page = track.get(start + i).filter(|c| c.start == at + i as Us * per_page && c.len() == per_page && c.source.path() == Some(path.as_str()))
                    .ok_or_else(|| oops("文档页没有按顺序连续排进主轨"))?;
                clips.push(page.id.0.clone());
            }
            r.check()?;
            ready(&files)?;
            r.check()?;
            let unsaved = self.needs_save();
            let previous = std::mem::replace(&mut self.editor, staged);
            if let Err(e) = self.autosave() {
                if self.needs_save() {
                    self.editor = previous;
                    self.needs_save.store(unsaved, std::sync::atomic::Ordering::Relaxed);
                    return Err(e);
                }
                lines.push(e.message);
            }
            self.tell(&label, &ops, &vec![String::new(); ops.len()], &created);
            lines.push(format!("按页顺序排进主轨：{:.1} 秒起，每页 {:.1} 秒，共 {:.1} 秒", to_secs(at), to_secs(per_page), to_secs(total)));
        } else {
            ready(&files)?;
            r.check()?;
            lines.push("放进素材了，还没上时间线".into());
        }
        let abs: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
        Ok(Reply::new(lines, json!({ "files": abs, "pages": pages, "width": first.0, "height": first.1, "clips": clips, "cached": cached, "missing": missing })))
    }
}

pub(crate) fn docs_action(s: &mut Session, input: &Value, r: &Reporter) -> Result<Reply> {
    let path = input.get("path").and_then(Value::as_str).filter(|p| !p.trim().is_empty()).ok_or_else(|| oops("path 要填 PDF 或 PPT 文件"))?;
    let at = input.get("at").and_then(Value::as_f64).map(secs);
    let per_page = input.get("perPage").and_then(Value::as_f64).map_or(PER_PAGE, secs);
    s.docs_import(Path::new(path), at, per_page, r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_paths() {
        assert_eq!(page_px(300.0, 400.0, 1080), (1080, 1440));
        assert_eq!(page_px(400.0, 300.0, 2160), (2880, 2160));
        assert_eq!(page_px(100.0, 1000.0, 1080), (410, 4096));
        assert_eq!(resolve("ppt/slides", "../media/image1.png"), "ppt/media/image1.png");
        assert_eq!(resolve("ppt", "slides/slide2.xml"), "ppt/slides/slide2.xml");
        assert_eq!(resolve("ppt", "/ppt/slides/slide3.xml"), "ppt/slides/slide3.xml");
        assert!(is_doc(Path::new("/a/讲稿.PDF")) && is_doc(Path::new("b.key")) && !is_doc(Path::new("c.png")));
        let t = page_transform(90, [0.0, 0.0, 300.0, 400.0], 2.0, 2.0);
        let at = |x: f64, y: f64| (t[0] * x + t[2] * y + t[4], t[1] * x + t[3] * y + t[5]);
        assert_eq!(at(0.0, 400.0), (800.0, 600.0));
        assert_eq!(at(300.0, 0.0), (0.0, 0.0));
    }
}
