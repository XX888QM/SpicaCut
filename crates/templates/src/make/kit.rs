
use crate::model::{At, Anim, ClipShape, Key, Len, Props};

pub fn out(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(4)
}
pub fn ein(x: f32) -> f32 {
    x.powi(3)
}
pub fn out2(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(2)
}
pub fn io(x: f32) -> f32 {
    if x < 0.5 {
        4.0 * x.powi(3)
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
    }
}
pub fn back(x: f32) -> f32 {
    1.0 + 2.7 * (x - 1.0).powi(3) + 1.7 * (x - 1.0).powi(2)
}
pub fn clamp(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}
pub fn p(t: f32, at: f32, dur: f32) -> f32 {
    clamp((t - at) / dur.max(1e-6))
}

const REM: f32 = 100.0;

fn in_props(kind: &str, x: f32) -> Props {
    let mv = |dx: f32, dy: f32, o: f32| Props { translate: Some([Len::px(dx * REM), Len::px(dy * REM)]), opacity: Some(clamp(o)), ..Default::default() };
    match kind {
        "up" => mv(0.0, (1.0 - x) * 0.9, x * 2.5),
        "down" => mv(0.0, (x - 1.0) * 0.9, x * 2.5),
        "left" => mv((x - 1.0) * 3.0, 0.0, x * 2.0),
        "right" => mv((1.0 - x) * 3.0, 0.0, x * 2.0),
        "wipe" => Props {
            translate: Some([Len::px((x - 1.0) * 0.4 * REM), Len::px(0.0)]),
            clip: Some(ClipShape::Inset { sides: [Len::px(-50.0), Len::pct((1.0 - x) * 101.0), Len::px(-50.0), Len::px(-50.0)], round: Len::default() }),
            opacity: Some(1.0),
            ..Default::default()
        },
        "open" => Props {
            clip: Some(ClipShape::Inset { sides: [Len::pct((1.0 - x) * 50.0), Len::px(0.0), Len::pct((1.0 - x) * 50.0), Len::px(0.0)], round: Len::px(34.0) }),
            opacity: Some(1.0),
            ..Default::default()
        },
        "pop" => Props { scale: Some([0.55 + 0.45 * x; 2]), opacity: Some(clamp(x * 3.0)), ..Default::default() },
        "slam" => Props { scale: Some([1.0 + (1.0 - x) * 1.5; 2]), opacity: Some(clamp(x * 2.0)), ..Default::default() },
        _ => Props { opacity: Some(clamp(x)), ..Default::default() },
    }
}

pub fn sampled(name: &str, delay: At, dur: f64, n: usize, f: impl Fn(f32) -> Props) -> Anim {
    Anim {
        name: name.into(),
        delay,
        dur: At::secs(dur.max(1e-3)),
        ease: crate::model::ease::LINEAR,
        count: 1.0,
        forever: false,
        alternate: false,
        reverse: false,
        hold_before: true,
        hold_after: true,
        keys: (0..=n).map(|i| {
            let u = i as f32 / n as f32;
            Key { at: u, props: f(u) }
        }).collect(),
    }
}

pub fn data_in_out(din: Option<&str>, dout: Option<&str>) -> Vec<Anim> {
    let mut out_v = Vec::new();
    if let Some(d) = din {
        let w: Vec<&str> = d.split_whitespace().collect();
        let at: f64 = w.first().and_then(|x| x.parse().ok()).unwrap_or(0.0);
        let kind = w.get(1).copied().unwrap_or("fade").to_string();
        let dur: f64 = w.get(2).and_then(|x| x.parse().ok()).unwrap_or(0.5);
        let ease: fn(f32) -> f32 = match kind.as_str() {
            "pop" => back,
            _ => out,
        };
        out_v.push(sampled(&format!("in-{kind}"), At::secs(at), dur, 16, |u| in_props(&kind, ease(u))));
    }
    if let Some(d) = dout {
        let w: Vec<&str> = d.split_whitespace().collect();
        let before: f64 = w.first().and_then(|x| x.parse().ok()).unwrap_or(0.3);
        let kind = w.get(1).copied().unwrap_or("fade").to_string();
        let mut a = sampled(&format!("out-{kind}"), At { secs: -before, len: 1.0 }, before.min(0.32), 12, |u| in_props(&kind, 1.0 - ein(u)));
        a.hold_before = false;
        out_v.push(a);
    }
    out_v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 进出场表() {
        let a = data_in_out(Some("0.1 up .4"), Some(".3 fade"));
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].delay.secs, 0.1);
        assert_eq!(a[0].keys[0].props.opacity, Some(0.0));
        assert_eq!(a[0].keys.last().unwrap().props.translate.unwrap()[1].px, 0.0);
        assert_eq!((a[1].delay.secs, a[1].delay.len), (-0.3, 1.0));
        assert_eq!(a[1].keys.last().unwrap().props.opacity, Some(0.0));
    }
}
