
fn f(x: f64) -> f64 {
    x as f32 as f64
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Rgb,
    HueHue,
    Periodic1,
    Diagonal,
}

#[derive(Clone, Debug)]
pub struct Fit {
    knots: Vec<f64>,
    a: Vec<f64>,
    b: Vec<f64>,
    c: Vec<f64>,
}

pub fn is_identity(points: &[[f64; 2]], kind: Kind) -> bool {
    match kind {
        Kind::Rgb | Kind::HueHue | Kind::Diagonal => points.iter().all(|p| p[0] == p[1]),
        Kind::Periodic1 => points.iter().all(|p| p[1] == 1.0),
    }
}

pub fn fit(points: &[[f64; 2]], kind: Kind) -> Option<Fit> {
    if points.len() < 2 || is_identity(points, kind) {
        return None;
    }
    Some(match kind {
        Kind::Rgb => fit_rgb(points),
        _ => fit_hue(points, kind),
    })
}


fn fit_rgb(pts: &[[f64; 2]]) -> Fit {
    let mut slopes = estimate_rgb_slopes(pts);
    let mut fit = fit_rgb_spline(pts, &slopes);
    if adjust_rgb_slopes(pts, &mut slopes, &fit.knots) {
        fit = fit_rgb_spline(pts, &slopes);
    }
    fit
}

fn share_runs(secant_slope: &[f64], secant_len: &mut [f64], n: usize) {
    let mut i = 0;
    loop {
        let mut j = i;
        let mut dl = secant_len[i];
        while j < n - 2 && (secant_slope[j + 1] - secant_slope[j]).abs() < f(1e-6) {
            dl = f(dl + secant_len[j + 1]);
            j += 1;
        }
        for x in &mut secant_len[i..=j] {
            *x = dl;
        }
        if j >= n - 3 {
            break;
        }
        i = j + 1;
    }
}

fn secants(pts: &[[f64; 2]]) -> (Vec<f64>, Vec<f64>) {
    pts.windows(2)
        .map(|w| {
            let dx = f(w[1][0] - w[0][0]);
            let dy = f(w[1][1] - w[0][1]);
            (f(dy / dx), f(f(dx * dx + dy * dy).sqrt()))
        })
        .unzip()
}

fn estimate_rgb_slopes(pts: &[[f64; 2]]) -> Vec<f64> {
    let n = pts.len();
    let (secant_slope, mut secant_len) = secants(pts);
    if n == 2 {
        return vec![secant_slope[0], secant_slope[0]];
    }
    share_runs(&secant_slope, &mut secant_len, n);
    let mut slopes = vec![0.0];
    for k in 1..n - 1 {
        slopes.push(f(f(secant_len[k] * secant_slope[k] + secant_len[k - 1] * secant_slope[k - 1]) / f(secant_len[k] + secant_len[k - 1])));
    }
    slopes.push(f(0.01).max(f(0.5 * f(3.0 * secant_slope[n - 2] - slopes[n - 2]))));
    slopes[0] = f(0.01).max(f(0.5 * f(3.0 * secant_slope[0] - slopes[1])));
    slopes
}

