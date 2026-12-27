
use crate::model::Template;
use crate::shelf::{ClipMotion, Sticker, TextTemplate, WordArt};

pub const GROUPS: [(&str, &str); 14] = [
    ("car", "汽车租车"),
    ("food", "美食探店"),
    ("beauty", "美业美甲"),
    ("fit", "健身运动"),
    ("home", "房产装修"),
    ("wear", "服装带货"),
    ("edu", "教育培训"),
    ("trip", "旅游民宿"),
    ("fest", "节日促销"),
    ("open", "开业招聘"),
    ("vlog", "生活日常"),
    ("talk", "口播包装"),
    ("goods", "产品种草"),
    ("praise", "好评晒单"),
];

macro_rules! templates {
    ($($id:literal),* $(,)?) => {
        pub const TEMPLATE_JSON: &[(&str, &str)] = &[$(($id, include_str!(concat!("../assets/templates/", $id, ".json")))),*];
    };
}

templates!(
    "burn", "card", "class", "diary", "double", "film", "goods", "hero", "hire", "house", "live", "look", "market", "menu", "moon", "nail", "opening", "party", "pick", "praise", "promo",
    "reno", "road", "salon", "show", "spring", "stay", "talk", "tips", "visit",
);

fn load<T: serde::de::DeserializeOwned>(name: &str, json: &str) -> T {
    serde_json::from_str(json).unwrap_or_else(|e| panic!("自带的 {name} 坏了：{e}"))
}

pub fn templates() -> Vec<Template> {
    TEMPLATE_JSON.iter().map(|(id, j)| load(id, j)).collect()
}

pub fn text_templates() -> Vec<TextTemplate> {
    load("texts.json", include_str!("../assets/texts.json"))
}

pub fn word_arts() -> Vec<WordArt> {
    load("looks.json", include_str!("../assets/looks.json"))
}

pub fn stickers() -> Vec<Sticker> {
    load("stickers.json", include_str!("../assets/stickers.json"))
}

pub fn clip_motions() -> Vec<ClipMotion> {
    load("motions.json", include_str!("../assets/motions.json"))
}
