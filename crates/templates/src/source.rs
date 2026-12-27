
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

#[cfg(test)]
mod text_tests {
    use super::*;

    #[test]
    fn 文字模板能当模板片段用() {
        for t in crate::text_templates() {
            let (tpl, inst) = resolve(&format!("text:{}", t.id), &serde_json::json!({ "secs": 3.0 })).unwrap();
            assert_eq!(inst.duration, 3_000_000, "{}", t.id);
            assert!(inst.music.is_none());
            assert_eq!((tpl.stage.w, tpl.stage.h), (t.size.w * crate::textclip::ROOM, t.size.h * crate::textclip::ROOM));
            assert_eq!(inst.clips.len(), 1);
        }
        let ok = serde_json::json!({ "fill": { "texts": { "t.1": "新标题" } } });
        assert!(resolve("text:rail", &ok).is_ok());
        let bad = serde_json::json!({ "fill": { "texts": { "t.1": "字".repeat(60) } } });
        assert!(resolve("text:rail", &bad).unwrap_err().contains("最多"));
        assert!(resolve("text:nope", &serde_json::Value::Null).is_err());
    }

    #[test]
    fn 放上以后改字改颜色换素材() {
        let p = serde_json::json!({ "secs": 4.0, "fill": { "texts": { "t.1": "全新标题" }, "vars": { "accent": "#FF0000" } } });
        let (_, inst) = resolve("text:rail", &p).unwrap();
        assert_eq!(inst.vars.get("accent").map(String::as_str), Some("#FF0000"));
        let words = format!("{:?}", inst.clips[0].body);
        assert!(words.contains("全新标题") && !words.contains("标题写在这里"), "改的字没进模板");
        assert!(words.contains("一句话说清楚"), "没改的那句该是默认的字");
        let p = serde_json::json!({ "fill": { "media": [{ "path": "a.jpg", "video": false }, { "path": "b.mp4", "video": true, "secs": 3.0 }], "vars": { "b": "#00FF00" } } });
        let (t, inst) = resolve("burn", &p).unwrap();
        assert_eq!(inst.vars.get("b").map(String::as_str), Some("#00FF00"));
        assert_eq!(inst.slot_media.len(), t.slots.len());
        assert_eq!(inst.slot_media[1].as_ref().map(|m| m.path.as_str()), Some("b.mp4"));
        assert_eq!(inst.slot_media[2].as_ref().map(|m| m.path.as_str()), Some("a.jpg"));
        assert!(resolve("burn", &serde_json::json!({ "fill": { "vars": { "nope": "#000000" } } })).is_err());
    }
}
