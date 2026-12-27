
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tonemap_curve_is_sane() {
        assert_eq!(hdr_to_sdr([0.0; 3], false), [0.0; 3]);
        let white = hdr_to_sdr([0.58; 3], false);
        assert!(white.iter().all(|&c| c > 0.85 && c <= 1.0), "{white:?}");
        let top = hdr_to_sdr([1.0; 3], false);
        assert!(top.iter().all(|&c| (c - 1.0).abs() < 1e-3), "{top:?}");
        let hlg_white = hdr_to_sdr([0.75; 3], true);
        assert!(hlg_white.iter().all(|&c| c > 0.8 && c <= 1.0), "{hlg_white:?}");
        let ys: Vec<f64> = (0..=20).map(|i| hdr_to_sdr([i as f64 / 20.0; 3], false)[1]).collect();
        assert!(ys.windows(2).all(|w| w[0] <= w[1] + 1e-12));
        assert!((compress(0.7, 4.9) - 0.7).abs() < 1e-12 && (compress(4.9, 4.9) - 1.0).abs() < 1e-9);
    }

    fn get_token<'a>(s: &'a str, term: &[char]) -> (String, &'a str) {
        let ws = |c: char| matches!(c, ' ' | '\n' | '\t' | '\r');
        let mut it = s.trim_start_matches(ws).char_indices().peekable();
        let base = s.len() - s.trim_start_matches(ws).len();
        let (mut out, mut keep) = (String::new(), 0);
        let mut rest = "";
        while let Some((i, c)) = it.next() {
            if term.contains(&c) {
                rest = &s[base + i..];
                break;
            }
            if c == '\\' && it.peek().is_some() {
                out.push(it.next().unwrap().1);
                keep = out.len();
            } else if c == '\'' {
                let mut closed = false;
                for (_, q) in it.by_ref() {
                    if q == '\'' {
                        closed = true;
                        break;
                    }
                    out.push(q);
                }
                if closed {
                    keep = out.len();
                }
            } else {
                out.push(c);
            }
        }
        while out.len() > keep && out.ends_with(ws) {
            out.pop();
        }
        (out, rest)
    }

    fn parse_lut3d(filter: &str) -> String {
        let (name, rest) = get_token(filter, &['=', ',', ';', '[']);
        assert_eq!(name, "lut3d");
        let (opts, rest) = get_token(rest.strip_prefix('=').unwrap(), &['[', ']', ',', ';']);
        assert_eq!(rest, "", "滤镜图被提前截断：{filter}");
        let (value, rest) = get_token(opts.strip_prefix("file=").unwrap(), &[':']);
        assert_eq!(rest, ":interp=tetrahedral", "{filter}");
        value
    }

    #[test]
    fn filter_path_survives_both_escape_levels() {
        assert_eq!(filter_path_arg("/tmp/yunxin-media/lut/pq2sdr_v1.cube"), "/tmp/yunxin-media/lut/pq2sdr_v1.cube");
        assert_eq!(filter_path_arg("/a b/c.cube"), r"/a\\\ b/c.cube");
        assert_eq!(filter_path_arg("/it's.cube"), r"/it\\\'s.cube");
        assert_eq!(filter_path_arg("C:/x.cube"), r"C\\:/x.cube");
        assert_eq!(filter_path_arg(r"C:\x.cube"), r"C\\:\\\\x.cube");
        assert_eq!(filter_path_arg("/a,b[1];c.cube"), r"/a\,b\[1\]\;c.cube");
        for p in [
            "/tmp/yunxin-media/lut/hlg2sdr_v1.cube",
            "/Users/me/My Movies/库/lut.cube",
            "/tmp/it's a 'quoted' dir/x.cube",
            "/tmp/a:b::c/x.cube",
            r"C:\Users\me\AppData\Local\Temp\yunxin-media\lut\pq2sdr_v1.cube",
            r"/odd\'mix:of,all;[them]/ trailing space .cube ",
        ] {
            assert_eq!(parse_lut3d(&format!("lut3d=file={}:interp=tetrahedral", filter_path_arg(p))), p);
        }
        let (opts, _) = get_token("file='C:/x.cube':interp=tetrahedral", &['[', ']', ',', ';']);
        assert_eq!(get_token(opts.strip_prefix("file=").unwrap(), &[':']).0, "C");
    }
}

#[cfg(test)]
mod props_av_media_audio {
    use super::*;
    use std::process::Command;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    #[test]
    fn filter_path_arg_reaches_the_real_file_through_ffmpeg() {
        let Ok(tools) = crate::Tools::locate(None) else { panic!("需要 ffmpeg") };
        let dir = std::env::temp_dir().join(format!("yx-props-lut-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cube = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        let alphabet: Vec<&str> = vec![":", ",", ";", "[", "]", "'", "\\", " ", "=", "%", "#", "中", "文", "a", "Z", "0", ".", "-", "_", "(", ")", "&", "$", "!"];
        let mut cases: Vec<String> = vec!["plain.cube".into(), "a:b.cube".into(), "a,b.cube".into(), "[x].cube".into(), "it's.cube".into(), " lead.cube".into(), "trail .cube".into(), "a\\b.cube".into(), "a;b.cube".into()];
        for seed in 1..=45u64 {
            let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let n = 1 + r.below(10);
            let stem: String = (0..n).map(|_| alphabet[r.below(alphabet.len())]).collect();
            cases.push(format!("{stem}.cube"));
        }
        for (i, name) in cases.iter().enumerate() {
            let sub = dir.join(format!("d{i}: [x],'y';z"));
            std::fs::create_dir_all(&sub).unwrap();
            let p = sub.join(name);
            std::fs::write(&p, cube).unwrap();
            let vf = format!("format=rgb48le,lut3d=file={}:interp=tetrahedral", filter_path_arg(&p.to_string_lossy()));
            let out = Command::new(&tools.ffmpeg).args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=c=gray:s=16x16:d=0.1", "-vf", &vf, "-frames:v", "1", "-f", "null", "-"]).output().unwrap();
            assert!(out.status.success(), "第 {i} 组 文件名 {name:?}：滤镜 {vf}\nffmpeg: {}", String::from_utf8_lossy(&out.stderr));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
