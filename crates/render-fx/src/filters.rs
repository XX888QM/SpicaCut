
#[derive(Clone, Copy, Debug)]
pub struct FilterSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub about: &'static str,
    sat: f32,
    mix: Option<[f32; 12]>,
    all: Option<[f32; 5]>,
    r: Option<[f32; 5]>,
    g: Option<[f32; 5]>,
    b: Option<[f32; 5]>,
}

pub const GROUPS: &[(&str, &str)] = &[("people", "人像"), ("food", "美食"), ("scene", "风景"), ("film", "电影"), ("retro", "复古"), ("mono", "黑白"), ("shop", "门店"), ("look", "风格")];

#[allow(clippy::too_many_arguments)]
const fn f(id: &'static str, name: &'static str, group: &'static str, about: &'static str, sat: f32, r: [f32; 5], g: [f32; 5], b: [f32; 5]) -> FilterSpec {
    FilterSpec { id, name, group, about, sat, mix: None, all: None, r: Some(r), g: Some(g), b: Some(b) }
}
const fn mono(id: &'static str, name: &'static str, about: &'static str, w: [f32; 3], all: [f32; 5]) -> FilterSpec {
    FilterSpec { id, name, group: "mono", about, sat: 1.0, mix: Some([w[0], w[1], w[2], 0.0, w[0], w[1], w[2], 0.0, w[0], w[1], w[2], 0.0]), all: Some(all), r: None, g: None, b: None }
}

pub const FILTERS: &[FilterSpec] = &[
    f("cream", "奶油肌", "people", "提亮、偏暖、柔一点，适合拍人和探店", 0.94, [0.05, 0.33, 0.62, 0.86, 1.0], [0.045, 0.3, 0.58, 0.83, 0.985], [0.05, 0.285, 0.545, 0.79, 0.955]),
    f("clear", "透白", "people", "干净的冷白皮，显得清爽", 0.9, [0.04, 0.3, 0.585, 0.84, 1.0], [0.04, 0.31, 0.6, 0.855, 1.0], [0.05, 0.335, 0.63, 0.88, 1.0]),
    f("rosy", "气色", "people", "肤色红润，背景压一点", 1.08, [0.02, 0.27, 0.57, 0.83, 1.0], [0.015, 0.23, 0.505, 0.78, 0.985], [0.02, 0.24, 0.515, 0.785, 0.98]),
    f("fresh", "鲜亮", "food", "颜色饱满、看着有食欲", 1.28, [0.0, 0.235, 0.545, 0.825, 1.0], [0.0, 0.225, 0.525, 0.805, 1.0], [0.0, 0.205, 0.485, 0.765, 0.97]),
    f("warmth", "暖灯", "food", "像小馆子里的暖光", 1.12, [0.025, 0.285, 0.595, 0.85, 1.0], [0.015, 0.24, 0.525, 0.785, 0.97], [0.01, 0.185, 0.43, 0.68, 0.87]),
    f("sky", "晴空", "scene", "天更蓝、云更白", 1.16, [0.0, 0.205, 0.475, 0.77, 0.985], [0.005, 0.235, 0.52, 0.805, 1.0], [0.03, 0.29, 0.585, 0.85, 1.0]),
    FilterSpec { mix: Some([0.94, 0.06, 0.0, 0.0, 0.03, 0.97, 0.0, 0.0, 0.0, 0.12, 0.88, 0.0]), ..f("hill", "青山", "scene", "绿得清透，不发黄", 1.08, [0.01, 0.22, 0.485, 0.76, 0.975], [0.02, 0.265, 0.545, 0.81, 1.0], [0.03, 0.255, 0.515, 0.785, 0.985]) },
    f("dusk", "落日", "scene", "傍晚那种橙红", 1.14, [0.03, 0.3, 0.615, 0.87, 1.0], [0.015, 0.225, 0.495, 0.75, 0.94], [0.045, 0.215, 0.425, 0.64, 0.83]),
    f("teal", "青橙", "film", "暗处偏青、亮处偏橙，大片常用", 1.04, [0.0, 0.175, 0.5, 0.835, 1.0], [0.02, 0.215, 0.5, 0.775, 0.965], [0.065, 0.275, 0.5, 0.715, 0.885]),
    f("night", "夜蓝", "film", "晚上的冷蓝，灯还是暖的", 0.9, [0.005, 0.155, 0.41, 0.755, 0.985], [0.02, 0.195, 0.45, 0.755, 0.965], [0.085, 0.305, 0.545, 0.775, 0.93]),
    f("slate", "冷灰", "film", "颜色淡、反差硬，有分量", 0.6, [0.0, 0.18, 0.475, 0.805, 0.99], [0.005, 0.195, 0.49, 0.81, 0.99], [0.02, 0.225, 0.52, 0.825, 1.0]),
    f("kraft", "旧胶片", "retro", "暗部发灰、亮部发黄", 0.82, [0.085, 0.31, 0.575, 0.82, 0.975], [0.075, 0.28, 0.525, 0.765, 0.925], [0.1, 0.275, 0.465, 0.655, 0.805]),
    f("alley", "老街", "retro", "绿中带红，像老香港的街", 1.1, [0.03, 0.225, 0.515, 0.8, 0.98], [0.05, 0.255, 0.515, 0.765, 0.935], [0.03, 0.2, 0.43, 0.665, 0.845]),
    f("faded", "褪色", "retro", "淡淡的，像放久了的照片", 0.7, [0.13, 0.35, 0.58, 0.785, 0.94], [0.125, 0.345, 0.57, 0.775, 0.93], [0.15, 0.36, 0.57, 0.76, 0.905]),
    mono("ink", "墨色", "黑白分明，有力", [0.42, 0.48, 0.1], [0.0, 0.14, 0.49, 0.88, 1.0]),
    mono("silver", "银灰", "柔和的灰，安静", [0.3, 0.59, 0.11], [0.06, 0.295, 0.53, 0.76, 0.96]),
    f("lacquer", "亮漆", "shop", "拍车、拍家电：反差大、高光干净", 1.12, [0.0, 0.175, 0.485, 0.845, 1.0], [0.0, 0.18, 0.495, 0.85, 1.0], [0.015, 0.205, 0.52, 0.865, 1.0]),
    f("lobby", "明亮店堂", "shop", "店里太暗时用，整体提亮", 1.06, [0.02, 0.36, 0.66, 0.875, 1.0], [0.02, 0.355, 0.655, 0.87, 1.0], [0.02, 0.35, 0.645, 0.865, 1.0]),
];

