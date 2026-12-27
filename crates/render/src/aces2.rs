
fn f(x: f64) -> f64 {
    x as f32 as f64
}

const PI: f64 = std::f32::consts::PI as f64;
const HUE_LIMIT: f64 = 360.0;
const DEG_TO_RAD: f64 = PI / 180.0;
const RAD_TO_DEG: f64 = 180.0 / PI;
const REFERENCE_LUMINANCE: f64 = 100.0;
const L_A: f64 = 100.0;
const Y_B: f64 = 20.0;
const SURROUND: [f64; 3] = [0.9f32 as f64, 0.59f32 as f64, 0.9f32 as f64];
const J_SCALE_INV: f64 = (1.0f32 / 100.0) as f64;
const CAM_NL_OFFSET: f64 = (0.2713f32 * 100.0) as f64;
const CAM_NL_SCALE: f64 = 400.0;
const NL_EXP: f64 = 0.42f32 as f64;
const NL_EXP_INV: f64 = (1.0 / NL_EXP) as f32 as f64;
const RA_MAX: f64 = 0.99f32 as f64;
const CHROMA_COMPRESS: f64 = 2.4f32 as f64;
const CHROMA_COMPRESS_FACT: f64 = 3.3f32 as f64;
const CHROMA_EXPAND: f64 = 1.3f32 as f64;
const CHROMA_EXPAND_FACT: f64 = 0.69f32 as f64;
const CHROMA_EXPAND_THR: f64 = 0.5;
const SMOOTH_CUSPS: f64 = 0.12f32 as f64;
const SMOOTH_M: f64 = 0.27f32 as f64;
const CUSP_MID_BLEND: f64 = 1.3f32 as f64;
const FOCUS_GAIN_BLEND: f64 = 0.3f32 as f64;
const FOCUS_DISTANCE: f64 = 1.35f32 as f64;
const FOCUS_DISTANCE_SCALING: f64 = 1.75f32 as f64;
const COMPRESSION_THRESHOLD: f64 = 0.75;
const TOE_LIMIT_OFFSET: f64 = 0.001f32 as f64;
const TOE_K2_MIN: f64 = 0.001f32 as f64;
const FOCUS_J_MIN: f64 = 0.0001f32 as f64;
const ONE_SIXTH: f64 = (1.0f32 / 6.0) as f64;
const GAMMA_MAXIMUM: f64 = 5.0;
const GAMMA_SEARCH_STEP: f64 = 0.4f32 as f64;
const GAMMA_ACCURACY: f64 = 1e-5f32 as f64;
const CUSP_CORNERS: usize = 6;
const REACH_CUSP_TOLERANCE: f64 = 1e-3f32 as f64;
const DISPLAY_CUSP_TOLERANCE: f64 = 1e-7f32 as f64;
const REACH_SEARCH_TOLERANCE: f64 = 1e-2f32 as f64;
const GAMMA_TEST_POSITIONS: [f64; 5] = [0.01f32 as f64, 0.1f32 as f64, 0.5, 0.8f32 as f64, 0.99f32 as f64];
const CHROMA_NORM_WEIGHTS: [f64; 7] =
    [11.34072f32 as f64, 16.46899f32 as f64, 7.8838f32 as f64, 14.66441f32 as f64, -6.37224f32 as f64, 9.19364f32 as f64, 77.12896f32 as f64];

const TABLE_SIZE: usize = 363;
const FIRST: usize = 1;
const UPPER_WRAP: usize = 361;
const LAST: usize = 360;

type M33 = [f64; 9];
type Xy = [f64; 2];

struct Prims {
    red: Xy,
    green: Xy,
    blue: Xy,
    white: Xy,
}

const AP0: Prims = Prims { red: [0.7347, 0.2653], green: [0.0, 1.0], blue: [0.0001, -0.077], white: [0.32168, 0.33767] };
const AP1: Prims = Prims { red: [0.713, 0.293], green: [0.165, 0.83], blue: [0.128, 0.044], white: [0.32168, 0.33767] };
const CAM16: Prims = Prims { red: [0.8336, 0.1735], green: [2.3854, -1.4659], blue: [0.087, -0.125], white: [0.333, 0.333] };

struct Model {
    to_cam: M33,
    from_cam: M33,
    to_aab: M33,
    from_aab: M33,
    f_l_n: f64,
    cz: f64,
    inv_cz: f64,
    a_w_j: f64,
    inv_a_w_j: f64,
}

struct ToneScale {
    n_r: f64,
    n: f64,
    g: f64,
    g_inv: f64,
    t_1: f64,
    c_t: f64,
    s_2: f64,
    m_2: f64,
    forward_limit: f64,
    inverse_limit: f64,
    log_peak: f64,
}

struct ChromaCompress {
    sat: f64,
    sat_thr: f64,
    compr: f64,
    scale: f64,
}

struct GamutCompress {
    mid_j: f64,
    focus_dist: f64,
    lower_hull_gamma_inv: f64,
    hues: Vec<f64>,
    cusp_j: Vec<f64>,
    cusp_m: Vec<f64>,
    gamma_inv: Vec<f64>,
    lo: i64,
    hi: i64,
}

pub struct Aces2 {
    p_in: Model,
    p_out: Model,
    ts: ToneScale,
    cc: ChromaCompress,
    gc: GamutCompress,
    limit_j_max: f64,
    model_gamma_inv: f64,
    reach_table: Vec<f64>,
}