fn fit_rgb_spline(pts: &[[f64; 2]], slopes: &[f64]) -> Fit {
    let mut fit = Fit { knots: vec![pts[0][0]], a: vec![], b: vec![], c: vec![] };
    for i in 0..pts.len() - 1 {
        let [xi, yi] = pts[i];
        let [xi1, yi1] = pts[i + 1];
        let dx = f(xi1 - xi);
        let secant = f(f(yi1 - yi) / dx);
        if f(f(slopes[i] + slopes[i + 1]) - f(2.0 * secant)).abs() < f(1e-6) {
            fit.c.push(yi);
            fit.b.push(slopes[i]);
            fit.a.push(f(f(0.5 * f(slopes[i + 1] - slopes[i])) / dx));
        } else {
            let aa = f(slopes[i] - secant);
            let bb = f(slopes[i + 1] - secant);
            let ksi = if f(aa * bb) >= 0.0 {
                f(f(xi + xi1) * 0.5)
            } else if aa.abs() > bb.abs() {
                f(xi1 + f(f(aa * dx) / f(slopes[i + 1] - slopes[i])))
            } else {
                f(xi + f(f(bb * dx) / f(slopes[i + 1] - slopes[i])))
            };
            let s_bar = f(f(f(2.0 * secant) - slopes[i + 1]) + f(f(f(slopes[i + 1] - slopes[i]) * f(ksi - xi)) / dx));
            let eta = f(f(s_bar - slopes[i]) / f(ksi - xi));
            fit.c.push(yi);
            fit.b.push(slopes[i]);
            fit.a.push(f(0.5 * eta));
            fit.c.push(f(yi + f(slopes[i] * f(ksi - xi)) + f(f(0.5 * eta) * f(f(ksi - xi) * f(ksi - xi)))));
            fit.b.push(s_bar);
            fit.a.push(f(f(0.5 * f(slopes[i + 1] - s_bar)) / f(xi1 - ksi)));
            fit.knots.push(ksi);
        }
        fit.knots.push(xi1);
    }
    fit
}

fn adjust_rgb_slopes(pts: &[[f64; 2]], slopes: &mut [f64], knots: &[f64]) -> bool {
    let mut adjusted = false;
    let mut i = 0;
    for &ksi in knots {
        if pts[i][0] == ksi {
            continue;
        }
        if i + 1 >= pts.len() {
            break;
        }
        let [xi, yi] = pts[i];
        let [xi1, yi1] = pts[i + 1];
        let s_bar = f(f(f(f(2.0 * f(yi1 - yi)) - f(f(ksi - xi) * slopes[i])) - f(f(xi1 - ksi) * slopes[i + 1])) / f(xi1 - xi));
        if s_bar < 0.0 {
            adjusted = true;
            let secant = f(f(yi1 - yi) / f(xi1 - xi));
            let blend = f(f(f(f(ksi - xi) * slopes[i]) + f(f(xi1 - ksi) * slopes[i + 1])) / f(xi1 - xi));
            let aim = f(f(0.01 * 0.5) * f(slopes[i] + slopes[i + 1])).min(secant);
            let adjust = f(f(f(2.0 * secant) - aim) / blend);
            slopes[i] = f(slopes[i] * adjust);
            slopes[i + 1] = f(slopes[i + 1] * adjust);
        }
        i += 1;
    }
    adjusted
}


fn fit_hue(points: &[[f64; 2]], kind: Kind) -> Fit {
    let periodic = kind != Kind::Diagonal;
    let horizontal = kind == Kind::Periodic1;
    let pts = prep_hue_curve_data(points, periodic, horizontal);
    let slopes = if periodic { estimate_hue_slopes(&pts) } else { scale_down_slopes(&pts, estimate_rgb_slopes(&pts)) };
    fit_hue_spline(&pts, &slopes)
}

fn prep_hue_curve_data(points: &[[f64; 2]], periodic: bool, horizontal: bool) -> Vec<[f64; 2]> {
    let n = points.len();
    let mut out: Vec<[f64; 2]> = points
        .iter()
        .map(|&[x, y]| {
            if periodic && x < 0.0 {
                [f(x + 1.0), if horizontal { y } else { f(y + 1.0) }]
            } else if periodic && x >= 1.0 {
                [f(x - 1.0), if horizontal { y } else { f(y - 1.0) }]
            } else {
                [x, y]
            }
        })
        .collect();
    for i in 0..n {
        let mut min = i;
        for j in i + 1..n {
            if out[j][0] < out[min][0] {
                min = j;
            }
        }
        out.swap(i, min);
    }
    let tol = f(2e-3);
    let x_span = f(out[n - 1][0] - out[0][0]);
    for i in 1..n {
        if f(out[i][0] - out[i - 1][0]) < f(x_span * tol) {
            out[i][0] = f(out[i - 1][0] + f(x_span * tol));
        }
    }
    if !horizontal {
        let y_span = f(out[n - 1][1] - out[0][1]);
        for i in 1..n {
            if f(out[i][1] - out[i - 1][1]) < f(y_span * tol) {
                out[i][1] = f(out[i - 1][1] + f(y_span * tol));
            }
        }
    }
    if periodic {
        let last = out[n - 1];
        out.insert(0, [f(last[0] - 1.0), if horizontal { last[1] } else { f(last[1] - 1.0) }]);
        let first = out[1];
        out.push([f(first[0] + 1.0), if horizontal { first[1] } else { f(first[1] + 1.0) }]);
    }
    out
}

