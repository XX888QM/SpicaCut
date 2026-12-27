
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FontItem {
    pub family: String,
    pub name: String,
    pub pack: bool,
    pub cjk: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

pub fn list(pack_dir: &Path) -> Vec<FontItem> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let system: HashSet<fontdb::ID> = db.faces().map(|f| f.id).collect();
    db.load_fonts_dir(pack_dir);
    let mut fams: BTreeMap<String, (Option<String>, bool, Vec<fontdb::ID>)> = BTreeMap::new();
    for f in db.faces() {
        let Some((fam, _)) = f.families.first() else { continue };
        if fam.starts_with('.') {
            continue;
        }
        let e = fams.entry(fam.clone()).or_default();
        if e.0.is_none() {
            e.0 = f
                .families
                .iter()
                .find(|(_, l)| *l == fontdb::Language::Chinese_PeoplesRepublicOfChina)
                .map(|(n, _)| n.clone());
        }
        e.1 |= !system.contains(&f.id);
        e.2.push(f.id);
    }
    let has_cjk = |id: fontdb::ID| {
        db.with_face_data(id, |data, index| {
            ttf_parser::Face::parse(data, index)
                .is_ok_and(|f| "中文字".chars().all(|c| f.glyph_index(c).is_some()))
        })
        .unwrap_or(false)
    };
    let file_of = |ids: &[fontdb::ID]| {
        ids.iter().filter(|id| !system.contains(id)).find_map(|id| match &db.face(*id)?.source {
            fontdb::Source::File(p) => Some(p.to_string_lossy().into_owned()),
            _ => None,
        })
    };
    let mut out: Vec<FontItem> = fams
        .into_iter()
        .map(|(family, (zh, pack, ids))| FontItem {
            file: if pack { file_of(&ids) } else { None },
            name: yunxin_render_text::fonts::CHINESE_NAMES
                .iter()
                .find(|(en, _)| *en == family)
                .map(|(_, z)| z.to_string())
                .or(zh)
                .unwrap_or_else(|| family.clone()),
            cjk: ids.into_iter().any(has_cjk),
            pack,
            family,
        })
        .collect();
    out.sort_by(|a, b| (!a.pack, !a.cjk, &a.name).cmp(&(!b.pack, !b.cjk, &b.name)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_fonts_with_cjk_flag() {
        let t = std::time::Instant::now();
        let all = list(Path::new("/没有/字体包"));
        eprintln!("{} 个字体，{:?}", all.len(), t.elapsed());
        if !cfg!(target_os = "macos") {
            return;
        }
        let ping = all.iter().find(|f| f.family == "PingFang SC").expect("苹方");
        assert!(ping.cjk && !ping.pack, "{ping:?}");
        let helv = all.iter().find(|f| f.family == "Helvetica").expect("Helvetica");
        assert!(!helv.cjk);
        assert!(all.iter().all(|f| f.file.is_none()));
        assert!(all.iter().all(|f| !f.family.starts_with('.')));
        let first_latin = all.iter().position(|f| !f.cjk).unwrap();
        assert!(all[first_latin..].iter().all(|f| !f.cjk));
    }

    #[test]
    fn pack_fonts_carry_their_file() {
        let src = Path::new("/System/Library/Fonts/Supplemental/Arial Black.ttf");
        if !src.exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("yx-font-pack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("pack-black.ttf");
        std::fs::copy(src, &copy).unwrap();
        let all = list(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        let f = all.iter().find(|f| f.pack).expect("字体包里那款");
        assert_eq!(f.file.as_deref(), Some(copy.to_string_lossy().as_ref()), "{f:?}");
    }
}