#[derive(Clone, Copy, Debug)]
pub struct LookSpec {
    pub id: &'static str,
    pub name: &'static str,
    sat: f32,
    mix: Option<[f32; 9]>,
    r: [f32; 5],
    g: [f32; 5],
    b: [f32; 5],
    pub motions: &'static [&'static str],
}

const fn look(id: &'static str, name: &'static str, sat: f32, r: [f32; 5], g: [f32; 5], b: [f32; 5], motions: &'static [&'static str]) -> LookSpec {
    LookSpec { id, name, sat, mix: None, r, g, b, motions }
}

pub const LOOKS: &[LookSpec] = &[
    look("look-cinema", "电影感", 0.9, [0.0, 0.18, 0.5, 0.82, 1.0], [0.01, 0.21, 0.49, 0.77, 0.96], [0.06, 0.28, 0.49, 0.69, 0.87], &["push", "pull"]),
    look("look-warm", "温暖日常", 1.06, [0.05, 0.33, 0.61, 0.85, 1.0], [0.04, 0.28, 0.55, 0.8, 0.97], [0.05, 0.22, 0.45, 0.69, 0.88], &["pull", "push"]),
    look("look-dynamic", "动感", 1.3, [0.0, 0.17, 0.51, 0.86, 1.0], [0.0, 0.16, 0.49, 0.83, 1.0], [0.01, 0.18, 0.5, 0.84, 1.0], &["punch"]),
    look("look-fresh", "日系清新", 0.84, [0.1, 0.35, 0.61, 0.84, 0.98], [0.12, 0.39, 0.66, 0.88, 1.0], [0.15, 0.42, 0.67, 0.88, 1.0], &["pull"]),
    look("look-retro", "复古胶片", 0.76, [0.1, 0.34, 0.59, 0.83, 0.98], [0.1, 0.3, 0.53, 0.75, 0.9], [0.13, 0.31, 0.46, 0.61, 0.74], &[]),
    LookSpec { mix: Some([0.42, 0.46, 0.12, 0.42, 0.46, 0.12, 0.42, 0.46, 0.12]), ..look("look-mono", "黑白纪实", 1.0, [0.01, 0.17, 0.49, 0.85, 1.0], [0.01, 0.17, 0.49, 0.85, 1.0], [0.01, 0.17, 0.49, 0.85, 1.0], &["push"]) },
    LookSpec { mix: Some([0.82, 0.08, 0.22, 0.02, 0.86, 0.14, 0.12, 0.2, 0.84]), ..look("look-cyber", "赛博", 1.0, [0.07, 0.17, 0.5, 0.88, 1.0], [0.0, 0.1, 0.36, 0.72, 0.98], [0.2, 0.42, 0.68, 0.88, 1.0], &["punch", "push"]) },
];

