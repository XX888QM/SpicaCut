
use crate::time::{Us, SECOND};
use serde::{Deserialize, Serialize};

pub const FACES_DIR: &str = ".yunxin/faces";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FacePoints {
    pub spans: Vec<FaceSpan>,
}

pub const MESH: [u16; 95] = [
    10, 338, 297, 332, 284, 251, 389, 356, 454, 323, 361, 288, 397, 365, 379, 378, 400, 377, 152, 148, 176, 149, 150, 136, 172, 58, 132, 93, 234, 127, 162, 21, 54, 103, 67, 109,
    33, 160, 158, 133, 153, 144, 362, 385, 387, 263, 373, 380,
    61, 40, 37, 0, 267, 270, 291, 321, 314, 17, 84, 91, 78, 81, 13, 311, 308, 402, 14, 178,
    70, 63, 105, 66, 107, 55, 65, 52, 53, 46, 336, 296, 334, 293, 300, 276, 283, 282, 295, 285,
    50, 101, 205, 280, 330, 425, 1,
];
pub mod mesh {
    use std::ops::Range;
    pub const OVAL: Range<usize> = 0..36;
    pub const LEFT_EYE: Range<usize> = 36..42;
    pub const RIGHT_EYE: Range<usize> = 42..48;
    pub const LIPS: Range<usize> = 48..60;
    pub const INNER_LIPS: Range<usize> = 60..68;
    pub const LEFT_BROW: Range<usize> = 68..78;
    pub const RIGHT_BROW: Range<usize> = 78..88;
    pub const LEFT_CHEEK: Range<usize> = 88..91;
    pub const RIGHT_CHEEK: Range<usize> = 91..94;
    pub const NOSE_TIP: usize = 94;
    pub fn slot(id: u16) -> Option<usize> {
        super::MESH.iter().position(|&x| x == id)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FaceSpan {
    pub from: Us,
    pub fps: f64,
    pub count: usize,
    pub faces: Vec<FaceRun>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mesh: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FaceRun {
    pub start: usize,
    pub frames: Vec<[f32; 15]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mesh: Vec<Vec<f32>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FacePose {
    pub eyes: [[f32; 2]; 2],
    pub nose: [f32; 2],
    pub mouth: [[f32; 2]; 2],
    pub bbox: [f32; 4],
    pub weight: f32,
    pub mesh: Vec<[f32; 2]>,
}

impl FacePose {
    pub fn from_row(r: &[f32; 15]) -> FacePose {
        FacePose { eyes: [[r[0], r[1]], [r[2], r[3]]], nose: [r[4], r[5]], mouth: [[r[6], r[7]], [r[8], r[9]]], bbox: [r[10], r[11], r[12], r[13]], weight: r[14], mesh: Vec::new() }
    }

    pub fn eyes_open(&self, size: [f32; 2]) -> Option<f32> {
        eye_openness(&self.mesh, size)
    }
}

pub fn eye_openness(mesh: &[[f32; 2]], size: [f32; 2]) -> Option<f32> {
    if mesh.len() != MESH.len() {
        return None;
    }
    let d = |a: usize, b: usize| ((mesh[a][0] - mesh[b][0]) * size[0]).hypot((mesh[a][1] - mesh[b][1]) * size[1]);
    let one = |e: std::ops::Range<usize>| (d(e.start + 1, e.start + 5) + d(e.start + 2, e.start + 4)) / (2.0 * d(e.start, e.start + 3)).max(1e-6);
    Some((one(mesh::LEFT_EYE) + one(mesh::RIGHT_EYE)) / 2.0)
}

impl FaceSpan {
    pub fn end(&self) -> Us {
        self.from + (self.count as f64 * SECOND as f64 / self.fps.max(1e-6)).round() as Us
    }
}

impl FacePoints {
    pub fn parse(text: &str) -> Option<FacePoints> {
        serde_json::from_str(text).ok()
    }

    pub fn at(&self, m: Us) -> Vec<FacePose> {
        let Some(s) = self.span_at(m) else { return vec![] };
        let k = ((m - s.from) as f64 * s.fps / SECOND as f64).round() as usize;
        s.faces
            .iter()
            .filter_map(|f| {
                let i = k.checked_sub(f.start)?;
                let mut p = FacePose::from_row(f.frames.get(i)?);
                p.mesh = f.mesh.get(i).map(|v| v.chunks_exact(2).map(|c| [c[0], c[1]]).collect()).unwrap_or_default();
                Some(p)
            })
            .collect()
    }

    pub fn meshed(&self, m: Us) -> bool {
        self.span_at(m).is_some_and(|s| s.mesh)
    }

    fn span_at(&self, m: Us) -> Option<&FaceSpan> {
        self.spans.iter().find(|s| m >= s.from && m < s.end())
    }

    pub fn covered(&self) -> Vec<(Us, Us)> {
        let mut v: Vec<(Us, Us)> = self.spans.iter().map(|s| (s.from, s.end())).collect();
        v.sort_unstable();
        v
    }

    pub fn missing(&self, a: Us, b: Us, least: Us) -> Vec<(Us, Us)> {
        let mut out = Vec::new();
        let mut at = a;
        for (x, y) in self.covered() {
            if y <= at {
                continue;
            }
            if x >= b {
                break;
            }
            if x - at > least {
                out.push((at, x));
            }
            at = at.max(y);
        }
        if b - at > least {
            out.push((at, b));
        }
        out
    }
}