impl Aces2 {
    pub fn new(params: [f64; 9]) -> Aces2 {
        let p = params.map(f);
        let limiting = Prims { red: [p[1], p[2]], green: [p[3], p[4]], blue: [p[5], p[6]], white: [p[7], p[8]] };
        let peak = p[0];
        let p_in = init_model(&AP0);
        let p_out = init_model(&limiting);
        let ts = init_tone_scale(peak);
        let reach = init_model(&AP1);
        let limit_j_max = y_to_j_f(peak, &p_in);
        let model_gamma_inv = f(1.0 / model_gamma());
        let reach_table = make_reach_m_table(&reach, limit_j_max);
        let cc = init_chroma_compress(peak, &ts);
        let gc = init_gamut_compress(peak, &p_in, &p_out, &ts, limit_j_max, &reach);
        Aces2 { p_in, p_out, ts, cc, gc, limit_j_max, model_gamma_inv, reach_table }
    }

    pub fn fwd(&self, rgb: [f64; 3]) -> [f64; 3] {
        let m = &self.p_in.to_cam;
        let q = &self.p_in.to_aab;
        let [r, g, b] = rgb;
        let a0 = cone_fwd(m[0] * r + m[1] * g + m[2] * b);
        let a1 = cone_fwd(m[3] * r + m[4] * g + m[5] * b);
        let a2 = cone_fwd(m[6] * r + m[7] * g + m[8] * b);
        let aa = q[0] * a0 + q[1] * a1 + q[2] * a2;
        let a = q[3] * a0 + q[4] * a1 + q[5] * a2;
        let bb = q[6] * a0 + q[7] * a1 + q[8] * a2;
        let (mut j, mut mm, mut h) = (0.0, 0.0, 0.0);
        if aa > 0.0 {
            j = 100.0 * aa.powf(self.p_in.cz);
            mm = (a * a + bb * bb).sqrt();
            h = from_radians(bb.atan2(a));
        }
        let reach_max_m = reach_m_from_table(h, &self.reach_table);
        let hr = h * DEG_TO_RAD;
        let (cos, sin) = (hr.cos(), hr.sin());
        let m_norm = chroma_compress_norm(cos, sin, self.cc.scale);
        let jts = tone_scale_a_to_j_fwd(aa, &self.p_in, &self.ts);
        let mcp = self.chroma_compress_fwd(j, mm, jts, m_norm, reach_max_m);
        let jmh = self.gamut_compress(jts, mcp, h, reach_max_m, false);
        jmh_to_rgb(jmh[0], jmh[1], cos, sin, &self.p_out)
    }

    pub fn inv(&self, rgb: [f64; 3]) -> [f64; 3] {
        let jmh = rgb_to_jmh(rgb, &self.p_out);
        let h = jmh[2];
        let reach_max_m = reach_m_from_table(h, &self.reach_table);
        let hr = h * DEG_TO_RAD;
        let (cos, sin) = (hr.cos(), hr.sin());
        let m_norm = chroma_compress_norm(cos, sin, self.cc.scale);
        let tm = self.gamut_compress(jmh[0], jmh[1], h, reach_max_m, true);
        let j = tone_scale_inv(tm[0], &self.p_in, &self.ts);
        let mm = self.chroma_compress_inv(tm[0], tm[1], j, m_norm, reach_max_m);
        jmh_to_rgb(j, mm, cos, sin, &self.p_in)
    }

    fn chroma_compress_fwd(&self, j: f64, m: f64, jts: f64, m_norm: f64, reach_max_m: f64) -> f64 {
        if m == 0.0 {
            return m;
        }
        let cc = &self.cc;
        let nj = jts / self.limit_j_max;
        let snj = (1.0 - nj).max(0.0);
        let limit = nj.powf(self.model_gamma_inv) * reach_max_m / m_norm;
        let mut x = m * (jts / j).powf(self.model_gamma_inv) / m_norm;
        x = limit - toe_fwd(limit - x, limit - TOE_LIMIT_OFFSET, snj * cc.sat, (nj * nj + cc.sat_thr).sqrt());
        x = toe_fwd(x, limit, nj * cc.compr, snj);
        x * m_norm
    }

    fn chroma_compress_inv(&self, jts: f64, mcp: f64, j: f64, m_norm: f64, reach_max_m: f64) -> f64 {
        if mcp == 0.0 {
            return mcp;
        }
        let cc = &self.cc;
        let nj = jts / self.limit_j_max;
        let snj = (1.0 - nj).max(0.0);
        let limit = nj.powf(self.model_gamma_inv) * reach_max_m / m_norm;
        let mut x = mcp / m_norm;
        x = toe_inv(x, limit, nj * cc.compr, snj);
        x = limit - toe_inv(limit - x, limit - TOE_LIMIT_OFFSET, snj * cc.sat, (nj * nj + cc.sat_thr).sqrt());
        x *= m_norm;
        x * (jts / j).powf(-self.model_gamma_inv)
    }

    fn gamut_compress(&self, j: f64, m: f64, h: f64, reach_max_m: f64, invert: bool) -> [f64; 2] {
        if j <= 0.0 {
            return [0.0, 0.0];
        }
        if m <= 0.0 || j > self.limit_j_max {
            return [j, 0.0];
        }
        let hp = self.hue_params(h);
        if !invert {
            return self.compress_gamut(j, m, j, reach_max_m, &hp, false);
        }
        let mut jx = j;
        if jx > hp[4] {
            jx = self.compress_gamut(j, m, jx, reach_max_m, &hp, true)[0];
        }
        self.compress_gamut(j, m, jx, reach_max_m, &hp, true)
    }

    fn hue_params(&self, h: f64) -> [f64; 5] {
        let gc = &self.gc;
        let i = lookup_hue_interval(h, gc);
        let t = (h - gc.hues[i - 1]) / (gc.hues[i] - gc.hues[i - 1]);
        let cusp_j = lerp(gc.cusp_j[i - 1], gc.cusp_j[i], t);
        [cusp_j, lerp(gc.cusp_m[i - 1], gc.cusp_m[i], t), lerp(gc.gamma_inv[i - 1], gc.gamma_inv[i], t), focus_j_of(cusp_j, gc.mid_j, self.limit_j_max), lerp(cusp_j, self.limit_j_max, FOCUS_GAIN_BLEND)]
    }

