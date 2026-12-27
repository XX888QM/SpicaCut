
use crate::instance::{FillIn, Instance};
use crate::model::Template;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateParams {
    #[serde(default)]
    pub fill: FillIn,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub make: Option<MakeParams>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub captions: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub wide: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secs: Option<f64>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MakeParams {
    pub set: String,
    pub theme: String,
    pub input: crate::make::MakeInput,
}

pub fn resolve(template: &str, params: &serde_json::Value) -> Result<(Template, Instance), String> {
    let p: TemplateParams = if params.is_null() { TemplateParams::default() } else { serde_json::from_value(params.clone()).map_err(|e| format!("模板参数不对：{e}"))? };
    if let Some(m) = &p.make {
        let made = crate::make::make_with(&m.set, &m.theme, &m.input, crate::make::Look { wide: p.wide, captions: p.captions })?;
        let fill = FillIn { media: made.media.clone(), ..p.fill.clone() };
        let inst = made.template.instantiate(&fill)?;
        return Ok((made.template, inst));
    }
    if let Some(tid) = template.strip_prefix(crate::textclip::PREFIX) {
        let tt = crate::builtin::text_templates().into_iter().find(|t| t.id == tid).ok_or_else(|| format!("没有这个文字模板：{tid}"))?;
        let t = crate::textclip::wrap(&tt, p.secs.unwrap_or(4.0));
        let mut inst = t.instantiate(&p.fill)?;
        inst.music = None;
        return Ok((t, inst));
    }
    let id = template.trim_start_matches("templates/").trim_start_matches("yx-");
    let t = crate::builtin::templates().into_iter().find(|t| t.id == id).ok_or_else(|| format!("没有这个模板：{template}"))?;
    let mut inst = t.instantiate(&p.fill)?;
    if p.captions {
        crate::instance::make_room(&mut inst, (t.stage.w, t.stage.h));
    }
    Ok((t, inst))
}