pub fn find(id: &str) -> Option<&'static FilterSpec> {
    let id = id.trim_start_matches("filters/").trim_start_matches("yx-");
    FILTERS.iter().find(|x| x.id == id)
}

pub fn find_look(id: &str) -> Option<&'static LookSpec> {
    LOOKS.iter().find(|x| x.id == id || x.id.strip_prefix("look-") == Some(id))
}

pub fn curve17(p: &[f32; 5]) -> [f32; 17] {
    let n = 4usize;
    let d: Vec<f64> = (0..n).map(|i| (p[i + 1] as f64 - p[i] as f64) * n as f64).collect();
    let m: Vec<f64> = (0..=n)
        .map(|i| {
            if i == 0 {
                d[0]
            } else if i == n {
                d[n - 1]
            } else if d[i - 1] * d[i] <= 0.0 {
                0.0
            } else {
                2.0 * d[i - 1] * d[i] / (d[i - 1] + d[i])
            }
        })
        .collect();
    let mut out = [0f32; 17];
    for (k, o) in out.iter_mut().enumerate() {
        let x = k as f64 / 16.0 * n as f64;
        let i = (n - 1).min(x.floor() as usize);
        let (u, h) = (x - i as f64, 1.0 / n as f64);
        let v = (2.0 * u.powi(3) - 3.0 * u * u + 1.0) * p[i] as f64 + (u.powi(3) - 2.0 * u * u + u) * h * m[i] + (3.0 * u * u - 2.0 * u.powi(3)) * p[i + 1] as f64 + (u.powi(3) - u * u) * h * m[i + 1];
        *o = ((v.clamp(0.0, 1.0) * 1000.0).round() / 1000.0) as f32;
    }
    out
}