    fn compress_gamut(&self, j: f64, m: f64, jx: f64, reach_max_m: f64, hp: &[f64; 5], invert: bool) -> [f64; 2] {
        let [cusp_j, cusp_m, gamma_top_inv, focus_j, threshold] = *hp;
        let lj = self.limit_j_max;
        let slope_gain = focus_gain(jx, threshold, lj, self.gc.focus_dist);
        let ji_source = solve_j_intersect(j, m, focus_j, lj, slope_gain);
        let slope = compression_vector_slope(ji_source, focus_j, lj, slope_gain);
        let ji_cusp = solve_j_intersect(cusp_j, cusp_m, focus_j, lj, slope_gain);
        let gamut_m = gamut_boundary_intersection(cusp_j, cusp_m, lj, gamma_top_inv, self.gc.lower_hull_gamma_inv, ji_source, slope, ji_cusp);
        if gamut_m <= 0.0 {
            return [j, 0.0];
        }
        let reach_m = line_boundary_intersection_m(ji_source, slope, self.model_gamma_inv, lj, reach_max_m, lj);
        let mm = remap_m(m, gamut_m, reach_m, invert);
        [ji_source + mm * slope, mm]
    }
}


fn cone_fwd(v: f64) -> f64 {
    let x = v.abs();
    let ff = x.powf(NL_EXP);
    let ra = ff / (CAM_NL_OFFSET + ff);
    if v < 0.0 {
        -ra
    } else {
        ra
    }
}

fn cone_inv_abs(ra: f64) -> f64 {
    let lim = if RA_MAX < ra { RA_MAX } else { ra };
    (CAM_NL_OFFSET * lim / (1.0 - lim)).powf(NL_EXP_INV)
}

fn cone_inv(v: f64) -> f64 {
    let rc = cone_inv_abs(v.abs());
    if v < 0.0 {
        -rc
    } else {
        rc
    }
}

fn from_radians(rad: f64) -> f64 {
    let h = rad * RAD_TO_DEG;
    if h < 0.0 {
        h + HUE_LIMIT
    } else {
        h
    }
}

fn mul3(m: &M33, v: [f64; 3]) -> [f64; 3] {
    [m[0] * v[0] + m[1] * v[1] + m[2] * v[2], m[3] * v[0] + m[4] * v[1] + m[5] * v[2], m[6] * v[0] + m[7] * v[1] + m[8] * v[2]]
}

fn rgb_to_jmh(rgb: [f64; 3], p: &Model) -> [f64; 3] {
    let c = mul3(&p.to_cam, rgb).map(cone_fwd);
    let q = &p.to_aab;
    let aa = q[0] * c[0] + q[1] * c[1] + q[2] * c[2];
    if aa <= 0.0 {
        return [0.0; 3];
    }
    let a = q[3] * c[0] + q[4] * c[1] + q[5] * c[2];
    let b = q[6] * c[0] + q[7] * c[1] + q[8] * c[2];
    [100.0 * aa.powf(p.cz), (a * a + b * b).sqrt(), from_radians(b.atan2(a))]
}

fn rgb_to_a(rgb: [f64; 3], p: &Model) -> f64 {
    let c = mul3(&p.to_cam, rgb).map(cone_fwd);
    let q = &p.to_aab;
    q[0] * c[0] + q[1] * c[1] + q[2] * c[2]
}

fn jmh_to_rgb(j: f64, m: f64, cos: f64, sin: f64, p: &Model) -> [f64; 3] {
    let aa = (j * J_SCALE_INV).powf(p.inv_cz);
    let c = mul3(&p.from_aab, [aa, m * cos, m * sin]).map(cone_inv);
    mul3(&p.from_cam, c)
}

fn jmh_to_rgb_at_hue(j: f64, m: f64, h: f64, p: &Model) -> [f64; 3] {
    let hr = h * DEG_TO_RAD;
    jmh_to_rgb(j, m, hr.cos(), hr.sin(), p)
}

fn a_to_y(a: f64, p: &Model) -> f64 {
    cone_inv_abs(p.a_w_j * a) / p.f_l_n
}
fn j_to_y(abs_j: f64, p: &Model) -> f64 {
    a_to_y((abs_j * J_SCALE_INV).powf(p.inv_cz), p)
}
fn y_to_j_abs(abs_y: f64, p: &Model) -> f64 {
    let ff = (abs_y * p.f_l_n).powf(NL_EXP);
    let ra = ff / (CAM_NL_OFFSET + ff);
    100.0 * (ra * p.inv_a_w_j).powf(p.cz)
}
fn y_to_j_f(y: f64, p: &Model) -> f64 {
    let ff = f(f(y * p.f_l_n).powf(NL_EXP));
    let ra = f(ff / f(CAM_NL_OFFSET + ff));
    f(100.0 * f(f(ra * p.inv_a_w_j).powf(p.cz)))
}

fn model_gamma() -> f64 {
    f(SURROUND[1] * f(f(1.48) + f(f(Y_B / REFERENCE_LUMINANCE).sqrt())))
}

