
#![allow(dead_code)]

#[path = "test_media.rs"]
pub mod test_media;

use resvg::tiny_skia;
use resvg::usvg;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yunxin_templates::frame::{frame, Env};
pub use yunxin_templates::svg::Svg;
use yunxin_templates::svg::SvgFonts;
use yunxin_templates::layout::{Ctx, Measure};
use yunxin_templates::model::Template;
use yunxin_templates::{PlacedBody, Us};

struct Face {
    data: Arc<Vec<u8>>,
    index: u32,
    family: String,
    weight: u16,
}

pub struct Fonts {
    faces: HashMap<String, Vec<Face>>,
    pub db: usvg::fontdb::Database,
}

fn find_asset(name: &str) -> String {
    let base = Path::new("/System/Library/AssetsV2/com_apple_MobileAsset_Font8");
    std::fs::read_dir(base)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("AssetData").join(name))
        .find(|p| p.exists())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn try_load(path: &str) -> Option<Arc<Vec<u8>>> {
    std::fs::read(path).ok().map(Arc::new)
}

impl Fonts {
    pub fn system(_src_root: &Path) -> Fonts {
        let packed = |name: &str| std::env::var_os("YUNXIN_FONTS").as_deref().into_iter()
            .flat_map(std::env::split_paths)
            .map(|dir| dir.join(name))
            .find(|path| path.is_file())
            .unwrap_or_default();
        let kuaile = packed("ZCOOLKuaiLe-Regular.ttf");
        let smiley = packed("SmileySans-Oblique.ttf");
        let table: Vec<(&str, String)> = vec![
            ("hei", "/System/Library/Fonts/Hiragino Sans GB.ttc".into()),
            ("song", "/System/Library/Fonts/Supplemental/Songti.ttc".into()),
            ("kai", find_asset("Kaiti.ttc")),
            ("smiley", smiley.to_string_lossy().into_owned()),
            ("kuaile", kuaile.to_string_lossy().into_owned()),
            ("num", "/System/Library/Fonts/Supplemental/DIN Alternate Bold.ttf".into()),
            ("serif", "/System/Library/Fonts/Supplemental/Georgia.ttf".into()),
            ("sans", "/System/Library/Fonts/HelveticaNeue.ttc".into()),
            ("sym", "/System/Library/Fonts/Apple Symbols.ttf".into()),
            ("sym", "/Library/Fonts/Arial Unicode.ttf".into()),
        ];
        let mut db = usvg::fontdb::Database::new();
        let mut faces: HashMap<String, Vec<Face>> = HashMap::new();
        for (key, path) in table {
            let Some(data) = try_load(&path) else { continue };
            let n = ttf_parser::fonts_in_collection(&data).unwrap_or(1);
            for index in 0..n {
                let Ok(f) = ttf_parser::Face::parse(&data, index) else { continue };
                let name = |id: u16| f.names().into_iter().filter(|nm| nm.name_id == id && nm.language_id == 0x409).find_map(|nm| nm.to_string());
                let family = name(ttf_parser::name_id::TYPOGRAPHIC_FAMILY).or_else(|| name(ttf_parser::name_id::FAMILY)).unwrap_or_default();
                if family.starts_with('.') {
                    continue;
                }
                if key == "song" && !family.contains("Songti SC") {
                    continue;
                }
                let weight = f.weight().to_number();
                faces.entry(key.to_string()).or_default().push(Face { data: data.clone(), index, family, weight });
            }
            db.load_font_source(usvg::fontdb::Source::Binary(Arc::new(data.as_ref().clone())));
        }
        db.set_sans_serif_family("Hiragino Sans GB");
        db.set_serif_family("Songti SC");
        Fonts { faces, db }
    }

    fn face(&self, key: &str, weight: u16) -> Option<&Face> {
        let list = self.faces.get(key).or_else(|| self.faces.get("hei"))?;
        list.iter().min_by_key(|f| (f.weight as i32 - weight as i32).abs())
    }

