
use cosmic_text::fontdb::{self, Language};
use cosmic_text::{Fallback, FontSystem, PlatformFallback};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use unicode_script::Script;

pub const CHINESE_NAMES: &[(&str, &str)] = &[
    ("Smiley Sans", "得意黑"),
    ("ZCOOL KuaiLe", "站酷快乐体"),
    ("Noto Sans SC", "思源黑体"),
    ("Noto Serif SC", "思源宋体"),
    ("LXGW WenKai", "霞鹜文楷"),
    ("LXGW WenKai Lite", "霞鹜文楷"),
    ("LXGW Marker Gothic", "霞鹜漫黑"),
    ("ZCOOL XiaoWei", "站酷小薇体"),
    ("ZCOOL QingKe HuangYou", "站酷庆科黄油体"),
    ("Ma Shan Zheng", "马善政楷书"),
    ("Zhi Mang Xing", "志莽行书"),
    ("Liu Jian Mao Cao", "流江毛草"),
    ("Long Cang", "龙藏体"),
    ("ChillRoundM", "寒蝉半圆体"),
    ("Yozai", "悠哉字体"),
];

const COMMON: &[&str] = &[
    "Noto Sans SC",
    "Apple Color Emoji",
    "Noto Color Emoji",
    "Segoe UI Emoji",
    "PingFang SC",
    "Microsoft YaHei",
];

