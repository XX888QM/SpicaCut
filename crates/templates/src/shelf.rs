
use crate::frame::{frame, Env, Layer};
use crate::model::{Anim, Field, Fill, Filter, Kind, Len, Node, Size, TextStyle};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextTemplate {
    pub id: String,
    pub name: String,
    pub group: String,
    pub size: Size,
    pub fit: f32,
    #[serde(default)]
    pub low: bool,
    pub fields: Vec<Field>,
    pub vars: BTreeMap<String, String>,
    #[serde(default)]
    pub var_labels: BTreeMap<String, String>,
    pub root: Node,
}

impl TextTemplate {
    pub fn frame(&self, t: f64, len: f64, texts: &BTreeMap<String, String>, vars: &BTreeMap<String, String>, measure: &dyn crate::layout::Measure) -> Layer {
        let mut root = self.root.clone();
        fill_texts(&mut root, texts);
        let mut all = self.vars.clone();
        all.extend(vars.clone());
        let font = all.get("font").cloned().unwrap_or_else(|| "hei".into());
        let env = Env { ctx: crate::layout::Ctx { stage: (self.size.w, self.size.h), measure, font }, vars: &all };
        let mut f = frame(&root, t, len, &env);
        if let Some(b) = f.kids.first_mut() {
            let k = (0.97 * self.size.w / b.w).min(0.97 * self.size.h / b.h);
            if k < 0.99 {
                let (cx, cy) = (self.size.w / 2.0, self.size.h / 2.0);
                let s = [k, 0.0, 0.0, k, cx - k * cx, cy - k * cy];
                b.m = crate::frame::mul(&s, &b.m);
            }
        }
        f
    }
}

fn fill_texts(n: &mut Node, texts: &BTreeMap<String, String>) {
    if let Kind::Text { text, field: Some(f) } = &mut n.kind {
        if let Some(v) = texts.get(f) {
            *text = v.clone();
        }
    }
    for c in &mut n.children {
        fill_texts(c, texts);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WordArt {
    pub id: String,
    pub name: String,
    pub about: String,
    pub style: TextStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plate: Option<Plate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plate {
    pub fill: Vec<Fill>,
    pub padding: [Len; 4],
    #[serde(default)]
    pub radius: Len,
}

impl WordArt {
    pub fn node(&self, text: &str, size: f32) -> Node {
        let mut style = self.style.clone();
        style.size = Len::px(size);
        let mut n = Node { kind: Kind::Text { text: text.into(), field: None }, text: Some(style), ..Default::default() };
        n.layout.hug = true;
        if let Some(p) = &self.plate {
            n.look.fill = p.fill.clone();
            n.layout.padding = p.padding;
            n.look.radius = [p.radius; 4];
        }
        n.look.filters = self.filters.clone();
        n
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sticker {
    pub id: String,
    pub name: String,
    pub group: String,
    #[serde(default)]
    pub idle: Option<String>,
    #[serde(default)]
    pub draw: bool,
    pub svg: String,
    pub enter: Anim,
    #[serde(default)]
    pub idle_anim: Option<Anim>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipMotion {
    pub id: String,
    pub name: String,
    pub slot: String,
    pub anim: Anim,
}

pub fn sticker(id: &str) -> Option<Sticker> {
    let id = id.trim_start_matches("stickers/").trim_start_matches("yx-");
    crate::builtin::stickers().into_iter().find(|s| s.id == id)
}

impl Sticker {
    pub fn svg_drawn(&self, p: f32) -> String {
        if !self.draw || p >= 0.999 {
            return self.svg.clone();
        }
        let p = p.clamp(0.0, 1.0);
        let mut out = String::with_capacity(self.svg.len() + 64);
        let mut rest = self.svg.as_str();
        while let Some(i) = rest.find("<path class=\"draw\"") {
            out.push_str(&rest[..i]);
            let end = rest[i..].find("/>").map(|j| i + j + 2).unwrap_or(rest.len());
            let tag = &rest[i..end];
            let len = tag
                .split(" d=\"")
                .nth(1)
                .and_then(|x| x.split('"').next())
                .and_then(|d| crate::path::parse(d).ok())
                .map(|poly| poly.length())
                .unwrap_or(100.0);
            let shown = (len * p).max(0.0);
            let tag = tag.replacen(" pathLength=\"100\"", "", 1).replacen("/>", &format!(" stroke-dasharray=\"{shown} {}\"/>", len + 1.0), 1);
            out.push_str(&tag);
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    }
}
