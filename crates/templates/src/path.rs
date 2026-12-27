
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Poly {
    pub parts: Vec<Vec<(f32, f32)>>,
}

impl Poly {
    pub fn length(&self) -> f32 {
        self.parts.iter().map(|p| p.windows(2).map(|w| dist(w[0], w[1])).sum::<f32>()).sum()
    }
    pub fn point_at(&self, k: f32) -> Option<(f32, f32)> {
        let total = self.length();
        let mut left = total * k.clamp(0.0, 1.0);
        let mut last = None;
        for p in &self.parts {
            for w in p.windows(2) {
                let d = dist(w[0], w[1]);
                if left <= d && d > 0.0 {
                    let u = left / d;
                    return Some((w[0].0 + (w[1].0 - w[0].0) * u, w[0].1 + (w[1].1 - w[0].1) * u));
                }
                left -= d;
                last = Some(w[1]);
            }
        }
        last.or_else(|| self.parts.first().and_then(|p| p.first().copied()))
    }
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

pub fn parse(d: &str) -> Result<Poly, String> {
    let toks = tokens(d)?;
    let mut out = Poly::default();
    let mut cur = (0.0f32, 0.0f32);
    let mut start = cur;
    let mut prev_ctrl: Option<(f32, f32)> = None;
    let mut prev_cmd = ' ';
    let mut i = 0;
    let mut cmd = ' ';
    let mut part: Vec<(f32, f32)> = Vec::new();
    let flush = |part: &mut Vec<(f32, f32)>, out: &mut Poly| {
        if part.len() > 1 {
            out.parts.push(std::mem::take(part));
        } else {
            part.clear();
        }
    };
    while i < toks.len() {
        if let Tok::Cmd(c) = toks[i] {
            cmd = c;
            i += 1;
            if c == 'Z' || c == 'z' {
                part.push(start);
                flush(&mut part, &mut out);
                cur = start;
                prev_cmd = 'Z';
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let n = match cmd.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'A' => 7,
            _ => return Err(format!("看不懂的路径命令 {cmd}：{d}")),
        };
        let mut v = [0.0f32; 7];
        for slot in v.iter_mut().take(n) {
            match toks.get(i) {
                Some(Tok::Num(x)) => *slot = *x,
                _ => return Err(format!("路径数字不够：{d}")),
            }
            i += 1;
        }
        let abs = |x: f32, y: f32| if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
        let up = cmd.to_ascii_uppercase();
        if part.is_empty() && up != 'M' {
            part.push(cur);
        }
        match up {
            'M' => {
                flush(&mut part, &mut out);
                cur = abs(v[0], v[1]);
                start = cur;
                part.push(cur);
                cmd = if rel { 'l' } else { 'L' };
                prev_ctrl = None;
            }
            'L' => {
                cur = abs(v[0], v[1]);
                part.push(cur);
                prev_ctrl = None;
            }
            'H' => {
                cur = (if rel { cur.0 + v[0] } else { v[0] }, cur.1);
                part.push(cur);
                prev_ctrl = None;
            }
            'V' => {
                cur = (cur.0, if rel { cur.1 + v[0] } else { v[0] });
                part.push(cur);
                prev_ctrl = None;
            }
            'C' | 'S' => {
                let (c1, c2, end) = if up == 'C' {
                    (abs(v[0], v[1]), abs(v[2], v[3]), abs(v[4], v[5]))
                } else {
                    let c1 = match (prev_ctrl, "CcSs".contains(prev_cmd)) {
                        (Some(p), true) => (2.0 * cur.0 - p.0, 2.0 * cur.1 - p.1),
                        _ => cur,
                    };
                    (c1, abs(v[0], v[1]), abs(v[2], v[3]))
                };
                cubic(&mut part, cur, c1, c2, end);
                prev_ctrl = Some(c2);
                cur = end;
            }
            'Q' | 'T' => {
                let (q, end) = if up == 'Q' {
                    (abs(v[0], v[1]), abs(v[2], v[3]))
                } else {
                    let q = match (prev_ctrl, "QqTt".contains(prev_cmd)) {
                        (Some(p), true) => (2.0 * cur.0 - p.0, 2.0 * cur.1 - p.1),
                        _ => cur,
                    };
                    (q, abs(v[0], v[1]))
                };
                let c1 = (cur.0 + 2.0 / 3.0 * (q.0 - cur.0), cur.1 + 2.0 / 3.0 * (q.1 - cur.1));
                let c2 = (end.0 + 2.0 / 3.0 * (q.0 - end.0), end.1 + 2.0 / 3.0 * (q.1 - end.1));
                cubic(&mut part, cur, c1, c2, end);
                prev_ctrl = Some(q);
                cur = end;
            }
            'A' => {
                let end = abs(v[5], v[6]);
                arc(&mut part, cur, v[0], v[1], v[2], v[3] != 0.0, v[4] != 0.0, end);
                prev_ctrl = None;
                cur = end;
            }
            _ => {}
        }
        prev_cmd = cmd;
    }
    flush(&mut part, &mut out);
    Ok(out)
}

fn cubic(out: &mut Vec<(f32, f32)>, p0: (f32, f32), c1: (f32, f32), c2: (f32, f32), p1: (f32, f32)) {
    const N: usize = 24;
    for k in 1..=N {
        let t = k as f32 / N as f32;
        let u = 1.0 - t;
        let f = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
        out.push((f(p0.0, c1.0, c2.0, p1.0), f(p0.1, c1.1, c2.1, p1.1)));
    }
}

#[allow(clippy::too_many_arguments)]
fn arc(out: &mut Vec<(f32, f32)>, p0: (f32, f32), rx: f32, ry: f32, rot: f32, large: bool, sweep: bool, p1: (f32, f32)) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || p0 == p1 {
        out.push(p1);
        return;
    }
    let phi = rot.to_radians();
    let (s, c) = phi.sin_cos();
    let dx = (p0.0 - p1.0) / 2.0;
    let dy = (p0.1 - p1.1) / 2.0;
    let x1 = c * dx + s * dy;
    let y1 = -s * dx + c * dy;
    let l = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if l > 1.0 {
        rx *= l.sqrt();
        ry *= l.sqrt();
    }
    let num = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = if den == 0.0 { 0.0 } else { (num / den).sqrt() };
    if large == sweep {
        k = -k;
    }
    let cx1 = k * rx * y1 / ry;
    let cy1 = -k * ry * x1 / rx;
    let cx = c * cx1 - s * cy1 + (p0.0 + p1.0) / 2.0;
    let cy = s * cx1 + c * cy1 + (p0.1 + p1.1) / 2.0;
    let ang = |ux: f32, uy: f32, vx: f32, vy: f32| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let t1 = ang(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut dt = ang((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry);
    if !sweep && dt > 0.0 {
        dt -= std::f32::consts::TAU;
    } else if sweep && dt < 0.0 {
        dt += std::f32::consts::TAU;
    }
    const N: usize = 24;
    for i in 1..=N {
        let t = t1 + dt * i as f32 / N as f32;
        let (st, ct) = t.sin_cos();
        out.push((cx + c * rx * ct - s * ry * st, cy + s * rx * ct + c * ry * st));
    }
}

#[derive(Debug, Clone, Copy)]
enum Tok {
    Cmd(char),
    Num(f32),
}

fn tokens(d: &str) -> Result<Vec<Tok>, String> {
    let b = d.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut arc_pos: Option<usize> = None;
    while i < b.len() {
        let ch = b[i] as char;
        if ch.is_ascii_alphabetic() && ch != 'e' && ch != 'E' {
            out.push(Tok::Cmd(ch));
            arc_pos = if ch == 'A' || ch == 'a' { Some(0) } else { None };
            i += 1;
        } else if ch.is_ascii_digit() || ch == '.' || ch == '-' || ch == '+' {
            if let Some(p) = arc_pos {
                if p % 7 == 3 || p % 7 == 4 {
                    out.push(Tok::Num(if ch == '1' { 1.0 } else { 0.0 }));
                    i += 1;
                    arc_pos = Some(p + 1);
                    continue;
                }
            }
            let st = i;
            i += 1;
            let mut dot = ch == '.';
            while i < b.len() {
                let c = b[i] as char;
                if c.is_ascii_digit() {
                    i += 1;
                } else if c == '.' && !dot {
                    dot = true;
                    i += 1;
                } else if (c == 'e' || c == 'E') && i + 1 < b.len() && ((b[i + 1] as char).is_ascii_digit() || b[i + 1] == b'-') {
                    i += 2;
                } else {
                    break;
                }
            }
            out.push(Tok::Num(d[st..i].parse().map_err(|_| format!("路径里看不懂的数：{}", &d[st..i]))?));
            if let Some(p) = arc_pos {
                arc_pos = Some(p + 1);
            }
        } else {
            i += 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 直线和弧的长度() {
        let p = parse("M0 0H100V100").unwrap();
        assert!((p.length() - 200.0).abs() < 1e-3);
        assert_eq!(p.point_at(0.25), Some((50.0, 0.0)));
        let a = parse("M0 50a50 50 0 0 1 100 0").unwrap();
        assert!((a.length() - std::f32::consts::PI * 50.0).abs() < 0.5);
        let b = parse("M0 50a50 50 0 01100 0").unwrap();
        assert!((b.length() - a.length()).abs() < 1e-3);
    }

    #[test]
    fn 二次曲线取中点() {
        let p = parse("M120 320Q540 90 960 320").unwrap();
        let (x, y) = p.point_at(0.5).unwrap();
        assert!((x - 540.0).abs() < 1.0 && (y - 205.0).abs() < 1.0);
    }
}