fn init_model(prims: &Prims) -> Model {
    let base: M33 = [2.0, 1.0, 1.0 / 20.0, 1.0, -12.0 / 11.0, 1.0 / 11.0, 1.0 / 9.0, 1.0 / 9.0, -2.0 / 9.0].map(f);
    let matrix16 = xyz_to_rgb(&CAM16);
    let to_xyz = rgb_to_xyz(prims);
    let xyz_w = mul_vec_f(&to_xyz, [REFERENCE_LUMINANCE; 3]);
    let y_w = xyz_w[1];
    let rgb_w = mul_vec_f(&matrix16, xyz_w);
    let k = f(1.0 / (5.0 * L_A + 1.0));
    let k4 = f(f(f(k * k) * k) * k);
    let f_l = f(f(f(f(0.2) * k4) * (5.0 * L_A)) + f(f(f(0.1) * f(f(1.0 - k4).powf(2.0))) * f((5.0 * L_A).powf(f(1.0 / 3.0)))));
    let f_l_n = f(f_l / REFERENCE_LUMINANCE);
    let cz = model_gamma();
    let inv_cz = f(1.0 / cz);
    let d_rgb = rgb_w.map(|w| f(f(f_l_n * y_w) / w));
    let rgb_aw = [0, 1, 2].map(|i| f(cone_fwd(f(d_rgb[i] * rgb_w[i]))));
    let cone_to_aab = mul_f(&diag(CAM_NL_SCALE, CAM_NL_SCALE, CAM_NL_SCALE), &base);
    let a_w = f(f(f(cone_to_aab[0] * rgb_aw[0]) + f(cone_to_aab[1] * rgb_aw[1])) + f(cone_to_aab[2] * rgb_aw[2]));
    let a_w_j = f(cone_fwd(f_l));
    let inv_a_w_j = f(1.0 / a_w_j);
    let rgb_to_cam = mul_f(&mul_f(&xyz_to_rgb(&CAM16), &rgb_to_xyz(prims)), &diag(REFERENCE_LUMINANCE, REFERENCE_LUMINANCE, REFERENCE_LUMINANCE));
    let to_cam = mul_f(&diag(d_rgb[0], d_rgb[1], d_rgb[2]), &rgb_to_cam);
    let mut to_aab = cone_to_aab;
    for (i, v) in to_aab.iter_mut().enumerate() {
        *v = if i < 3 { f(*v / a_w) } else { f(f(*v * 43.0) * SURROUND[2]) };
    }
    Model { to_cam, from_cam: invert_d(&to_cam).map(f), to_aab, from_aab: invert_d(&to_aab).map(f), f_l_n, cz, inv_cz, a_w_j, inv_a_w_j }
}


fn rgb_to_xyz_d(p: &Prims) -> M33 {
    let c = [p.red, p.green, p.blue];
    let m = [c[0][0], c[1][0], c[2][0], c[0][1], c[1][1], c[2][1], 1.0 - c[0][0] - c[0][1], 1.0 - c[1][0] - c[1][1], 1.0 - c[2][0] - c[2][1]];
    let inv = invert_d(&m);
    let [wx, wy] = p.white;
    let w = [wx / wy, 1.0, (1.0 - wx - wy) / wy];
    let gains = [0, 1, 2].map(|i| w[0] * inv[i * 3] + w[1] * inv[i * 3 + 1] + w[2] * inv[i * 3 + 2]);
    let mut out = m;
    for (k, v) in out.iter_mut().enumerate() {
        *v *= gains[k % 3];
    }
    out
}
fn rgb_to_xyz(p: &Prims) -> M33 {
    rgb_to_xyz_d(p).map(f)
}
fn xyz_to_rgb(p: &Prims) -> M33 {
    invert_d(&rgb_to_xyz_d(p)).map(f)
}

#[allow(clippy::needless_range_loop)]
fn invert_d(m: &M33) -> M33 {
    let mut t = [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]];
    let mut s = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for i in 0..3 {
        let mut pivot = i;
        let mut size = t[i][i].abs();
        for j in i + 1..3 {
            if t[j][i].abs() > size {
                pivot = j;
                size = t[j][i].abs();
            }
        }
        if pivot != i {
            t.swap(i, pivot);
            s.swap(i, pivot);
        }
        for j in i + 1..3 {
            let k = t[j][i] / t[i][i];
            for c in 0..3 {
                t[j][c] -= k * t[i][c];
                s[j][c] -= k * s[i][c];
            }
        }
    }
    for i in (0..3).rev() {
        let k = t[i][i];
        for c in 0..3 {
            t[i][c] /= k;
            s[i][c] /= k;
        }
        for j in 0..i {
            let g = t[j][i];
            for c in 0..3 {
                t[j][c] -= g * t[i][c];
                s[j][c] -= g * s[i][c];
            }
        }
    }
    [s[0][0], s[0][1], s[0][2], s[1][0], s[1][1], s[1][2], s[2][0], s[2][1], s[2][2]]
}

fn mul_f(a: &M33, b: &M33) -> M33 {
    let mut o = [0.0; 9];
    for r in 0..3 {
        for c in 0..3 {
            o[r * 3 + c] = f(f(f(a[r * 3] * b[c]) + f(a[r * 3 + 1] * b[3 + c])) + f(a[r * 3 + 2] * b[6 + c]));
        }
    }
    o
}
fn mul_vec_f(m: &M33, v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|r| f(f(f(v[0] * m[r * 3]) + f(v[1] * m[r * 3 + 1])) + f(v[2] * m[r * 3 + 2])))
}
fn diag(a: f64, b: f64, c: f64) -> M33 {
    [a, 0.0, 0.0, 0.0, b, 0.0, 0.0, 0.0, c]
}


