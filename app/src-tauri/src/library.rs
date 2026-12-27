
use crate::error::{CmdError, Res};
use base64::Engine as _;
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LibraryItem {
    pub id: String,
    pub group: String,
    pub name: String,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumb: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<i64>,
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_en: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_en: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about_en: Option<String>,
}

const MOODS_EN: &[(&str, &str)] = &[
    ("动感", "Upbeat"),
    ("动感(紧张)", "Upbeat (tense)"),
    ("大气", "Epic"),
    ("温暖", "Warm"),
    ("温暖(lofi)", "Warm (lo-fi)"),
    ("温暖(爵士休闲)", "Warm (jazzy)"),
    ("科技", "Tech"),
    ("科技(复古电子)", "Tech (retro synth)"),
    ("轻快", "Light"),
    ("轻快(俏皮)", "Light (playful)"),
    ("其他", "Other"),
    ("搞笑", "Funny"),
    ("环境", "Ambience"),
    ("界面/提示", "UI / Alerts"),
    ("转场/冲击", "Transitions / Hits"),
];

const STICKERS_EN: &[(&str, &str)] = &[
    ("arrow", "Curved Arrow"),
    ("point", "Straight Arrow"),
    ("ring", "Circle"),
    ("line", "Underline"),
    ("check", "Check Mark"),
    ("cross", "Cross"),
    ("bang", "Exclamation"),
    ("ask", "Question Mark"),
    ("hot", "Hot Sale"),
    ("new", "New"),
    ("deal", "Special Price"),
    ("rush", "Limited Time"),
    ("free", "Free"),
    ("gift", "Gift"),
    ("pin", "Location Pin"),
    ("heart", "Heart"),
    ("star", "Star"),
    ("like", "Thumbs Up"),
    ("car", "Car"),
    ("clock", "Alarm Clock"),
];

const MAKE_EN: &[(&str, &str)] = &[("product", "Product Intro"), ("car", "Car Intro"), ("promo", "Promotion"), ("talk", "Talking Video Package")];

const GROUPS: &[(&str, &str, &str)] = &[
    ("title", "标题", "Titles"),
    ("lower", "底部条", "Lower Thirds"),
    ("sale", "促销", "Sale"),
    ("mark", "强调", "Emphasis"),
    ("act", "互动", "Engagement"),
    ("sticker:mark", "圈点", "Callouts"),
    ("sticker:sale", "促销", "Sale"),
    ("sticker:life", "生活", "Life"),
    ("car", "汽车租车", "Car Rental"),
    ("food", "美食探店", "Food & Dining"),
    ("beauty", "美业美甲", "Beauty & Nails"),
    ("fit", "健身运动", "Fitness"),
    ("home", "房产装修", "Homes & Decor"),
    ("wear", "服装带货", "Fashion"),
    ("edu", "教育培训", "Education"),
    ("trip", "旅游民宿", "Travel & Stays"),
    ("fest", "节日促销", "Holiday Sales"),
    ("open", "开业招聘", "Openings & Hiring"),
    ("vlog", "生活日常", "Daily Life"),
    ("talk", "口播包装", "Talking Videos"),
    ("goods", "产品种草", "Product Picks"),
    ("praise", "好评晒单", "Reviews"),
];

fn group_of(key: &str) -> (String, Option<String>) {
    GROUPS.iter().find(|g| g.0 == key).map_or((key.to_string(), None), |g| (g.1.to_string(), Some(g.2.to_string())))
}

fn pick(table: &[(&str, &str)], key: &str) -> Option<String> {
    table.iter().find(|x| x.0 == key).map(|x| x.1.to_string())
}

fn title_of_id(id: &str) -> Option<String> {
    let slug = id.rsplit('/').next().filter(|s| s.is_ascii())?;
    let words: Vec<String> = slug
        .split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| w[..1].to_ascii_uppercase() + &w[1..])
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

