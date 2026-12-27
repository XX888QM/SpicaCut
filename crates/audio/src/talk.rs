
use crate::Us;

pub const TALK_RATE: u32 = 16_000;
const STEP: usize = 160;

fn volume(len: usize, at: impl Fn(usize) -> f32) -> Vec<f32> {
    (0..len / STEP)
        .map(|k| {
            let sum: f64 = (k * STEP..(k + 1) * STEP).map(|i| (at(i) as f64).powi(2)).sum();
            (20.0 * ((sum / STEP as f64).sqrt() + 1e-6).log10()) as f32
        })
        .collect()
}

fn tenth(list: &[f32], q: f64, none: f32) -> f32 {
    let mut v = list.to_vec();
    v.sort_by(f32::total_cmp);
    v.get((list.len() as f64 * q) as usize).copied().unwrap_or(none)
}

pub fn levels(x: &[f32]) -> Vec<i8> {
    volume(x.len(), |i| x[i]).into_iter().map(|d| (d.max(-120.0) + 0.5).floor() as i8).collect()
}

pub fn measure(x: &[f32]) -> Vec<i8> {
    let bands = [volume(x.len(), |i| x[i]), volume(x.len(), |i| if i > 1 { x[i] - 2.0 * x[i - 1] + x[i - 2] } else { 0.0 })];
    let mut out = vec![-60i8; bands[0].len()];
    for db in &bands {
        let real: Vec<f32> = db.iter().copied().filter(|&d| d > -100.0).collect();
        let (floor, top) = (tenth(&real, 0.1, -60.0), tenth(&real, 0.9, -20.0));
        let th = (floor + 10.0).min((floor + top) / 2.0);
        for (o, &d) in out.iter_mut().zip(db) {
            *o = (*o).max((d - th + 0.5).floor().min(60.0) as i8);
        }
    }
    out
}

pub fn quiet(m: &[i8], a: Us, b: Us, min: Us) -> Vec<(Us, Us)> {
    const TICK: Us = 10_000;
    let mut out = Vec::new();
    let to = m.len().min((b / TICK).max(0) as usize);
    let mut i = ((a + TICK - 1) / TICK).max(0) as usize;
    while i < to {
        if m[i] > 0 {
            i += 1;
            continue;
        }
        let s = i;
        while i < to && m[i] <= 0 {
            i += 1;
        }
        if (i - s) as Us * TICK >= min {
            out.push((s as Us * TICK, i as Us * TICK));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 每10毫秒一个数() {
        let mut x: Vec<f32> = (0..16_000).map(|i| ((i as f32) * 0.3).sin() * if i < 8000 { 0.001 } else { 0.5 }).collect();
        x[..1600].fill(0.0);
        let l = levels(&x);
        assert_eq!(l.len(), 100);
        assert_eq!(l[0], -120);
        assert_eq!(l[20], -63);
        assert_eq!(l[60], -9);
        let m = measure(&x);
        assert!(m[10] <= 0 && m[60] > 0);
        assert_eq!(quiet(&m, 0, 1_000_000, 60_000), vec![(0, 500_000)]);
    }
}