fn init_tone_scale(n: f64) -> ToneScale {
    let n_r = 100.0;
    let g = f(1.15);
    let c = f(0.18);
    let c_d = f(10.013);
    let w_g = f(0.14);
    let t_1 = f(0.04);
    let (r_hit_min, r_hit_max) = (128.0, 896.0);
    let logf = |x: f64| f(x.ln());
    let powf = |x: f64, y: f64| f(x.powf(y));
    let sqrtf = |x: f64| f(x.sqrt());
    let r_hit = f(r_hit_min + f((r_hit_max - r_hit_min) * f(logf(f(n / n_r)) / logf(f(10000.0 / 100.0)))));
    let m_0 = f(n / n_r);
    let m_1 = f(f(0.5) * f(m_0 + sqrtf(f(m_0 * f(m_0 + f(4.0 * t_1))))));
    let rm = f(r_hit / m_1);
    let u = powf(f(rm / f(rm + 1.0)), g);
    let m = f(m_1 / u);
    let w_i = f(logf(f(n / 100.0)) / logf(2.0));
    let c_t = f(f(c_d / n_r) * f(1.0 + f(w_i * w_g)));
    let g_ip = f(f(0.5) * f(c_t + sqrtf(f(c_t * f(c_t + f(4.0 * t_1))))));
    let gm = powf(f(g_ip / m), f(1.0 / g));
    let g_ipp2 = f(-f(m_1 * gm) / f(gm - 1.0));
    let w_2 = f(c / g_ipp2);
    let s_2 = f(f(w_2 * m_1) * REFERENCE_LUMINANCE);
    let u_2 = powf(f(rm / f(rm + w_2)), g);
    let m_2 = f(m_1 / u_2);
    let inverse_limit = f(n / f(u_2 * n_r));
    let forward_limit = f(8.0 * r_hit);
    let log_peak = f(f(n / n_r).log10());
    ToneScale { n, n_r, g, g_inv: f(1.0 / g), t_1, c_t, s_2, m_2, forward_limit, inverse_limit, log_peak }
}

fn tonescale_fwd(y: f64, t: &ToneScale) -> f64 {
    let ff = t.m_2 * (y / (y + t.s_2)).powf(t.g);
    let out = ff * ff / (ff + t.t_1);
    (if 0.0 < out { out } else { 0.0 }) * t.n_r
}

fn tonescale_inv(yts: f64, t: &ToneScale) -> f64 {
    let n = yts / REFERENCE_LUMINANCE;
    let lim = if n < t.inverse_limit { n } else { t.inverse_limit };
    let z = if 0.0 < lim { lim } else { 0.0 };
    let ff = (z + (z * (4.0 * t.t_1 + z)).sqrt()) / 2.0;
    t.s_2 / ((t.m_2 / ff).powf(t.g_inv) - 1.0)
}

fn tone_scale_a_to_j_fwd(a: f64, p: &Model, t: &ToneScale) -> f64 {
    let j = y_to_j_abs(tonescale_fwd(a_to_y(a, p), t), p);
    if a < 0.0 {
        -j
    } else {
        j
    }
}

fn tone_scale_inv(j: f64, p: &Model, t: &ToneScale) -> f64 {
    let out = y_to_j_abs(tonescale_inv(j_to_y(j.abs(), p), t), p);
    if j < 0.0 {
        -out
    } else {
        out
    }
}


fn init_chroma_compress(peak: f64, t: &ToneScale) -> ChromaCompress {
    let compr = f(CHROMA_COMPRESS + f(f(CHROMA_COMPRESS * CHROMA_COMPRESS_FACT) * t.log_peak));
    let s = f(CHROMA_EXPAND - f(f(CHROMA_EXPAND * CHROMA_EXPAND_FACT) * t.log_peak));
    let sat = if f(0.2) < s { s } else { f(0.2) };
    let sat_thr = f(CHROMA_EXPAND_THR / t.n);
    let scale = f(f(f(f(0.03379) * peak).powf(f(0.30596))) - f(0.45135));
    ChromaCompress { sat, sat_thr, compr, scale }
}

fn chroma_compress_norm(c1: f64, s1: f64, scale: f64) -> f64 {
    let w = CHROMA_NORM_WEIGHTS;
    let c2 = 2.0 * c1 * c1 - 1.0;
    let s2 = 2.0 * c1 * s1;
    let c3 = 4.0 * c1 * c1 * c1 - 3.0 * c1;
    let s3 = 3.0 * s1 - 4.0 * s1 * s1 * s1;
    (w[0] * c1 + w[1] * c2 + w[2] * c3 + w[3] * s1 + w[4] * s2 + w[5] * s3 + w[6]) * scale
}

fn toe_fwd(x: f64, limit: f64, k1_in: f64, k2_in: f64) -> f64 {
    if x > limit {
        return x;
    }
    let k2 = if k2_in < TOE_K2_MIN { TOE_K2_MIN } else { k2_in };
    let k1 = (k1_in * k1_in + k2 * k2).sqrt();
    let k3 = (limit + k1) / (limit + k2);
    let minus_b = k3 * x - k1;
    let minus_ac = k2 * k3 * x;
    0.5 * (minus_b + (minus_b * minus_b + 4.0 * minus_ac).sqrt())
}

fn toe_inv(x: f64, limit: f64, k1_in: f64, k2_in: f64) -> f64 {
    if x > limit {
        return x;
    }
    let k2 = if k2_in < TOE_K2_MIN { TOE_K2_MIN } else { k2_in };
    let k1 = (k1_in * k1_in + k2 * k2).sqrt();
    let k3 = (limit + k1) / (limit + k2);
    (x * x + k1 * x) / (k3 * (x + k2))
}