fn at(table: &[f32], x: f32) -> f32 {
    let p = x.clamp(0.0, 1.0) * (table.len() - 1) as f32;
    let i = (table.len() - 2).min(p.floor() as usize);
    table[i] + (table[i + 1] - table[i]) * (p - i as f32)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grade {
    pub mix: [[f32; 4]; 3],
    pub sat: f32,
    pub curves: [Vec<f32>; 3],
}

const IDENTITY: [[f32; 4]; 3] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

impl Grade {
    pub fn identity() -> Self {
        Grade { mix: IDENTITY, sat: 1.0, curves: [vec![0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]] }
    }

    pub fn filter(spec: &FilterSpec, amount: f32) -> Self {
        let k = amount.clamp(0.0, 1.0);
        let mut mix = IDENTITY;
        if let Some(m) = spec.mix {
            for (i, v) in m.iter().enumerate() {
                let id = IDENTITY[i / 4][i % 4];
                mix[i / 4][i % 4] = id + (v - id) * k;
            }
        }
        let all = spec.all.map(|a| curve17(&a));
        let one = |own: Option<[f32; 5]>| -> Vec<f32> {
            let own = own.map(|o| curve17(&o));
            (0..17)
                .map(|i| {
                    let x = i as f32 / 16.0;
                    let y = all.as_ref().map_or(x, |a| at(a, x));
                    let y = own.as_ref().map_or(y, |o| at(o, y));
                    (x + (y - x) * k).clamp(0.0, 1.0)
                })
                .collect()
        };
        Grade { mix, sat: 1.0 + (spec.sat - 1.0) * k, curves: [one(spec.r), one(spec.g), one(spec.b)] }
    }

    pub fn look(spec: &LookSpec, amount: f32) -> Self {
        let k = amount.clamp(0.0, 1.0);
        let s = spec.sat;
        let m = spec.mix.unwrap_or([
            0.213 + 0.787 * s,
            0.715 - 0.715 * s,
            0.072 - 0.072 * s,
            0.213 - 0.213 * s,
            0.715 + 0.285 * s,
            0.072 - 0.072 * s,
            0.213 - 0.213 * s,
            0.715 - 0.715 * s,
            0.072 + 0.928 * s,
        ]);
        let mut mix = IDENTITY;
        for (i, v) in m.iter().enumerate() {
            let id = IDENTITY[i / 3][i % 3];
            mix[i / 3][i % 3] = id + (v - id) * k;
        }
        let lerp = |t: &[f32; 5]| -> Vec<f32> { t.iter().enumerate().map(|(i, v)| i as f32 / 4.0 + (v - i as f32 / 4.0) * k).collect() };
        Grade { mix, sat: 1.0, curves: [lerp(&spec.r), lerp(&spec.g), lerp(&spec.b)] }
    }

    pub fn apply(&self, c: [f32; 3]) -> [f32; 3] {
        let m = &self.mix;
        let mut v = [0f32; 3];
        for (i, o) in v.iter_mut().enumerate() {
            *o = (m[i][0] * c[0] + m[i][1] * c[1] + m[i][2] * c[2] + m[i][3]).clamp(0.0, 1.0);
        }
        let l = 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
        for (i, o) in v.iter_mut().enumerate() {
            *o = at(&self.curves[i], (l + self.sat * (*o - l)).clamp(0.0, 1.0));
        }
        v
    }

    pub(crate) fn pack(&self) -> [[f32; 4]; 17] {
        let mut out = [[0f32; 4]; 17];
        out[..3].copy_from_slice(&self.mix);
        let n = self.curves[0].len().clamp(2, 17);
        out[3] = [self.sat, n as f32, 0.0, 0.0];
        for (ch, c) in self.curves.iter().enumerate() {
            for i in 0..n {
                let j = ch * 17 + i;
                out[4 + j / 4][j % 4] = c[i.min(c.len() - 1)];
            }
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cube {
    pub size: u32,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
    pub table: Vec<[f32; 3]>,
}

pub const CUBE_SIZE: u32 = 33;

impl Cube {
    fn bake(n: u32, f: impl Fn([f32; 3]) -> [f32; 3]) -> Cube {
        let n = n.clamp(2, 129);
        let k = (n - 1) as f32;
        let mut table = Vec::with_capacity((n * n * n) as usize);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    table.push(f([r as f32 / k, g as f32 / k, b as f32 / k]));
                }
            }
        }
        Cube { size: n, domain_min: [0.0; 3], domain_max: [1.0; 3], table }
    }

    pub fn sample(&self, c: [f32; 3]) -> [f32; 3] {
        let n = self.size as usize;
        let k = (n - 1) as f32;
        let mut i0 = [0usize; 3];
        let mut fr = [0f32; 3];
        for ch in 0..3 {
            let span = (self.domain_max[ch] - self.domain_min[ch]).max(1e-6);
            let x = ((c[ch] - self.domain_min[ch]) / span).clamp(0.0, 1.0) * k;
            i0[ch] = (x.floor() as usize).min(n - 2);
            fr[ch] = x - i0[ch] as f32;
        }
        let at = |r: usize, g: usize, b: usize| self.table[(b * n + g) * n + r];
        let mut out = [0f32; 3];
        for (corner, w) in (0..8).map(|m| {
            let (dr, dg, db) = (m & 1, (m >> 1) & 1, (m >> 2) & 1);
            let w = [dr, dg, db].iter().enumerate().map(|(ch, d)| if *d == 1 { fr[ch] } else { 1.0 - fr[ch] }).product::<f32>();
            (at(i0[0] + dr, i0[1] + dg, i0[2] + db), w)
        }) {
            for ch in 0..3 {
                out[ch] += corner[ch] * w;
            }
        }
        out
    }

    pub fn then_grade(&self, strength: f32, grade: &Grade, n: u32) -> Cube {
        let s = strength.clamp(0.0, 1.0);
        Cube::bake(n, |c| {
            let l = self.sample(c);
            grade.apply([c[0] + (l[0] - c[0]) * s, c[1] + (l[1] - c[1]) * s, c[2] + (l[2] - c[2]) * s])
        })
    }
}

impl Grade {
    pub fn cube(&self, n: u32) -> Cube {
        Cube::bake(n, |c| self.apply(c))
    }
}

pub fn grade_named(name: &str, intensity: f32) -> Option<Grade> {
    if let Some(l) = find_look(name) {
        return Some(Grade::look(l, intensity));
    }
    find(name).map(|f| Grade::filter(f, intensity))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_matches_current_app() {
        let want = [0.0, 0.041, 0.081, 0.124, 0.175, 0.242, 0.325, 0.413, 0.5, 0.588, 0.681, 0.767, 0.835, 0.884, 0.925, 0.961, 1.0];
        assert_eq!(curve17(&[0.0, 0.175, 0.5, 0.835, 1.0]), want);
        let want = [0.0, 0.032, 0.063, 0.097, 0.14, 0.206, 0.294, 0.393, 0.49, 0.594, 0.708, 0.811, 0.88, 0.919, 0.948, 0.973, 1.0];
        assert_eq!(curve17(&[0.0, 0.14, 0.49, 0.88, 1.0]), want);
    }

    #[test]
    fn zero_amount_changes_nothing() {
        for f in FILTERS {
            let g = Grade::filter(f, 0.0);
            for c in [[0.2, 0.5, 0.8], [1.0, 0.0, 0.3]] {
                let o = g.apply(c);
                for i in 0..3 {
                    assert!((o[i] - c[i]).abs() < 2e-3, "{} {:?} {:?}", f.id, c, o);
                }
            }
        }
        for l in LOOKS {
            let g = Grade::look(l, 0.0);
            let o = g.apply([0.3, 0.6, 0.9]);
            assert!((o[0] - 0.3).abs() < 2e-3 && (o[2] - 0.9).abs() < 2e-3);
        }
    }

    #[test]
    fn cube_matches_grade_and_combines() {
        let g = grade_named("yx-teal", 1.0).unwrap();
        let c = g.cube(CUBE_SIZE);
        assert_eq!(c.table.len(), 33 * 33 * 33);
        for x in [[0.1, 0.5, 0.9], [0.77, 0.33, 0.2], [1.0, 1.0, 1.0]] {
            let (a, b) = (g.apply(x), c.sample(x));
            for i in 0..3 {
                assert!((a[i] - b[i]).abs() < 0.01, "{x:?} {a:?} {b:?}");
            }
        }
        let id = Grade::identity().cube(17);
        let both = id.then_grade(1.0, &g, 17);
        let x = [0.3, 0.6, 0.2];
        assert!((both.sample(x)[0] - g.apply(x)[0]).abs() < 0.01);
        let inv = Cube::bake(9, |c| [1.0 - c[0], 1.0 - c[1], 1.0 - c[2]]);
        let o = inv.then_grade(1.0, &Grade::identity(), 9).sample(x);
        assert!((o[1] - 0.4).abs() < 1e-3);
        let half = inv.then_grade(0.5, &Grade::identity(), 9).sample(x);
        assert!((half[0] - 0.5).abs() < 1e-3);
        assert!(grade_named("look-cyber", 1.0).is_some() && grade_named("没有", 1.0).is_none());
    }

    #[test]
    fn mono_is_grey_and_counts() {
        assert_eq!(FILTERS.len(), 18);
        assert_eq!(LOOKS.len(), 7);
        let o = Grade::filter(find("yx-ink").unwrap(), 1.0).apply([0.9, 0.2, 0.4]);
        assert!((o[0] - o[1]).abs() < 1e-4 && (o[1] - o[2]).abs() < 1e-4);
        let o = Grade::look(find_look("mono").unwrap(), 1.0).apply([0.9, 0.2, 0.4]);
        assert!((o[0] - o[2]).abs() < 1e-4);
    }
}