fn estimate_hue_slopes(pts: &[[f64; 2]]) -> Vec<f64> {
    let n = pts.len();
    let (secant_slope, _) = secants(pts);
    if n == 2 {
        return vec![secant_slope[0], secant_slope[0]];
    }
    let mut slopes = vec![0.0];
    for i in 1..n - 1 {
        let denom = f(secant_slope[i] + secant_slope[i - 1]);
        let d = if denom.abs() < f(1e-3) {
            if denom < 0.0 {
                f(-1e-3)
            } else {
                f(1e-3)
            }
        } else {
            denom
        };
        let mut s = f(f(f(2.0 * secant_slope[i]) * secant_slope[i - 1]) / d);
        if f(secant_slope[i] * secant_slope[i - 1]) <= 0.0 {
            s = 0.0;
        }
        slopes.push(s);
    }
    slopes.push(f(0.5 * f(f(3.0 * secant_slope[n - 2]) - slopes[n - 2])));
    slopes[0] = f(0.5 * f(f(3.0 * secant_slope[0]) - slopes[1]));
    let mut slopes = scale_down_slopes(pts, slopes);
    slopes[0] = slopes[n - 2];
    slopes[n - 1] = slopes[1];
    slopes
}

fn scale_down_slopes(pts: &[[f64; 2]], mut slopes: Vec<f64>) -> Vec<f64> {
    let n = pts.len();
    if n == 2 {
        return slopes;
    }
    let (secant_slope, _) = secants(pts);
    for i in 0..n - 1 {
        let mut k = f(0.2);
        if slopes[i].abs() > slopes[i + 1].abs() {
            k = f(1.0 - k);
        }
        let m_near_min = f(slopes[i] + f(k * f(slopes[i + 1] - slopes[i])));
        let mut scale = 1.0;
        if m_near_min != 0.0 {
            scale = f(f(f(0.75 * 2.0) * secant_slope[i]) / m_near_min);
        }
        if scale < 1.0 {
            slopes[i] = f(scale * slopes[i]);
            slopes[i + 1] = f(scale * slopes[i + 1]);
        }
    }
    slopes
}

fn calc_ksi(i: usize, pts: &[[f64; 2]], slopes: &[f64]) -> f64 {
    let [x0, y0] = pts[i];
    let [x1, y1] = pts[i + 1];
    let k = f(0.2);
    let dx = f(x1 - x0);
    let mut secant = f(f(y1 - y0) / dx);
    let (mut m0, mut m1) = (slopes[i], slopes[i + 1]);
    if secant < 0.0 {
        m0 = -slopes[i];
        m1 = -slopes[i + 1];
        secant = -secant;
    }
    let x_mid = f(x0 + f(0.5 * dx));
    let left_bnd = f(x0 + f(dx * k));
    let right_bnd = f(x1 - f(dx * k));
    let (mut top_bnd, mut bottom_bnd, mut m_min, mut m_max) = (left_bnd, right_bnd, m0, m1);
    if m0 > m1 {
        m_max = m0;
        m_min = m1;
        top_bnd = right_bnd;
        bottom_bnd = left_bnd;
    }
    let dm = f(m_max - m_min);
    let b = f(1.0 - f(0.5 * k));
    let b_high = f(m_min + f(b * dm));
    let b_low = f(m_min + f(f(1.0 - b) * dm));
    let bbb = f(m_max * 4.0);
    let bb = f(m_max * f(1.1));
    let m_rel_diff = f(dm / f(0.01).max(m_max));
    let alpha = f(f(m_rel_diff - f(0.05)) / f(f(0.75) - f(0.05))).clamp(0.0, 1.0);
    top_bnd = f(x_mid + f(alpha * f(top_bnd - x_mid)));
    bottom_bnd = f(x_mid + f(alpha * f(bottom_bnd - x_mid)));
    if secant >= bbb {
        return x_mid;
    }
    if secant > bb {
        return f(top_bnd + f(f(f(secant - bb) / f(bbb - bb)) * f(x_mid - top_bnd)));
    }
    if secant >= b_high {
        return top_bnd;
    }
    if secant > b_low && b_high != b_low {
        return f(bottom_bnd + f(f(f(secant - b_low) / f(b_high - b_low)) * f(top_bnd - bottom_bnd)));
    }
    bottom_bnd
}

