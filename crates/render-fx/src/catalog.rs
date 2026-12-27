
use crate::{anims, effects, en, filters, transitions};
use serde::Serialize;

#[derive(Serialize)]
pub struct Param {
    pub key: &'static str,
    pub name: &'static str,
    pub name_en: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

#[derive(Serialize)]
pub struct Item {
    pub id: &'static str,
    pub name: &'static str,
    pub name_en: &'static str,
    pub group: &'static str,
    pub group_name: &'static str,
    pub group_name_en: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<anims::Slot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about_en: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlay: Option<&'static str>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub motions: &'static [&'static str],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Param>,
}

#[derive(Serialize)]
pub struct Catalog {
    pub version: u32,
    pub transitions: Vec<Item>,
    pub effects: Vec<Item>,
    pub filters: Vec<Item>,
    pub looks: Vec<Item>,
    pub animations: Vec<Item>,
}

fn group_name(groups: &[(&'static str, &'static str)], id: &str) -> &'static str {
    groups.iter().find(|g| g.0 == id).map_or("", |g| g.1)
}

fn item(kind: &str, id: &'static str, name: &'static str, group: &'static str, groups: &[(&'static str, &'static str)]) -> Item {
    let name_en = if kind == "anim" { en::anim(id) } else { en::name(id) };
    Item { id, name, name_en: name_en.unwrap_or(""), group, group_name: group_name(groups, group), group_name_en: en::group(kind, group).unwrap_or(""), duration_ms: None, slot: None, aliases: Vec::new(), about: None, about_en: None, overlay: None, motions: &[], params: Vec::new() }
}

fn intensity(name: &'static str) -> Param {
    Param { key: "intensity", name, name_en: en::param("intensity").unwrap_or(""), min: 0.0, max: 1.0, default: 1.0 }
}

pub fn catalog() -> Catalog {
    let tr = transitions::TRANSITIONS.iter().map(|t| Item { duration_ms: Some(t.ms), aliases: t.jianying.into_iter().filter(|a| *a != t.name).collect(), ..item("transition", t.id, t.name, t.group, transitions::GROUPS) }).collect();
    let fx = effects::EFFECTS
        .iter()
        .filter(|e| e.group != "look")
        .map(|e| Item {
            params: vec![
                intensity("强度"),
                Param { key: "speed", name: "快慢", name_en: en::param("speed").unwrap_or(""), min: 0.25, max: 4.0, default: 1.0 },
                Param { key: "seed", name: "随机种子", name_en: en::param("seed").unwrap_or(""), min: 0.0, max: 999.0, default: 0.0 },
            ],
            ..item("effect", e.id, e.name, e.group, effects::GROUPS)
        })
        .collect();
    let fl = filters::FILTERS.iter().map(|f| Item { about: Some(f.about), about_en: en::about(f.id), params: vec![intensity("强度")], ..item("filter", f.id, f.name, f.group, filters::GROUPS) }).collect();
    let lk = filters::LOOKS.iter().map(|l| Item { overlay: Some(l.id), motions: l.motions, params: vec![intensity("强度")], ..item("filter", l.id, l.name, "look", filters::GROUPS) }).collect();
    let an = anims::ANIMS
        .iter()
        .map(|a| Item {
            duration_ms: Some(a.ms),
            slot: Some(a.slot),
            ..item(
                "anim",
                a.id,
                a.name,
                match a.slot {
                    _ if a.sticker => "sticker",
                    anims::Slot::In => "in",
                    anims::Slot::Out => "out",
                    anims::Slot::Loop => "loop",
                },
                &[("in", "入场"), ("out", "出场"), ("loop", "循环"), ("sticker", "贴纸")],
            )
        })
        .collect();
    Catalog { version: 1, transitions: tr, effects: fx, filters: fl, looks: lk, animations: an }
}

pub fn catalog_json() -> String {
    serde_json::to_string_pretty(&catalog()).expect("清单能转 JSON") + "\n"
}

#[cfg(test)]
mod tests {
    #[test]
    fn catalog_file_is_current() {
        let want = super::catalog_json();
        assert!(!want.contains("剪映") && !want.contains("jianying"), "清单里不能出现别家的名字");
        let have = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog.json")).unwrap_or_default();
        assert!(have == want, "catalog.json 过期了，跑 cargo run --example sheets -- --catalog");
        let c = super::catalog();
        assert_eq!((c.transitions.len(), c.effects.len(), c.filters.len(), c.looks.len(), c.animations.len()), (35, 26, 18, 7, 45));
        assert!(c.transitions.iter().chain(&c.effects).chain(&c.filters).chain(&c.animations).all(|x| !x.group_name.is_empty()));
        let all: Vec<&super::Item> = c.transitions.iter().chain(&c.effects).chain(&c.filters).chain(&c.looks).chain(&c.animations).collect();
        let missing: Vec<String> = all.iter().filter(|x| x.name_en.is_empty() || x.group_name_en.is_empty() || x.params.iter().any(|p| p.name_en.is_empty()) || (x.about.is_some() && x.about_en.is_none())).map(|x| format!("{} {}", x.id, x.name)).collect();
        assert!(missing.is_empty(), "这些没有英文名（补在 src/en.rs）：{missing:?}");
    }
}