const FX_CATALOG: &str = include_str!("../../../crates/render-fx/catalog.json");

pub struct Library {
    root: PathBuf,
}

fn path_str(p: PathBuf) -> String {
    p.display().to_string()
}

impl Library {
    pub fn new(root: PathBuf) -> Library {
        Library { root }
    }

    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    fn thumb(&self, rel: &str) -> Option<String> {
        let p = self.root.join("thumbs").join(rel);
        p.is_file().then(|| path_str(p))
    }

    fn audio(&self) -> Res<Vec<LibraryItem>> {
        let idx: Value = serde_json::from_slice(
            &std::fs::read(self.root.join("index.json"))
                .map_err(|_| CmdError::not_ready("素材库没装全，重新装一次软件"))?,
        )?;
        let mut out = Vec::new();
        for (key, group, group_en) in [("music", "音乐", "Music"), ("sfx", "音效", "Sound Effects")] {
            for it in idx[key].as_array().into_iter().flatten() {
                let (Some(id), Some(file), Some(name)) =
                    (it["id"].as_str(), it["file"].as_str(), it["name"].as_str())
                else {
                    continue;
                };
                let file = path_str(self.root.join(key).join(file));
                out.push(LibraryItem {
                    id: id.into(),
                    group: group.into(),
                    name: name.into(),
                    kind: "audio",
                    thumb: None,
                    preview: Some(file.clone()),
                    duration: it["seconds"].as_f64().map(|s| (s * 1e6).round() as i64),
                    reference: file,
                    about: it["mood"].as_str().map(str::to_string),
                    template: None,
                    name_en: title_of_id(id),
                    group_en: Some(group_en.into()),
                    about_en: it["mood"].as_str().and_then(|m| pick(MOODS_EN, m)),
                });
            }
        }
        Ok(out)
    }