fn init_gamut_compress(peak: f64, p_in: &Model, p_out: &Model, ts: &ToneScale, limit_j_max: f64, reach: &Model) -> GamutCompress {
    let mid_j = y_to_j_f(f(ts.c_t * REFERENCE_LUMINANCE), p_in);
    let focus_dist = f(FOCUS_DISTANCE + f(f(FOCUS_DISTANCE * FOCUS_DISTANCE_SCALING) * ts.log_peak));
    let lower_hull_gamma_inv = f(1.0 / f(f(1.14) + f(f(0.07) * ts.log_peak)));
    let mut hues = vec![0.0; TABLE_SIZE];
    let (cusp_j, cusp_m, mut gamma_inv) = make_uniform_hue_gamut_table(reach, p_out, peak, ts.forward_limit, limit_j_max, &mut hues);
    let (lo, hi) = hue_linearity_search_range(&gamma_inv);
    make_upper_hull_gamma(&hues, &cusp_j, &cusp_m, &mut gamma_inv, peak, limit_j_max, mid_j, focus_dist, lower_hull_gamma_inv, p_out);
    GamutCompress { mid_j, focus_dist, lower_hull_gamma_inv, hues, cusp_j, cusp_m, gamma_inv, lo, hi }
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    (b - a) * t + a
}

fn reach_m_from_table(h: f64, table: &[f64]) -> f64 {
    let base = h.trunc();
    let i = base as usize + FIRST;
    lerp(table[i], table[i + 1], h - base)
}

fn lookup_hue_interval(h: f64, gc: &GamutCompress) -> usize {
    let hues = &gc.hues;
    let mut i = FIRST as i64 + h.trunc() as i64;
    let mut lo = (i + gc.lo).max(0);
    let mut hi = (i + gc.hi).min(UPPER_WRAP as i64);
    while lo + 1 < hi {
        if h > hues[i as usize] {
            lo = i;
        } else {
            hi = i;
        }
        i = (lo + hi) / 2;
    }
    hi.max(1) as usize
}

fn focus_gain(j: f64, threshold: f64, limit_j_max: f64, focus_dist: f64) -> f64 {
    let mut gain = limit_j_max * focus_dist;
    if j > threshold {
        let d = limit_j_max - j;
        let mut adjust = ((limit_j_max - threshold) / if FOCUS_J_MIN < d { d } else { FOCUS_J_MIN }).log10();
        adjust = adjust * adjust + 1.0;
        gain *= adjust;
    }
    gain
}

fn solve_j_intersect(j: f64, m: f64, focus_j: f64, max_j: f64, slope_gain: f64) -> f64 {
    let ms = m / slope_gain;
    let a = ms / focus_j;
    if j < focus_j {
        let b = 1.0 - ms;
        let c = -j;
        let root = (b * b - 4.0 * a * c).sqrt();
        return -2.0 * c / (b + root);
    }
    let b = -(1.0 + ms + max_j * a);
    let c = max_j * ms + j;
    let root = (b * b - 4.0 * a * c).sqrt();
    -2.0 * c / (b - root)
}

fn smin_scaled(a: f64, b: f64, r: f64) -> f64 {
    let s = SMOOTH_CUSPS * r;
    let d = s - (a - b).abs();
    let h = (if d < 0.0 { 0.0 } else { d }) / s;
    (if b < a { b } else { a }) - h * h * h * s * ONE_SIXTH
}

fn compression_vector_slope(intersect_j: f64, focus_j: f64, limit_j_max: f64, slope_gain: f64) -> f64 {
    let scaler = if intersect_j < focus_j { intersect_j } else { limit_j_max - intersect_j };
    scaler * (intersect_j - focus_j) / (focus_j * slope_gain)
}

fn line_boundary_intersection_m(j_axis: f64, slope: f64, inv_gamma: f64, j_max: f64, m_max: f64, j_ref: f64) -> f64 {
    let shifted = j_ref * (j_axis / j_ref).powf(inv_gamma);
    shifted * m_max / (j_max - slope * m_max)
}

#[allow(clippy::too_many_arguments)]
fn gamut_boundary_intersection(cusp_j: f64, cusp_m: f64, j_max: f64, gamma_top_inv: f64, gamma_bottom_inv: f64, ji_source: f64, slope: f64, ji_cusp: f64) -> f64 {
    let lower = line_boundary_intersection_m(ji_source, slope, gamma_bottom_inv, cusp_j, cusp_m, ji_cusp);
    let upper = line_boundary_intersection_m(j_max - ji_source, -slope, gamma_top_inv, j_max - cusp_j, cusp_m, j_max - ji_cusp);
    smin_scaled(lower, upper, cusp_m)
}

fn remap_m(m: f64, gamut_m: f64, reach_m: f64, invert: bool) -> f64 {
    let ratio = gamut_m / reach_m;
    let proportion = if ratio < COMPRESSION_THRESHOLD { COMPRESSION_THRESHOLD } else { ratio };
    let threshold = proportion * gamut_m;
    if m <= threshold || proportion >= 1.0 {
        return m;
    }
    let m_offset = m - threshold;
    let gamut_offset = gamut_m - threshold;
    let reach_offset = reach_m - threshold;
    let scale = reach_offset / (reach_offset / gamut_offset - 1.0);
    let nd = m_offset / scale;
    if !invert {
        return threshold + scale * nd / (1.0 + nd);
    }
    threshold + if nd >= 1.0 { scale } else { scale * -(nd / (nd - 1.0)) }
}

fn focus_j_of(cusp_j: f64, mid_j: f64, limit_j_max: f64) -> f64 {
    let w = CUSP_MID_BLEND - cusp_j / limit_j_max;
    lerp(cusp_j, mid_j, if w < 1.0 { w } else { 1.0 })
}


fn cube_corner(c: usize) -> [f64; 3] {
    let on = |k: usize| if k % CUSP_CORNERS < 3 { 1.0 } else { 0.0 };
    [on(c + 1), on(c + 5), on(c + 3)]
}

fn any_below_zero(rgb: [f64; 3]) -> bool {
    rgb[0] < 0.0 || rgb[1] < 0.0 || rgb[2] < 0.0
}