fn fit_hue_spline(pts: &[[f64; 2]], slopes: &[f64]) -> Fit {
    let mut fit = Fit { knots: vec![pts[0][0]], a: vec![], b: vec![], c: vec![] };
    for i in 0..pts.len() - 1 {
        let [x0, y0] = pts[i];
        let [x1, y1] = pts[i + 1];
        let dx = f(x1 - x0);
        let secant = f(f(y1 - y0) / dx);
        if f(f(slopes[i] + slopes[i + 1]) - f(2.0 * secant)).abs() <= f(1e-5) {
            fit.c.push(y0);
            fit.b.push(slopes[i]);
            fit.a.push(f(f(0.5 * f(slopes[i + 1] - slopes[i])) / dx));
        } else {
            let ksi = calc_ksi(i, pts, slopes);
            let m_bar = f(f(f(2.0 * secant) - slopes[i + 1]) + f(f(f(slopes[i + 1] - slopes[i]) * f(ksi - x0)) / f(x1 - x0)));
            let eta = f(f(m_bar - slopes[i]) / f(ksi - x0));
            fit.c.push(y0);
            fit.b.push(slopes[i]);
            fit.a.push(f(0.5 * eta));
            fit.c.push(f(f(y0 + f(slopes[i] * f(ksi - x0))) + f(f(f(0.5 * eta) * f(ksi - x0)) * f(ksi - x0))));
            fit.b.push(m_bar);
            fit.a.push(f(f(0.5 * f(slopes[i + 1] - m_bar)) / f(x1 - ksi)));
            fit.knots.push(ksi);
        }
        fit.knots.push(x1);
    }
    fit
}

pub fn eval(fit: Option<&Fit>, x: f64, identity: f64) -> f64 {
    let Some(Fit { knots, a, b, c }) = fit else { return identity };
    let n = a.len();
    let last = knots.len() - 1;
    if x <= knots[0] {
        return (x - knots[0]) * b[0] + c[0];
    }
    if x >= knots[last] {
        let t = knots[last] - knots[last - 1];
        let slope = 2.0 * a[n - 1] * t + b[n - 1];
        let offs = (a[n - 1] * t + b[n - 1]) * t + c[n - 1];
        return (x - knots[last]) * slope + offs;
    }
    let mut i = 0;
    while i < last - 1 && x >= knots[i + 1] {
        i += 1;
    }
    let t = x - knots[i];
    (a[i] * t + b[i]) * t + c[i]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_and_bent() {
        assert!(fit(&[[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]], Kind::Rgb).is_none());
        let s = fit(&[[0.0, 0.0], [0.25, 0.18], [0.5, 0.5], [0.75, 0.82], [1.0, 1.0]], Kind::Rgb).unwrap();
        for [x, y] in [[0.25, 0.18], [0.5, 0.5], [0.75, 0.82]] {
            assert!((eval(Some(&s), x, x) - y).abs() < 1e-5);
        }
        let ys: Vec<f64> = (0..=100).map(|i| eval(Some(&s), i as f64 / 100.0, 0.0)).collect();
        assert!(ys.windows(2).all(|w| w[1] >= w[0] - 1e-9));
    }
}