struct YxFallback;
impl Fallback for YxFallback {
    fn common_fallback(&self) -> &[&'static str] {
        COMMON
    }
    fn forbidden_fallback(&self) -> &[&'static str] {
        PlatformFallback.forbidden_fallback()
    }
    fn script_fallback(&self, script: Script, locale: &str) -> &[&'static str] {
        match script {
            Script::Han | Script::Bopomofo => &["Noto Sans SC", "PingFang SC", "Microsoft YaHei"],
            _ => PlatformFallback.script_fallback(script, locale),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FontFamily {
    pub family: String,
    pub display: String,
    pub bundled: bool,
    pub weights: Vec<u16>,
    pub italic: bool,
}

pub struct FontLib {
    pub(crate) sys: FontSystem,
    bundled: HashSet<String>,
    variable: HashMap<fontdb::ID, bool>,
}

impl Default for FontLib {
    fn default() -> Self {
        Self::new()
    }
}

impl FontLib {
    pub fn new() -> Self {
        let mut db = fontdb::Database::new();
        db.set_sans_serif_family("Noto Sans SC");
        db.set_serif_family("Noto Serif SC");
        db.set_monospace_family("Menlo");
        FontLib {
            sys: FontSystem::new_with_locale_and_db_and_fallback("zh-CN".into(), db, YxFallback),
            bundled: HashSet::new(),
            variable: HashMap::new(),
        }
    }

    pub fn load_system(&mut self) {
        self.sys.db_mut().load_system_fonts();
    }

    pub fn load_dir(&mut self, dir: impl AsRef<Path>, bundled: bool) -> Vec<String> {
        let mut out = Vec::new();
        walk(dir.as_ref(), 3, &mut |p| {
            if let Ok(f) = self.load_file(p) {
                out.extend(f);
            }
        });
        if bundled {
            self.bundled.extend(out.iter().cloned());
        }
        out.sort();
        out.dedup();
        out
    }

    pub fn load_file(&mut self, path: impl AsRef<Path>) -> Result<Vec<String>, String> {
        let path = path.as_ref();
        let raw = std::fs::read(path).map_err(|e| format!("读不了字体 {}：{e}", path.display()))?;
        self.load_bytes(&path.display().to_string(), raw)
    }

    pub fn load_bytes(&mut self, name: &str, raw: Vec<u8>) -> Result<Vec<String>, String> {
        let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let data = match ext.as_str() {
            "woff2" => wuff::decompress_woff2(&raw).map_err(|e| format!("woff2 解不开 {name}：{e:?}"))?,
            "woff" => wuff::decompress_woff1(&raw).map_err(|e| format!("woff 解不开 {name}：{e:?}"))?,
            "ttf" | "otf" | "ttc" | "otc" => raw,
            _ => return Err(format!("不是字体文件：{name}")),
        };
        let path = Path::new(name);
        let db = self.sys.db_mut();
        let before: HashSet<fontdb::ID> = db.faces().map(|f| f.id).collect();
        db.load_font_data(data);
        let mut fams: Vec<String> =
            db.faces().filter(|f| !before.contains(&f.id)).filter_map(|f| f.families.first().map(|x| x.0.clone())).collect();
        if fams.is_empty() {
            return Err(format!("文件里没有能用的字体：{}", path.display()));
        }
        fams.dedup();
        Ok(fams)
    }

    pub fn display_name(&self, family: &str) -> String {
        if let Some((_, zh)) = CHINESE_NAMES.iter().find(|(en, _)| *en == family) {
            return zh.to_string();
        }
        for f in self.sys.db().faces() {
            if f.families.iter().any(|(n, _)| n == family) {
                if let Some((n, _)) = f.families.iter().find(|(_, l)| *l == Language::Chinese_PeoplesRepublicOfChina) {
                    return n.clone();
                }
            }
        }
        family.to_string()
    }

    pub fn resolve(&self, name: &str) -> Option<String> {
        let name = name.trim().trim_matches(|c| c == '"' || c == '\'');
        let zh = CHINESE_NAMES.iter().filter(|(_, z)| *z == name).map(|(en, _)| *en);
        for want in std::iter::once(name).chain(zh) {
            for f in self.sys.db().faces() {
                if f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(want)) {
                    return f.families.first().map(|x| x.0.clone());
                }
            }
        }
        None
    }

    pub fn families(&mut self) -> Vec<FontFamily> {
        let faces: Vec<(fontdb::ID, String, u16, bool)> = self
            .sys
            .db()
            .faces()
            .filter_map(|f| {
                let fam = f.families.first()?.0.clone();
                (!fam.starts_with('.')).then_some((f.id, fam, f.weight.0, f.style != fontdb::Style::Normal))
            })
            .collect();
        let mut map: HashMap<String, FontFamily> = HashMap::new();
        for (id, fam, w, italic) in faces {
            let var = self.is_variable(id);
            let e = map.entry(fam.clone()).or_insert_with(|| FontFamily {
                display: String::new(),
                bundled: self.bundled.contains(&fam),
                family: fam,
                weights: Vec::new(),
                italic: false,
            });
            if italic {
                e.italic = true;
            } else if var {
                e.weights.extend((1..=9).map(|k| k * 100));
            } else {
                e.weights.push(w);
            }
        }
        let mut out: Vec<FontFamily> = map.into_values().collect();
        for f in &mut out {
            f.weights.sort();
            f.weights.dedup();
            f.display = self.display_name(&f.family);
        }
        out.sort_by(|a, b| a.family.cmp(&b.family));
        out
    }

    pub(crate) fn is_variable(&mut self, id: fontdb::ID) -> bool {
        if let Some(v) = self.variable.get(&id) {
            return *v;
        }
        let v = self
            .sys
            .db()
            .with_face_data(id, |data, index| {
                swash::FontRef::from_index(data, index as usize)
                    .map(|f| f.variations().any(|v| v.tag() == swash::tag_from_bytes(b"wght")))
            })
            .flatten()
            .unwrap_or(false);
        self.variable.insert(id, v);
        v
    }

    fn query(&self, fam: &str, weight: u16, italic: bool) -> Option<fontdb::ID> {
        self.sys.db().query(&fontdb::Query {
            families: &[fontdb::Family::Name(fam)],
            weight: fontdb::Weight(weight),
            style: if italic { fontdb::Style::Italic } else { fontdb::Style::Normal },
            ..Default::default()
        })
    }

    pub(crate) fn face_weight(&mut self, fam: &str, weight: u16, italic: bool) -> u16 {
        match self.query(fam, weight, italic) {
            Some(id) if !self.is_variable(id) => self.sys.db().face(id).map(|f| f.weight.0).unwrap_or(weight),
            _ => weight,
        }
    }

    pub(crate) fn family_for(&mut self, chain: &[String], ch: char, weight: u16, italic: bool) -> Option<usize> {
        chain.iter().position(|fam| {
            let Some(id) = self.query(fam, weight, italic) else { return false };
            self.sys.get_font(id, fontdb::Weight(weight)).is_some_and(|f| f.as_swash().charmap().map(ch) != 0)
        })
    }
}

fn walk(dir: &Path, depth: u32, f: &mut dyn FnMut(&Path)) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            if depth > 0 {
                walk(&p, depth - 1, f);
            }
        } else {
            f(&p);
        }
    }
}