    fn fx(&self, section: &str, kind: &'static str) -> Res<Vec<LibraryItem>> {
        let cat: Value = serde_json::from_str(FX_CATALOG)?;
        Ok(cat[section]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|it| {
                let id = it["id"].as_str()?;
                let thumb = match section {
                    "transitions" => self.thumb(&format!("transitions/{id}.jpg")),
                    "effects" | "looks" => self
                        .thumb(&format!("effects/{id}.jpg"))
                        .or_else(|| self.thumb("filters/looks.jpg")),
                    "filters" => self.thumb("filters/all.jpg"),
                    _ => self.thumb("anims/all.jpg"),
                };
                Some(LibraryItem {
                    id: id.into(),
                    group: it["group_name"].as_str().unwrap_or_default().into(),
                    name: it["name"].as_str().unwrap_or(id).into(),
                    kind,
                    thumb,
                    preview: None,
                    duration: it["duration_ms"].as_i64().map(|ms| ms * 1000),
                    reference: id.into(),
                    about: it["about"].as_str().map(str::to_string),
                    template: None,
                    name_en: it["name_en"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
                    group_en: it["group_name_en"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
                    about_en: it["about_en"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
                })
            })
            .collect())
    }

    pub fn list(&self, tab: &str) -> Res<Vec<LibraryItem>> {
        let simple = |id: &str,
                      group: (String, Option<String>),
                      name: (&str, Option<String>),
                      kind: &'static str,
                      about: (&str, Option<String>),
                      thumb: Option<String>| LibraryItem {
            id: id.into(),
            group: group.0,
            name: name.0.into(),
            kind,
            thumb,
            preview: None,
            duration: None,
            reference: id.into(),
            about: (!about.0.is_empty()).then(|| about.0.into()),
            template: None,
            name_en: name.1,
            group_en: group.1,
            about_en: about.1.filter(|_| !about.0.is_empty()),
        };
        let word_art_en = |id: &str| yunxin_render_text::presets::WORD_ART_EN.iter().find(|e| e.0 == id).map(|e| (e.1.to_string(), e.2.to_string()));
        match tab {
            "audio" => self.audio(),
            "text" => Ok(yunxin_render_text::presets::WORD_ART
                .iter()
                .map(|(id, name, about)| {
                    let en = word_art_en(id);
                    let group = ("花字".to_string(), Some("Word Art".to_string()));
                    simple(id, group, (name, en.as_ref().map(|e| e.0.clone())), "text", (about, en.map(|e| e.1)), None)
                })
                .chain(yunxin_templates::text_templates().iter().map(|t| {
                    let name_en = yunxin_engine::inputs::label_en("", &t.name).map(str::to_string);
                    simple(&format!("text:{}", t.id), group_of(&t.group), (&t.name, name_en), "text", ("", None), None)
                }))
                .collect()),
            "sticker" => Ok(yunxin_templates::stickers()
                .into_iter()
                .map(|s| {
                    let svg = format!(
                        "data:image/svg+xml;base64,{}",
                        base64::engine::general_purpose::STANDARD.encode(&s.svg)
                    );
                    let group = group_of(&format!("sticker:{}", s.group));
                    let group = if group.1.is_some() { group } else { (s.group.clone(), None) };
                    simple(&s.id, group, (&s.name, pick(STICKERS_EN, &s.id)), "sticker", ("", None), Some(svg))
                })
                .collect()),
            "effect" => self.fx("effects", "effect"),
            "transition" => self.fx("transitions", "transition"),
            "filter" => Ok(self
                .fx("filters", "filter")?
                .into_iter()
                .chain(self.fx("looks", "filter")?)
                .collect()),
            "animation" => self.fx("animations", "animation"),
            "template" => Ok(self.templates()),
            _ => Err(CmdError::invalid(format!("没有这一页：{tab}"))),
        }
    }

    fn templates(&self) -> Vec<LibraryItem> {
        let built = yunxin_templates::templates();
        yunxin_templates::template_specs()
            .into_iter()
            .map(|spec| {
                let t = built.iter().find(|t| t.id == spec.id);
                let group = match t {
                    None => "一键成片",
                    Some(t) => yunxin_templates::GROUPS
                        .iter()
                        .find(|g| g.0 == t.group)
                        .map_or(t.group.as_str(), |g| g.1),
                };
                let group_en = match t {
                    None => yunxin_engine::inputs::label_en("", group).map(str::to_string),
                    Some(t) => group_of(&t.group).1,
                };
                let (about, about_en) = match t {
                    None => (
                        Some("填好字、选好照片视频，自动排成一条片子".to_string()),
                        Some("Fill in the text and pick photos or videos; it lays them out into a video".to_string()),
                    ),
                    Some(t) => ((!t.about.is_empty()).then(|| t.about.clone()), None),
                };
                let video = self.root.join("templates").join(format!("{}.mp4", spec.id));
                LibraryItem {
                    id: spec.id.clone(),
                    group: group.into(),
                    name: spec.name.clone(),
                    kind: "template",
                    thumb: t.and_then(|t| self.thumb(&format!("templates/{}.jpg", t.id))),
                    preview: (t.is_some() && video.is_file()).then(|| path_str(video)),
                    duration: spec.secs.map(|s| (s * 1e6).round() as i64),
                    reference: spec.id.clone(),
                    about,
                    template: serde_json::to_value(&spec).ok(),
                    name_en: yunxin_engine::inputs::label_en(&spec.id, &spec.name)
                        .map(str::to_string)
                        .or_else(|| spec.make.and_then(|m| pick(MAKE_EN, m))),
                    group_en,
                    about_en,
                }
            })
            .collect()
    }

    pub fn dev_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("library")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_has_named_grouped_items() {
        let lib = Library::new(Library::dev_root());
        let index = lib.root.join("index.json");
        assert!(index.is_file(), "缺少素材索引 {}", index.display());
        for tab in [
            "audio",
            "text",
            "sticker",
            "effect",
            "transition",
            "filter",
            "animation",
            "template",
        ] {
            let items = lib.list(tab).unwrap();
            assert!(!items.is_empty(), "{tab} 是空的");
            assert!(
                items
                    .iter()
                    .all(|i| !i.name.is_empty() && !i.group.is_empty() && !i.id.is_empty()),
                "{tab}"
            );
        }
        for tab in ["audio", "text", "sticker", "effect", "transition", "filter", "animation", "template"] {
            for i in lib.list(tab).unwrap() {
                let en = [i.name_en.as_deref(), i.group_en.as_deref()];
                assert!(en.iter().all(|e| e.is_some_and(|e| !e.is_empty() && e.is_ascii())), "{tab} 的「{}」（{}）没有英文：{en:?}", i.name, i.group);
                if matches!(tab, "audio" | "text") && i.about.is_some() {
                    assert!(i.about_en.as_deref().is_some_and(str::is_ascii), "{tab} 的「{}」说明没有英文", i.name);
                }
            }
        }
        let text = lib.list("text").unwrap();
        assert_eq!(text.iter().filter(|i| i.reference.starts_with("text:")).count(), 16);
        let audio = lib.list("audio").unwrap();
        let mut ids: Vec<_> = audio.iter().map(|a| a.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(ids, ["sfx/alert", "sfx/soft-click", "sfx/wind-sweep"]);
        assert!(audio.iter().all(|a| a.group == "音效" && a.preview.as_ref() == Some(&a.reference)));
        assert!(
            audio.iter().all(|a| Path::new(&a.reference).is_file()),
            "音效文件没备好"
        );
        assert!(lib
            .list("transition")
            .unwrap()
            .iter()
            .all(|t| t.thumb.is_some() && t.duration.is_some()));
        assert!(lib.list("sticker").unwrap()[0]
            .thumb
            .as_deref()
            .unwrap()
            .starts_with("data:image/svg+xml;base64,"));
        let tpl = lib.list("template").unwrap();
        assert!(tpl.iter().any(|t| t.group == "汽车租车"));
        assert_eq!(tpl[0].reference, "make:product");
        let car = tpl.iter().find(|t| t.reference == "make:car").unwrap();
        let info = car.template.as_ref().unwrap();
        assert!(info["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["id"] == "photos" && f["kind"] == "photos"));
        assert!(info["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["id"] == "points" && f["lines"] == true));
        assert!(!info["themes"].as_array().unwrap().is_empty());
        let built: Vec<&LibraryItem> = tpl
            .iter()
            .filter(|t| !t.reference.starts_with("make:"))
            .collect();
        assert_eq!(built.len(), 30);
        for t in &built {
            let info = t.template.as_ref().unwrap();
            assert!(
                t.thumb.as_deref().is_some_and(|p| Path::new(p).is_file()),
                "{} 没封面，跑 scripts/library.sh",
                t.id
            );
            assert!(
                t.preview.as_deref().is_some_and(|p| Path::new(p).is_file()),
                "{} 没样片",
                t.id
            );
            assert!(
                t.duration.unwrap() > 1_000_000 && !info["themes"].as_array().unwrap().is_empty(),
                "{}",
                t.id
            );
            let slots = info["slots"].as_array().unwrap();
            assert!(
                !slots.is_empty()
                    && slots.iter().all(|s| s["secs"].as_f64().unwrap() > 0.0
                        && ["any", "video", "photo"].contains(&s["kind"].as_str().unwrap())
                        && s["name"].is_string()),
                "{}",
                t.id
            );
            assert!(
                info["themes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|th| th["name"].is_string()
                        && th["color"].as_str().is_some_and(|c| c.starts_with('#'))),
                "{}",
                t.id
            );
        }
        assert!(built.iter().any(|t| t.template.as_ref().unwrap()["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["maxLen"].as_u64() > Some(0) && f["name"].is_string())));
        assert_eq!(lib.list("nope").unwrap_err().code, "invalid");
    }
}
