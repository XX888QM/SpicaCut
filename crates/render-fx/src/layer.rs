
use crate::ease::Ease;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Clip {
    None = 0,
    Circle = 1,
    Diamond = 2,
    Star = 3,
    Slash = 4,
    Blinds = 5,
    Clock = 6,
    Doors = 7,
    Wipe = 8,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct LayerState {
    pub tx: f32,
    pub ty: f32,
    pub scale: f32,
    pub rotate: f32,
    pub rotate_y: f32,
    pub opacity: f32,
    pub blur: f32,
    pub brightness: f32,
    pub saturate: f32,
    pub clip: Clip,
    pub clip_k: f32,
    pub visible: bool,
}

impl Default for LayerState {
    fn default() -> Self {
        LayerState { tx: 0.0, ty: 0.0, scale: 1.0, rotate: 0.0, rotate_y: 0.0, opacity: 1.0, blur: 0.0, brightness: 1.0, saturate: 1.0, clip: Clip::None, clip_k: 1.0, visible: true }
    }
}

impl LayerState {
    pub fn hidden() -> Self {
        LayerState { visible: false, ..Default::default() }
    }

    pub fn then(self, o: LayerState) -> LayerState {
        LayerState {
            tx: self.tx + o.tx,
            ty: self.ty + o.ty,
            scale: self.scale * o.scale,
            rotate: self.rotate + o.rotate,
            rotate_y: self.rotate_y + o.rotate_y,
            opacity: self.opacity * o.opacity,
            blur: self.blur + o.blur,
            brightness: self.brightness * o.brightness,
            saturate: self.saturate * o.saturate,
            clip: if o.clip != Clip::None { o.clip } else { self.clip },
            clip_k: if o.clip != Clip::None { o.clip_k } else { self.clip_k },
            visible: self.visible && o.visible,
        }
    }

    pub fn is_identity(&self) -> bool {
        *self == LayerState::default()
    }

    pub(crate) fn pack(&self, short_side: f32) -> [[f32; 4]; 4] {
        let r = std::f32::consts::PI / 180.0;
        [
            [self.tx, self.ty, self.scale, self.rotate * r],
            [self.rotate_y * r, self.opacity, self.blur * short_side / 1080.0, self.brightness],
            [self.saturate, self.clip as u32 as f32, self.clip_k, if self.visible { 1.0 } else { 0.0 }],
            [0.0; 4],
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum P {
    Tx,
    Ty,
    Scale,
    Rot,
    Ry,
    Opacity,
    Blur,
    Bright,
    Sat,
    ClipK,
}

impl P {
    fn base(self) -> f32 {
        match self {
            P::Tx | P::Ty | P::Rot | P::Ry | P::Blur => 0.0,
            P::Scale | P::Opacity | P::Bright | P::Sat | P::ClipK => 1.0,
        }
    }
}

pub type Kf = (f32, &'static [(P, f32)]);

#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub kf: &'static [Kf],
    pub ease: Ease,
    pub clip: Clip,
}

impl Motion {
    pub const NONE: Motion = Motion { kf: &[], ease: Ease::Linear, clip: Clip::None };

    pub fn at(&self, u: f32) -> LayerState {
        let u = u.clamp(0.0, 1.0);
        let v = |p: P| self.value(p, u);
        LayerState {
            tx: v(P::Tx),
            ty: v(P::Ty),
            scale: v(P::Scale),
            rotate: v(P::Rot),
            rotate_y: v(P::Ry),
            opacity: v(P::Opacity),
            blur: v(P::Blur),
            brightness: v(P::Bright),
            saturate: v(P::Sat),
            clip: self.clip,
            clip_k: if self.clip == Clip::None { 1.0 } else { v(P::ClipK) },
            visible: true,
        }
    }

    fn value(&self, p: P, u: f32) -> f32 {
        let mut pts: Vec<(f32, f32)> = self.kf.iter().filter_map(|(at, props)| props.iter().find(|(q, _)| *q == p).map(|(_, v)| (*at, *v))).collect();
        if pts.first().is_none_or(|x| x.0 > 0.0) {
            pts.insert(0, (0.0, p.base()));
        }
        if pts.last().is_none_or(|x| x.0 < 1.0) {
            pts.push((1.0, p.base()));
        }
        for w in pts.windows(2) {
            let ((a, va), (b, vb)) = (w[0], w[1]);
            if u <= b {
                let k = if b > a { (u - a) / (b - a) } else { 1.0 };
                return va + (vb - va) * self.ease.at(k);
            }
        }
        pts.last().map_or(p.base(), |x| x.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ease::Ease;

    #[test]
    fn per_property_tracks() {
        const M: Motion = Motion { kf: &[(0.0, &[(P::Opacity, 0.0), (P::Scale, 0.55)]), (0.45, &[(P::Opacity, 1.0)])], ease: Ease::Linear, clip: Clip::None };
        let s = M.at(0.45);
        assert!((s.opacity - 1.0).abs() < 1e-5);
        assert!((s.scale - (0.55 + 0.45 * 0.45)).abs() < 1e-4);
        assert!((M.at(1.0).scale - 1.0).abs() < 1e-5);
        assert!(M.at(0.0).opacity.abs() < 1e-5);
    }

    #[test]
    fn combine() {
        let a = LayerState { tx: 0.1, scale: 2.0, opacity: 0.5, ..Default::default() };
        let b = LayerState { tx: 0.2, scale: 0.5, opacity: 0.5, ..Default::default() };
        let c = a.then(b);
        assert!((c.tx - 0.3).abs() < 1e-6 && (c.scale - 1.0).abs() < 1e-6 && (c.opacity - 0.25).abs() < 1e-6);
        assert!(LayerState::default().is_identity());
    }
}
