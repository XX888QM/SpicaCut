
use crate::cache::{cache_path, part_path};
use crate::probe::VideoInfo;
use crate::Result;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Matrix {
    Bt601,
    Bt709,
    Bt2020,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameColor {
    pub matrix: Matrix,
    pub full_range: bool,
    pub tonemapped: bool,
}

impl FrameColor {
    pub fn of(v: &VideoInfo) -> FrameColor {
        if v.color.hdr {
            return FrameColor { matrix: Matrix::Bt709, full_range: false, tonemapped: true };
        }
        let matrix = match v.color.space.as_deref() {
            Some("bt709") => Matrix::Bt709,
            Some("bt470bg" | "smpte170m" | "bt601" | "fcc") => Matrix::Bt601,
            Some("bt2020nc" | "bt2020c") => Matrix::Bt2020,
            _ if v.width.min(v.height) >= 720 => Matrix::Bt709,
            _ => Matrix::Bt601,
        };
        let full_range = v.color.range.as_deref() == Some("pc") || v.pix_fmt.starts_with("yuvj");
        FrameColor { matrix, full_range, tonemapped: false }
    }

    pub(crate) fn ffmpeg_matrix(self) -> &'static str {
        match self.matrix {
            Matrix::Bt601 => "bt601",
            Matrix::Bt709 => "bt709",
            Matrix::Bt2020 => "bt2020",
        }
    }
}

pub(crate) fn to_frame_color(v: &VideoInfo, w: u32, h: u32, hdr_pending: bool, pix: &str, yuv_out: bool) -> Result<Vec<String>> {
    let col = FrameColor::of(v);
    let mut vf = Vec::new();
    let matrix = if hdr_pending { "bt2020" } else { col.ffmpeg_matrix() };
    let mut input = if v.color.space.is_none() { format!(":in_color_matrix={matrix}") } else { String::new() };
    if hdr_pending {
        if v.pix_fmt == "yuv420p" {
            vf.push("format=yuv420p".into());
        }
        let lut = hdr_lut(v.color.transfer.as_deref() == Some("arib-std-b67"))?;
        vf.push(format!("scale={w}:{h}:flags=bilinear{input},format=rgb48le"));
        vf.push(format!("lut3d=file={}:interp=tetrahedral", filter_path_arg(&lut.to_string_lossy())));
        input.clear();
    }
    let out = if yuv_out { format!(":out_color_matrix={}:out_range={}", col.ffmpeg_matrix(), if col.full_range { "pc" } else { "tv" }) } else { String::new() };
    vf.push(format!("scale={w}:{h}:flags=bilinear{input}{out},format={pix}"));
    if hdr_pending && yuv_out {
        vf.push("setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv".into());
    }
    Ok(vf)
}

impl FrameColor {
    pub(crate) fn encoder_tags(self) -> [String; 8] {
        let (space, prim, trc) = match self.matrix {
            Matrix::Bt601 => ("smpte170m", "smpte170m", "smpte170m"),
            Matrix::Bt709 => ("bt709", "bt709", "bt709"),
            Matrix::Bt2020 => ("bt2020nc", "bt2020", "bt2020-10"),
        };
        let range = if self.full_range { "pc" } else { "tv" };
        ["-colorspace", space, "-color_primaries", prim, "-color_trc", trc, "-color_range", range].map(String::from)
    }
}

fn filter_path_arg(path: &str) -> String {
    fn escape(s: &str, special: &[char]) -> String {
        let mut out = String::with_capacity(s.len() * 2);
        for c in s.chars() {
            if c == '\\' || c == '\'' || c.is_ascii_whitespace() || special.contains(&c) {
                out.push('\\');
            }
            out.push(c);
        }
        out
    }
    escape(&escape(path, &[':']), &['[', ']', ',', ';'])
}

const N: usize = 33;

pub(crate) fn hdr_lut(hlg: bool) -> Result<PathBuf> {
    let name = if hlg { "hlg2sdr_v1.cube" } else { "pq2sdr_v1.cube" };
    let dst = cache_path(&std::env::temp_dir().join("yunxin-media"), "lut", name)?;
    if !dst.is_file() {
        let mut s = format!("LUT_3D_SIZE {N}\n");
        for b in 0..N {
            for g in 0..N {
                for r in 0..N {
                    let o = hdr_to_sdr([r, g, b].map(|x| x as f64 / (N - 1) as f64), hlg);
                    s += &format!("{:.6} {:.6} {:.6}\n", o[0], o[1], o[2]);
                }
            }
        }
        let part = part_path(&dst);
        std::fs::write(&part, s)?;
        std::fs::rename(&part, &dst)?;
    }
    Ok(dst)
}

const REF_WHITE: f64 = 203.0;

fn hdr_to_sdr(rgb: [f64; 3], hlg: bool) -> [f64; 3] {
    let lin = if hlg {
        let e = rgb.map(hlg_inv_oetf);
        let y = 0.2627 * e[0] + 0.678 * e[1] + 0.0593 * e[2];
        let ootf = 1000.0 * y.max(1e-9).powf(0.2);
        e.map(|c| c * ootf / REF_WHITE)
    } else {
        rgb.map(|c| pq_eotf(c) * 10000.0 / REF_WHITE)
    };
    let m = [[1.6605, -0.5876, -0.0728], [-0.1246, 1.1329, -0.0083], [-0.0182, -0.1006, 1.1187]];
    let c: [f64; 3] = std::array::from_fn(|i| (m[i][0] * lin[0] + m[i][1] * lin[1] + m[i][2] * lin[2]).max(0.0));
    let peak = 1000.0 / REF_WHITE;
    let mx = c[0].max(c[1]).max(c[2]);
    let scale = if mx > 0.0 { compress(mx, peak) / mx } else { 0.0 };
    c.map(|x| bt709_oetf((x * scale).min(1.0)))
}

fn compress(m: f64, peak: f64) -> f64 {
    const K: f64 = 0.7;
    if m <= K {
        return m;
    }
    let (x, xw) = ((m - K) / (1.0 - K), (peak - K) / (1.0 - K));
    K + (1.0 - K) * (x * (1.0 + x / (xw * xw)) / (1.0 + x)).min(1.0)
}

fn pq_eotf(v: f64) -> f64 {
    let (m1, m2, c1, c2, c3) = (0.1593017578125, 78.84375, 0.8359375, 18.8515625, 18.6875);
    let p = v.max(0.0).powf(1.0 / m2);
    ((p - c1).max(0.0) / (c2 - c3 * p)).powf(1.0 / m1)
}

fn hlg_inv_oetf(v: f64) -> f64 {
    let (a, b, c) = (0.17883277, 0.28466892, 0.55991073);
    if v <= 0.5 {
        v * v / 3.0
    } else {
        (((v - c) / a).exp() + b) / 12.0
    }
}

fn bt709_oetf(l: f64) -> f64 {
    if l < 0.018 {
        4.5 * l
    } else {
        1.099 * l.powf(0.45) - 0.099
    }
}
