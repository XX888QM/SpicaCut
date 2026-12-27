
#[derive(Clone, Copy, Debug)]
pub struct Effect {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub(crate) kind: u32,
    pub distort: bool,
    pub poster: (f32, bool),
}

pub const GROUPS: &[(&str, &str)] = &[("mood", "氛围"), ("season", "天气节日"), ("film", "胶片复古"), ("power", "动感"), ("common", "常用"), ("look", "风格上层")];

const fn e(id: &'static str, name: &'static str, group: &'static str, kind: u32, poster: (f32, bool)) -> Effect {
    Effect { id, name, group, kind, distort: kind >= 50, poster }
}
const D: (f32, bool) = (1.35, false);
const DARK: (f32, bool) = (1.35, true);

pub const EFFECTS: &[Effect] = &[
    e("bokeh", "光斑", "mood", 1, DARK),
    e("gold", "金粉", "mood", 2, DARK),
    e("stars", "星光", "mood", 3, DARK),
    e("fireflies", "萤火", "mood", 4, DARK),
    e("leak", "漏光", "mood", 5, (2.0, false)),
    e("rays", "光束", "mood", 6, D),
    e("bubbles", "气泡", "mood", 7, D),
    e("snow", "下雪", "season", 8, DARK),
    e("rain", "下雨", "season", 9, DARK),
    e("petals", "花瓣", "season", 10, D),
    e("confetti", "彩带", "season", 11, D),
    e("fireworks", "烟花", "season", 12, (2.2, true)),
    e("hearts", "爱心", "season", 13, D),
    e("speckle", "颗粒", "film", 14, D),
    e("oldfilm", "老电影", "film", 15, D),
    e("camcorder", "录像机", "film", 16, D),
    e("bars", "电影宽屏", "film", 17, D),
    e("vignette", "暗角", "film", 18, D),
    e("focus", "聚焦线", "power", 19, D),
    e("neon", "霓虹边框", "power", 20, DARK),
    e("strobe", "节拍闪光", "power", 21, (1.04, true)),
    e("glitch-shake", "故障", "common", 50, D),
    e("rgb-split", "RGB分离", "common", 51, D),
    e("shake", "抖动", "common", 52, D),
    e("zoom-pulse", "缩放脉冲", "common", 53, D),
    e("vignette-pulse", "暗角呼吸", "common", 54, D),
    e("look-cinema", "电影感上层", "look", 30, D),
    e("look-warm", "温暖日常上层", "look", 31, D),
    e("look-dynamic", "动感上层", "look", 32, D),
    e("look-fresh", "日系清新上层", "look", 33, D),
    e("look-retro", "复古胶片上层", "look", 34, D),
    e("look-mono", "黑白纪实上层", "look", 35, D),
    e("look-cyber", "赛博上层", "look", 36, D),
];

pub fn find(id: &str) -> Option<&'static Effect> {
    let id = id.trim_start_matches("effects/").trim_start_matches("yx-");
    EFFECTS.iter().find(|x| x.id == id)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectParams {
    pub intensity: f32,
    pub speed: f32,
    pub seed: u32,
}

impl Default for EffectParams {
    fn default() -> Self {
        EffectParams { intensity: 1.0, speed: 1.0, seed: 0 }
    }
}

impl EffectParams {
    pub fn from_map<'a>(params: impl IntoIterator<Item = (&'a String, &'a f64)>) -> Self {
        let mut p = EffectParams::default();
        for (k, &v) in params {
            if !v.is_finite() {
                continue;
            }
            match k.as_str() {
                "intensity" => p.intensity = v.clamp(0.0, 1.0) as f32,
                "speed" => p.speed = v.clamp(0.25, 4.0) as f32,
                "seed" => p.seed = v.clamp(0.0, 999.0) as u32,
                _ => {}
            }
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn counts_and_params() {
        assert_eq!(EFFECTS.iter().filter(|x| !matches!(x.group, "common" | "look")).count(), 21);
        assert_eq!(find("effects/yx-snow").unwrap().name, "下雪");
        let m: BTreeMap<String, f64> = [("intensity".into(), 3.0), ("seed".into(), 7.0), ("speed".into(), f64::NAN)].into();
        let p = EffectParams::from_map(&m);
        assert_eq!(p, EffectParams { intensity: 1.0, speed: 1.0, seed: 7 });
        let mut kinds: Vec<_> = EFFECTS.iter().map(|x| x.kind).collect();
        kinds.sort();
        kinds.dedup();
        assert_eq!(kinds.len(), EFFECTS.len());
    }
}
