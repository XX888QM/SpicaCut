
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SlotSpec {
    pub name: String,
    pub secs: f64,
    pub kind: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldSpec {
    pub id: String,
    pub name: String,
    pub default: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lines: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_len: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ThemeSpec {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TemplateSpec {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub make: Option<&'static str>,
    pub slots: Vec<SlotSpec>,
    pub fields: Vec<FieldSpec>,
    pub themes: Vec<ThemeSpec>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub talk: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secs: Option<f64>,
}

fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub fn template_specs() -> Vec<TemplateSpec> {
    let made = crate::make::sets().into_iter().map(|s| TemplateSpec {
        id: format!("make:{}", s.id),
        name: s.name.into(),
        make: Some(s.id),
        slots: vec![],
        fields: s
            .fields
            .iter()
            .map(|[id, name, kind, hint]| FieldSpec { id: id.to_string(), name: name.to_string(), default: String::new(), lines: matches!(*kind, "lines" | "times"), max_len: None, kind: Some(kind), hint: Some(hint) })
            .collect(),
        themes: s.themes.iter().map(|(id, name)| ThemeSpec { name: name.to_string(), color: crate::make::theme_color(s.id, id), id: Some(id) }).collect(),
        talk: s.id == "talk",
        secs: None,
    });
    let built = crate::builtin::templates().into_iter().map(|t| {
        let secs = |beats: f64| r3(beats * t.music.beat);
        TemplateSpec {
            id: t.id.clone(),
            name: t.name.clone(),
            make: None,
            slots: t.slots.iter().enumerate().map(|(i, s)| SlotSpec { name: s.label.clone(), secs: secs(s.beats), kind: if t.talk && i == 0 { "video" } else { "any" } }).collect(),
            fields: t.fields.iter().map(|f| FieldSpec { id: f.id.clone(), name: f.label.clone(), default: f.default.clone(), lines: f.default.contains('\n'), max_len: Some(f.max_len), kind: None, hint: None }).collect(),
            themes: t.themes.iter().map(|th| ThemeSpec { name: th.name.clone(), color: th.vars.get("a").cloned(), id: None }).collect(),
            talk: t.talk,
            secs: Some(secs(t.beats)),
        }
    });
    made.chain(built).collect()
}
