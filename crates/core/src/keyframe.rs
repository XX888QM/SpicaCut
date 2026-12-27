
use crate::model::Clip;
use crate::time::Us;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Prop {
    X,
    Y,
    ScaleX,
    ScaleY,
    Rotation,
    Opacity,
    Volume,
    Brightness,
    Contrast,
    Saturation,
    Exposure,
    Highlights,
    Shadows,
    Temperature,
    Tint,
    Sharpen,
    Vignette,
    Grain,
    Blur,
    Glow,
    Hue,
    Grayscale,
    Invert,
    CropLeft,
    CropTop,
    CropRight,
    CropBottom,
    MaskX,
    MaskY,
    MaskW,
    MaskH,
    MaskRotation,
    MaskFeather,
}

impl Prop {
    pub const ALL: [Prop; 33] = [
        Prop::X,
        Prop::Y,
        Prop::ScaleX,
        Prop::ScaleY,
        Prop::Rotation,
        Prop::Opacity,
        Prop::Volume,
        Prop::Brightness,
        Prop::Contrast,
        Prop::Saturation,
        Prop::Exposure,
        Prop::Highlights,
        Prop::Shadows,
        Prop::Temperature,
        Prop::Tint,
        Prop::Sharpen,
        Prop::Vignette,
        Prop::Grain,
        Prop::Blur,
        Prop::Glow,
        Prop::Hue,
        Prop::Grayscale,
        Prop::Invert,
        Prop::CropLeft,
        Prop::CropTop,
        Prop::CropRight,
        Prop::CropBottom,
        Prop::MaskX,
        Prop::MaskY,
        Prop::MaskW,
        Prop::MaskH,
        Prop::MaskRotation,
        Prop::MaskFeather,
    ];

    pub fn slot(self, c: &mut Clip) -> Option<&mut f64> {
        let v = &mut c.visual;
        let t = &mut v.transform;
        let a = &mut v.adjust;
        Some(match self {
            Prop::X => &mut t.x,
            Prop::Y => &mut t.y,
            Prop::ScaleX => &mut t.scale_x,
            Prop::ScaleY => &mut t.scale_y,
            Prop::Rotation => &mut t.rotation,
            Prop::Opacity => &mut v.opacity,
            Prop::Volume => &mut c.audio.volume,
            Prop::Brightness => &mut a.brightness,
            Prop::Contrast => &mut a.contrast,
            Prop::Saturation => &mut a.saturation,
            Prop::Exposure => &mut a.exposure,
            Prop::Highlights => &mut a.highlights,
            Prop::Shadows => &mut a.shadows,
            Prop::Temperature => &mut a.temperature,
            Prop::Tint => &mut a.tint,
            Prop::Sharpen => &mut a.sharpen,
            Prop::Vignette => &mut a.vignette,
            Prop::Grain => &mut a.grain,
            Prop::Blur => &mut a.blur,
            Prop::Glow => &mut a.glow,
            Prop::Hue => &mut a.hue,
            Prop::Grayscale => &mut a.grayscale,
            Prop::Invert => &mut a.invert,
            Prop::CropLeft => &mut v.crop.left,
            Prop::CropTop => &mut v.crop.top,
            Prop::CropRight => &mut v.crop.right,
            Prop::CropBottom => &mut v.crop.bottom,
            Prop::MaskX => &mut v.mask.as_mut()?.x,
            Prop::MaskY => &mut v.mask.as_mut()?.y,
            Prop::MaskW => &mut v.mask.as_mut()?.w,
            Prop::MaskH => &mut v.mask.as_mut()?.h,
            Prop::MaskRotation => &mut v.mask.as_mut()?.rotation,
            Prop::MaskFeather => &mut v.mask.as_mut()?.feather,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    Hold,
}

impl Ease {
    pub fn apply(self, x: f64) -> f64 {
        if self == Ease::Hold || x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        match self {
            Ease::Linear | Ease::Hold => x,
            Ease::EaseIn => bezier(0.42, 0.0, 1.0, 1.0, x),
            Ease::EaseOut => bezier(0.0, 0.0, 0.58, 1.0, x),
            Ease::EaseInOut => bezier(0.42, 0.0, 0.58, 1.0, x),
        }
    }
}

fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    let f = |a: f64, b: f64, t: f64| 3.0 * a * t * (1.0 - t).powi(2) + 3.0 * b * t * t * (1.0 - t) + t.powi(3);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if f(x1, x2, mid) < x {
            lo = mid
        } else {
            hi = mid
        }
    }
    f(y1, y2, (lo + hi) / 2.0)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub at: Us,
    pub value: f64,
    #[serde(default, skip_serializing_if = "is_linear")]
    pub ease: Ease,
}
fn is_linear(e: &Ease) -> bool {
    *e == Ease::Linear
}

pub fn sample(keys: &[Keyframe], at: Us, prop: Prop) -> Option<f64> {
    let first = keys.first()?;
    let endpoint = |k: &Keyframe| if prop == Prop::Volume { k.value.max(0.0) } else { k.value };
    if at <= first.at {
        return Some(endpoint(first));
    }
    for w in keys.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if at < b.at {
            let x = a.ease.apply(at.abs_diff(a.at) as f64 / b.at.abs_diff(a.at).max(1) as f64);
            return Some(if prop == Prop::Volume {
                let (ca, cb) = (a.value.max(0.0).cbrt(), b.value.max(0.0).cbrt());
                (ca + (cb - ca) * x).powi(3)
            } else {
                a.value + (b.value - a.value) * x
            });
        }
    }
    keys.last().map(endpoint)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(at: Us, value: f64, ease: Ease) -> Keyframe {
        Keyframe { at, value, ease }
    }

    #[test]
    fn interpolation() {
        let keys = [k(0, 0.0, Ease::Linear), k(1000, 100.0, Ease::Hold), k(2000, 0.0, Ease::Linear)];
        assert_eq!(sample(&keys, -5, Prop::X), Some(0.0));
        assert_eq!(sample(&keys, 500, Prop::X), Some(50.0));
        assert_eq!(sample(&keys, 1500, Prop::X), Some(100.0));
        assert_eq!(sample(&keys, 9000, Prop::X), Some(0.0));
        assert_eq!(sample(&[], 0, Prop::X), None);
        let vol = [k(0, 1.0, Ease::Linear), k(1000, 0.0, Ease::Linear)];
        assert!((sample(&vol, 500, Prop::Volume).unwrap() - 0.125).abs() < 1e-9);
    }

    #[test]
    fn css_easings() {
        assert!((Ease::EaseInOut.apply(0.5) - 0.5).abs() < 1e-6);
        assert!(Ease::EaseIn.apply(0.3) < 0.3);
        assert!(Ease::EaseOut.apply(0.3) > 0.3);
        assert_eq!(Ease::EaseIn.apply(1.0), 1.0);
    }
}