fn make_reach_m_table(reach: &Model, limit_j_max: f64) -> Vec<f64> {
    let mut table = vec![0.0; TABLE_SIZE];
    for i in 0..360 {
        let hue = i as f64;
        let (mut low, mut high) = (0.0, 50.0);
        let mut outside = false;
        while !outside && high < 1300.0 {
            outside = any_below_zero(jmh_to_rgb_at_hue(limit_j_max, high, hue, reach));
            if !outside {
                low = high;
                high += 50.0;
            }
        }
        while high - low > REACH_SEARCH_TOLERANCE {
            let m = f((high + low) / 2.0);
            if any_below_zero(jmh_to_rgb_at_hue(limit_j_max, m, hue, reach)) {
                high = m;
            } else {
                low = m;
            }
        }
        table[i + FIRST] = f(high);
    }
    wrap(&mut table);
    table
}

fn wrap(t: &mut [f64]) {
    t[0] = t[LAST];
    t[UPPER_WRAP] = t[FIRST];
    t[UPPER_WRAP + 1] = t[FIRST + 1];
}

fn cycle(items: &[[f64; 3]], jmh: &[[f64; 3]]) -> (Vec<[f64; 3]>, Vec<[f64; 3]>) {
    let mut min = 0;
    for i in 1..CUSP_CORNERS {
        if jmh[i][2] < jmh[min][2] {
            min = i;
        }
    }
    let rot = |i: usize| (i + min) % CUSP_CORNERS;
    let order: Vec<usize> = std::iter::once(rot(5)).chain((0..6).map(rot)).chain(std::iter::once(rot(0))).collect();
    let out_items: Vec<[f64; 3]> = order.iter().map(|&i| items[i]).collect();
    let mut out_jmh: Vec<[f64; 3]> = order.iter().map(|&i| jmh[i]).collect();
    out_jmh[0][2] = f(out_jmh[0][2] - HUE_LIMIT);
    out_jmh[CUSP_CORNERS + 1][2] = f(out_jmh[CUSP_CORNERS + 1][2] + HUE_LIMIT);
    (out_items, out_jmh)
}

fn jmh_f(rgb: [f64; 3], p: &Model) -> [f64; 3] {
    rgb_to_jmh(rgb, p).map(f)
}

fn make_uniform_hue_gamut_table(reach: &Model, limit: &Model, peak: f64, forward_limit: f64, limit_j_max: f64, hues: &mut [f64]) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let limit_a = (limit_j_max * J_SCALE_INV).powf(reach.inv_cz);
    let mut reach_jmh = Vec::new();
    for i in 0..CUSP_CORNERS {
        let v = cube_corner(i);
        let (mut lower, mut upper) = (0.0, forward_limit);
        while upper - lower > REACH_CUSP_TOLERANCE {
            let test = f((lower + upper) / 2.0);
            let a = rgb_to_a(v.map(|c| test * c), reach);
            if a < limit_a {
                lower = test;
            } else {
                upper = test;
            }
            if a == limit_a {
                break;
            }
        }
        reach_jmh.push(jmh_f(v.map(|c| upper * c), reach));
    }
    let reach_corners = cycle(&reach_jmh, &reach_jmh).1;

    let scale = f(peak / REFERENCE_LUMINANCE);
    let limit_rgb: Vec<[f64; 3]> = (0..6).map(|i| cube_corner(i).map(|c| scale * c)).collect();
    let limit_jmh: Vec<[f64; 3]> = limit_rgb.iter().map(|rgb| jmh_f(*rgb, limit)).collect();
    let (rgb_corners, jmh_corners) = cycle(&limit_rgb, &limit_jmh);

    let mut sorted = Vec::new();
    let (mut ri, mut di) = (1, 1);
    while ri < CUSP_CORNERS + 1 || di < CUSP_CORNERS + 1 {
        let rh = reach_corners[ri][2];
        let dh = jmh_corners[di][2];
        if rh == dh {
            sorted.push(rh);
            ri += 1;
            di += 1;
        } else if rh < dh {
            sorted.push(rh);
            ri += 1;
        } else {
            sorted.push(dh);
            di += 1;
        }
    }
    build_hue_table(hues, &sorted);

    let mut cusp_j = vec![0.0; TABLE_SIZE];
    let mut cusp_m = vec![0.0; TABLE_SIZE];
    let mut gamma_inv = vec![0.0; TABLE_SIZE];
    let mut previous = (0usize, 0.0);
    let m_boost = f(1.0 + f(SMOOTH_M * SMOOTH_CUSPS));
    for i in FIRST..UPPER_WRAP {
        let [j, m] = display_cusp_for_hue(hues[i], &rgb_corners, &jmh_corners, limit, &mut previous);
        cusp_j[i] = f(j);
        cusp_m[i] = f(m * m_boost);
        gamma_inv[i] = hues[i];
    }
    wrap(&mut cusp_j);
    wrap(&mut cusp_m);
    gamma_inv[0] = hues[0];
    gamma_inv[UPPER_WRAP] = hues[UPPER_WRAP];
    gamma_inv[UPPER_WRAP + 1] = hues[UPPER_WRAP + 1];
    (cusp_j, cusp_m, gamma_inv)
}