    pub fn family(&self, key: &str, weight: u16) -> (String, u16) {
        let main = self.face(key, weight).map(|f| (f.family.clone(), f.weight)).unwrap_or(("PingFang SC".into(), 400));
        let back = self.face("hei", weight).map(|f| f.family.clone()).unwrap_or_default();
        (format!("'{}', '{}', 'Apple Symbols', 'Arial Unicode MS'", main.0, back), main.1)
    }
}

impl SvgFonts for Fonts {
    fn family(&self, key: &str, weight: u16) -> (String, u16) {
        Fonts::family(self, key, weight)
    }
}

impl Measure for Fonts {
    fn width(&self, font: &str, weight: u16, text: &str, size: f32) -> f32 {
        let Some(f) = self.face(font, weight) else { return text.chars().count() as f32 * size };
        let Ok(face) = ttf_parser::Face::parse(&f.data, f.index) else { return 0.0 };
        let back = self.face("hei", weight).and_then(|b| ttf_parser::Face::parse(&b.data, b.index).ok());
        let upm = face.units_per_em() as f32;
        text.chars()
            .map(|c| match face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)) {
                Some(a) => a as f32 / upm,
                None => back.as_ref().and_then(|b| b.glyph_index(c).and_then(|g| b.glyph_hor_advance(g)).map(|a| a as f32 / b.units_per_em() as f32)).unwrap_or(1.0),
            })
            .sum::<f32>()
            * size
    }
    fn metrics(&self, font: &str, weight: u16) -> (f32, f32) {
        let Some(f) = self.face(font, weight) else { return (0.88, 0.12) };
        let Ok(face) = ttf_parser::Face::parse(&f.data, f.index) else { return (0.88, 0.12) };
        let upm = face.units_per_em() as f32;
        (face.ascender() as f32 / upm, -(face.descender() as f32) / upm)
    }
}


pub fn src_root() -> PathBuf {
    test_media::app_root()
}

pub fn sample_media(t: &Template) -> Vec<serde_json::Value> {
    (0..t.samples.len()).map(|i| serde_json::json!({ "path": test_media::photo(i) })).collect()
}

pub fn template_svg(t: &Template, secs: f64, fonts: &Fonts, out_w: u32, out_h: u32) -> String {
    let fill = yunxin_templates::FillIn::default();
    let inst = t.instantiate(&fill).expect("默认内容一定套得上");
    let at: Us = (secs * 1e6) as Us;
    let mut live: Vec<_> = inst.clips.iter().filter(|c| c.start <= at && at < c.start + c.dur).collect();
    live.sort_by_key(|c| (std::cmp::Reverse(c.track), c.start));
    let mut svg = Svg::new(fonts);
    svg.placeholder = t.placeholder.iter().filter_map(|c| c.rgba()).collect();
    for (i, _) in t.slots.iter().enumerate() {
        if !t.samples.is_empty() {
            svg.media.insert(i, test_media::photo(i % t.samples.len()).to_string_lossy().into_owned());
        }
    }
    let font = inst.vars.get("font").cloned().unwrap_or_else(|| "hei".into());
    let env = Env { ctx: Ctx { stage: (t.stage.w, t.stage.h), measure: fonts, font }, vars: &inst.vars };
    for c in live {
        let local = (at - c.start) as f64 / 1e6;
        let len = c.dur as f64 / 1e6;
        let root = match &c.body {
            PlacedBody::Layer { root } | PlacedBody::Media { root, .. } => root,
            _ => continue,
        };
        let f = frame(root, local, len, &env);
        svg.layer(&f);
    }
    svg.finish(t.stage.w, t.stage.h, out_w, out_h)
}

pub fn raster(svg: &str, fonts: &Fonts) -> tiny_skia::Pixmap {
    let opt = usvg::Options { fontdb: Arc::new(fonts.db.clone()), ..Default::default() };
    let tree = usvg::Tree::from_str(svg, &opt).unwrap_or_else(|e| panic!("SVG 读不了：{e}"));
    let size = tree.size().to_int_size();
    let mut pm = tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
    pm.fill(tiny_skia::Color::BLACK);
    resvg::render(&tree, tiny_skia::Transform::default(), &mut pm.as_mut());
    pm
}
