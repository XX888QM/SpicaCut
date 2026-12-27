
use crate::model::{Body, Clip, Music, Template, Theme};
use crate::shelf::TextTemplate;

pub const PREFIX: &str = "text:";

pub const ROOM: f32 = 1.25;

pub fn wrap(t: &TextTemplate, secs: f64) -> Template {
    let secs = if secs.is_finite() && secs > 0.1 { secs } else { 4.0 };
    Template {
        id: format!("{PREFIX}{}", t.id),
        name: t.name.clone(),
        group: t.group.clone(),
        about: String::new(),
        stage: crate::model::Size { w: t.size.w * ROOM, h: t.size.h * ROOM },
        music: Music { id: String::new(), file: String::new(), license: String::new(), beat: 1.0, from: 0.0 },
        beats: secs,
        cover: secs / 2.0,
        talk: false,
        themes: vec![Theme { name: "默认".into(), vars: t.vars.clone() }],
        placeholder: vec![],
        fields: t.fields.clone(),
        slots: vec![],
        clips: vec![Clip { track: 0, start: 0.0, beats: secs, name: t.name.clone(), body: Body::Layer { root: Box::new(t.root.clone()) } }],
        fonts: vec![],
        samples: vec![],
    }
}