fn build_hue_table(table: &mut [f64], sorted: &[f64]) {
    let n = sorted.len();
    let mut counts = [0i64; 2 * CUSP_CORNERS + 2];
    let mut last_idx = -1i64;
    let mut min_index: i64 = if sorted[0] == 0.0 { 0 } else { 1 };
    for k in 0..n {
        let mut nominal = ((sorted[k] + 0.5).floor() as i64).max(min_index).min(359);
        if last_idx == nominal {
            if k > 1 && counts[k - 2] != counts[k - 1] - 1 {
                counts[k - 1] -= 1;
            } else {
                nominal += 1;
            }
        }
        counts[k] = nominal.min(359);
        last_idx = nominal;
        min_index = nominal;
    }
    let mut interval = |samples: i64, lower: f64, upper: f64, base: i64| {
        let delta = f(f(upper - lower) / samples as f64);
        for i in 0..samples.max(0) {
            table[(base + i) as usize] = f(lower + f(i as f64 * delta));
        }
    };
    let mut total = 0i64;
    let mut i = 0;
    interval(counts[i], 0.0, sorted[i], total + 1);
    total += counts[i];
    i += 1;
    while i != n {
        let samples = counts[i] - counts[i - 1];
        interval(samples, sorted[i - 1], sorted[i], total + 1);
        total += samples;
        i += 1;
    }
    interval(360 - total, sorted[i - 1], HUE_LIMIT, total + 1);
    table[0] = f(table[LAST] - HUE_LIMIT);
    table[UPPER_WRAP] = f(table[FIRST] + HUE_LIMIT);
    table[UPPER_WRAP + 1] = f(table[FIRST + 1] + HUE_LIMIT);
}

fn display_cusp_for_hue(hue: f64, rgb_corners: &[[f64; 3]], jmh_corners: &[[f64; 3]], p: &Model, previous: &mut (usize, f64)) -> [f64; 2] {
    let mut upper_corner = 1;
    for (i, c) in jmh_corners.iter().enumerate().take(CUSP_CORNERS + 2).skip(1) {
        if c[2] > hue {
            upper_corner = i;
            break;
        }
    }
    let lower_corner = upper_corner - 1;
    if jmh_corners[lower_corner][2] == hue {
        return [jmh_corners[lower_corner][0], jmh_corners[lower_corner][1]];
    }
    let lo = rgb_corners[lower_corner];
    let up = rgb_corners[upper_corner];
    let lo_hue = jmh_corners[lower_corner][2];
    let up_hue = jmh_corners[upper_corner][2];
    let sample = |t: f64| [0, 1, 2].map(|k| f(f(f(up[k] - lo[k]) * t) + lo[k]));
    let mut lower_t = if upper_corner == previous.0 { previous.1 } else { 0.0 };
    let mut upper_t = 1.0;
    while upper_t - lower_t > DISPLAY_CUSP_TOLERANCE {
        let sample_t = f((lower_t + upper_t) / 2.0);
        let h = jmh_f(sample(sample_t), p)[2];
        if h < lo_hue {
            upper_t = sample_t;
        } else if h >= up_hue {
            lower_t = sample_t;
        } else if h > hue {
            upper_t = sample_t;
        } else {
            lower_t = sample_t;
        }
    }
    let sample_t = f((lower_t + upper_t) / 2.0);
    let jmh = jmh_f(sample(sample_t), p);
    *previous = (upper_corner, sample_t);
    [jmh[0], jmh[1]]
}

fn hue_linearity_search_range(hues: &[f64]) -> (i64, i64) {
    let (mut lo, mut hi) = (0i64, 1i64);
    for (i, h) in hues.iter().enumerate().take(UPPER_WRAP).skip(FIRST) {
        let delta = i as i64 - (FIRST as i64 + h.trunc() as i64);
        lo = lo.min(delta);
        hi = hi.max(delta + 1);
    }
    (lo, hi)
}

#[allow(clippy::too_many_arguments)]
fn make_upper_hull_gamma(hues: &[f64], cusp_j: &[f64], cusp_m: &[f64], gamma_inv: &mut [f64], peak: f64, limit_j_max: f64, mid_j: f64, focus_dist: f64, lower_hull_gamma_inv: f64, limit: &Model) {
    let luminance_limit = f(peak / REFERENCE_LUMINANCE);
    for i in FIRST..UPPER_WRAP {
        let hue = hues[i];
        let (cj, cm) = (cusp_j[i], cusp_m[i]);
        let threshold = f(lerp(cj, limit_j_max, FOCUS_GAIN_BLEND));
        let focus_j = f(focus_j_of(cj, mid_j, limit_j_max));
        let tests = GAMMA_TEST_POSITIONS.map(|pos| {
            let test_j = f(lerp(cj, limit_j_max, pos));
            let gain = f(focus_gain(test_j, threshold, limit_j_max, focus_dist));
            let ji_source = f(solve_j_intersect(test_j, cm, focus_j, limit_j_max, gain));
            (ji_source, f(compression_vector_slope(ji_source, focus_j, limit_j_max, gain)), f(solve_j_intersect(cj, cm, focus_j, limit_j_max, gain)))
        });
        let fits = |gamma: f64| {
            let top_inv = f(1.0 / gamma);
            tests.iter().all(|&(ji_source, slope, ji_cusp)| {
                let m = gamut_boundary_intersection(cj, cm, limit_j_max, top_inv, lower_hull_gamma_inv, ji_source, slope, ji_cusp);
                let j = ji_source + slope * m;
                let rgb = jmh_to_rgb_at_hue(j, m, hue, limit);
                rgb[0] > luminance_limit || rgb[1] > luminance_limit || rgb[2] > luminance_limit
            })
        };
        let (mut low, mut high) = (0.0, GAMMA_SEARCH_STEP);
        let mut outside = false;
        while !outside && high < GAMMA_MAXIMUM {
            if !fits(high) {
                low = high;
                high = f(high + GAMMA_SEARCH_STEP);
            } else {
                outside = true;
            }
        }
        while high - low > GAMMA_ACCURACY {
            let test = f((high + low) / 2.0);
            if fits(test) {
                high = test;
            } else {
                low = test;
            }
        }
        gamma_inv[i] = f(1.0 / high);
    }
    gamma_inv[0] = gamma_inv[LAST];
    gamma_inv[UPPER_WRAP] = gamma_inv[FIRST];
    gamma_inv[UPPER_WRAP + 1] = gamma_inv[FIRST + 1];
}
