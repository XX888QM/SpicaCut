// 画面特效、滤镜、风格。画出来的那层按现版画布（fx.js / fx.html）一笔一笔在每个像素上重算，
// 最后盖在底图上：out = 层 + 底图 × (1 − 层的不透明度)。

/* ── 调色（滤镜、风格） ── */
fn gtab(j: u32) -> f32 { return u.grade[4u + j / 4u][j % 4u]; }
fn curve(ch: u32, x: f32) -> f32 {
  let n = u32(u.grade[3].y + 0.5);
  let p = clamp(x, 0.0, 1.0) * f32(n - 1u);
  let i = min(n - 2u, u32(floor(p)));
  let a = gtab(ch * 17u + i); let b = gtab(ch * 17u + i + 1u);
  return a + (b - a) * (p - f32(i));
}
fn grade(c: vec4f) -> vec4f {
  if ((u.flags & 1u) == 0u || c.a <= 0.0) { return c; }
  var v = c.rgb / c.a;
  v = clamp(vec3f(dot(u.grade[0].xyz, v) + u.grade[0].w, dot(u.grade[1].xyz, v) + u.grade[1].w, dot(u.grade[2].xyz, v) + u.grade[2].w), vec3f(0.0), vec3f(1.0));
  let l = dot(v, vec3f(0.2126, 0.7152, 0.0722));
  v = clamp(vec3f(l) + u.grade[3].x * (v - vec3f(l)), vec3f(0.0), vec3f(1.0));
  v = vec3f(curve(0u, v.r), curve(1u, v.g), curve(2u, v.b));
  return vec4f(v * c.a, c.a);
}
// 底图取样夹在画面里：抖动、错位、分色挪出去的地方用边上的颜色补，不露透明
fn src(uv: vec2f) -> vec4f { return grade(tap_edge(0u, uv)); }

/* ── 颗粒：现版那张 256×256 噪点，每帧换个位置铺 ── */
fn grain_v(i: i32) -> f32 { return (R(i, 1) + R(i, 2) + R(i, 3)) / 3.0 - 0.5; }
fn grain(t: f32, alpha: f32) {
  let f = i32(floor(t * 24.0 + 1e-6)); let k = max(1.0, 1.6 * M);
  let q = vec2i(floor(PX / k)) + vec2i(i32(floor(R(f, 31) * 256.0)), i32(floor(R(f, 32) * 256.0)));
  let i = (q.y & 255) * 256 + (q.x & 255);
  let s = grain_v(i) * 0.6 + (grain_v((i + 1) % 65536) + grain_v((i + 256) % 65536)) * 0.25;
  let a = min(255.0, round(abs(s) * 400.0)) / 255.0 * alpha;
  put(vec4f(vec3f(select(0.0, 1.0, s > 0.0)) * a, a));
}

/* ── 氛围 ── */
fn fx_bokeh(t: f32) {
  addm = true;
  var tint = array<vec3f, 4>(vec3f(255.0, 196.0, 120.0), vec3f(255.0, 150.0, 110.0), vec3f(255.0, 224.0, 170.0), vec3f(190.0, 220.0, 255.0));
  for (var i = 0; i < 34; i++) {
    let fi = f32(i);
    let z = R(i, 1); let r = mix(26.0, 120.0, z * z) * M; let sp = mix(0.012, 0.04, z);
    let y = (1.15 - fmod(R(i, 2) + t * sp, 1.3)) * H; let x = (R(i, 3) + 0.02 * sin(t * (0.4 + R(i, 4)) + fi)) * W;
    let d = distance(PX, vec2f(x, y));
    if (d > r + 1.0) { continue; }
    let a = mix(0.1, 0.34, R(i, 5)) * (0.6 + 0.4 * sin(t * mix(0.6, 1.6, R(i, 6)) + R(i, 7) * TAU));
    let c = tint[i % 4];
    put(grad4(d / r, 0.0, col(c, a * 0.75), 0.82, col(c, a), 0.93, col(c, a * 0.7), 1.0, vec4f(0.0)) * disc(vec2f(x, y), r));
  }
}

fn fx_gold(t: f32) {
  addm = true;
  glow(0.5 * W, 1.05 * H, max(W, H) * 0.6, vec3f(255.0, 170.0, 60.0), 0.16);
  for (var i = 0; i < 240; i++) {
    let z = R(i, 1); let p = fract(R(i, 2) + t * mix(0.04, 0.13, z)); let y = (1.04 - p * 1.1) * H;
    if (abs(PX.y - y) > 30.0 * M) { continue; }
    let x = (R(i, 3) + 0.03 * sin(t * mix(0.5, 1.4, R(i, 4)) + f32(i))) * W;
    if (abs(PX.x - x) > 30.0 * M) { continue; }
    let tw = max(0.0, sin(t * mix(2.0, 5.0, R(i, 5)) + R(i, 6) * TAU));
    let a = (0.25 + 0.75 * tw) * clamp(p * 6.0, 0.0, 1.0) * clamp((1.0 - p) * 2.4, 0.0, 1.0); let r = mix(1.8, 7.0, z * z) * M;
    put(col(vec3f(255.0, 200.0 + floor(40.0 * tw), 110.0 + floor(80.0 * tw)), a) * disc(vec2f(x, y), r));
    if (z > 0.6) { put(col(vec3f(255.0, 190.0, 90.0), a * 0.26) * disc(vec2f(x, y), r * 4.0)); }
  }
}

fn fx_stars(t: f32) {
  addm = true;
  for (var i = 0; i < 46; i++) {
    let life = mix(1.1, 2.4, R(i, 1)); let n = floor(t / life + R(i, 2)); let p = t / life + R(i, 2) - n;
    let ni = i32(n);
    let k = pow(sin(p * PI), 2.0); let x = R(i, 3 + ni * 2) * W; let y = R(i, 4 + ni * 2) * H; let big = pow(R(i, 5 + ni), 3.0);
    let L = mix(16.0, 90.0, big) * M * (0.4 + 0.6 * k);
    let q = PX - vec2f(x, y);
    if (abs(q.x) > L || abs(q.y) > L) { continue; }
    var c = vec3f(215.0, 232.0, 255.0);
    if (R(i, 6) < 0.7) { c = vec3f(255.0, 240.0, 200.0); }
    put(grad3(length(q) / (L * 0.55), 0.0, col(c, 0.75 * k), 0.2, col(c, 0.25 * k), 1.0, vec4f(0.0)));
    // 四角星：四条凹边，近似 √|x| + √|y| ≤ 1
    let l = rot2(q, -0.12 * sin(t + f32(i)));
    let s = sqrt(abs(l.x) / (0.7 * L)) + sqrt(abs(l.y) / L);
    put(col(vec3f(255.0), k * clamp((1.0 - s) * L * 0.35 + 0.5, 0.0, 1.0)));
  }
}

fn fx_fireflies(t: f32) {
  put(col(vec3f(2.0, 10.0, 16.0), 0.22));
  addm = true;
  for (var i = 0; i < 46; i++) {
    let fi = f32(i);
    let a = t * mix(0.2, 0.55, R(i, 1)) + R(i, 2) * TAU;
    let x = (R(i, 3) + 0.06 * sin(a) + 0.03 * sin(a * 2.3 + fi)) * W; let y = (0.15 + 0.85 * R(i, 4) + 0.05 * cos(a * 1.4 + fi)) * H;
    let r = mix(14.0, 34.0, R(i, 7)) * M;
    let d = distance(PX, vec2f(x, y));
    if (d >= r) { continue; }
    let k = pow(max(0.0, sin(t * mix(0.9, 2.0, R(i, 5)) + R(i, 6) * TAU)), 1.5);
    put(grad3(d / r, 0.0, col(vec3f(250.0, 255.0, 200.0), k), 0.18, col(vec3f(206.0, 255.0, 110.0), k * 0.7), 1.0, vec4f(0.0)));
  }
}

fn fx_leak(t: f32) {
  addm = true;
  let RR = max(W, H);
  var sx = array<f32, 4>(-0.04, 1.05, 0.3, 0.86);
  var sy = array<f32, 4>(0.25, 0.62, 1.06, -0.08);
  var sr = array<f32, 4>(0.75, 0.7, 0.6, 0.55);
  var sc = array<vec3f, 4>(vec3f(255.0, 120.0, 30.0), vec3f(255.0, 60.0, 60.0), vec3f(255.0, 190.0, 70.0), vec3f(255.0, 70.0, 140.0));
  var sa = array<f32, 4>(1.0, 0.85, 0.7, 0.7);
  var sf = array<f32, 4>(0.31, 0.23, 0.41, 0.19);
  for (var i = 0; i < 4; i++) {
    let fi = f32(i);
    let pulse = 0.95 + 0.4 * sin(t * sf[i] * TAU + fi * 2.1) + 0.15 * sin(t * sf[i] * 2.7 * TAU + fi);
    glow((sx[i] + 0.09 * sin(t * 0.37 + fi * 1.7)) * W, (sy[i] + 0.16 * sin(t * 0.29 + fi * 2.9)) * H, sr[i] * RR * (0.85 + 0.2 * sin(t * 0.5 + fi)), sc[i], sa[i] * max(0.12, pulse));
  }
  let p = fmod(t, 5.2) / 1.5;
  if (p < 1.0) {
    let x = mix(-0.4, 1.3, p); let k = sin(p * PI) * 0.8;
    put(grad4(lin_t(x, 0.0, x + 0.38, 0.12), 0.0, vec4f(0.0), 0.45, col(vec3f(255.0, 170.0, 90.0), k), 0.6, col(vec3f(255.0, 90.0, 90.0), k * 0.6), 1.0, vec4f(0.0)));
  }
}

fn fx_rays(t: f32) {
  addm = true;
  let RR = length(vec2f(W, H)) * 1.2; let o = vec2f(-0.08 * W, -0.12 * H);
  let q = PX - o; let d = length(q); let ang = atan2(q.y, q.x);
  for (var i = 0; i < 9; i++) {
    let fi = f32(i);
    let mid = mix(0.12, 1.42, (fi + 0.5) / 9.0) + 0.02 * sin(t * 0.35 + fi * 1.9);
    let half = mix(0.025, 0.075, R(i, 1));
    let a = mix(0.22, 0.55, R(i, 2)) * (0.7 + 0.3 * sin(t * mix(0.5, 1.1, R(i, 3)) + fi * 2.0));
    // 楔形，边上按 14px 高斯糊开
    let edge = (half - abs(ang - mid)) * d;
    let cov = phi(edge / (14.0 * M)) * phi((RR - d) / (14.0 * M));
    if (cov < 0.002) { continue; }
    put(grad3(d / RR, 0.0, col(vec3f(255.0, 232.0, 186.0), a), 0.55, col(vec3f(255.0, 222.0, 164.0), a * 0.5), 1.0, vec4f(0.0)) * cov);
  }
  glow(o.x, o.y, RR * 0.6, vec3f(255.0, 240.0, 205.0), 0.75);
}

// 两圆渐变（画布 createRadialGradient(c0,r0,c1,r1)）在当前点的位置 ω
fn radial2(c0: vec2f, r0: f32, c1: vec2f, r1: f32) -> f32 {
  let cd = c1 - c0; let dr = r1 - r0; let pd = PX - c0;
  let a = dot(cd, cd) - dr * dr; let b = dot(pd, cd) + r0 * dr; let c = dot(pd, pd) - r0 * r0;
  let disc_ = b * b - a * c;
  if (disc_ < 0.0) { return -1.0; }
  let s = sqrt(disc_);
  let w1 = (b + s) / a; let w2 = (b - s) / a;
  let hi = max(w1, w2); let lo = min(w1, w2);
  if (r0 + hi * dr >= 0.0) { return hi; }
  if (r0 + lo * dr >= 0.0) { return lo; }
  return -1.0;
}
// 圆弧描边（画布角度：从 +x 顺时针）
fn arc_stroke(c: vec2f, r: f32, a0: f32, a1: f32, w: f32, round_cap: bool) -> f32 {
  let q = PX - c;
  var a = atan2(q.y, q.x);
  let span = a1 - a0;
  var rel = fmod(a - a0, TAU);
  if (rel <= span) { return cover(w * 0.5 - abs(length(q) - r)); }
  let e0 = c + vec2f(cos(a0), sin(a0)) * r; let e1 = c + vec2f(cos(a1), sin(a1)) * r;
  if (round_cap) { return cover(w * 0.5 - min(distance(PX, e0), distance(PX, e1))); }
  return 0.0;
}

fn fx_bubbles(t: f32) {
  for (var i = 0; i < 26; i++) {
    let z = R(i, 1); let r = mix(16.0, 66.0, z * z) * M; let p = fract(R(i, 2) + t * mix(0.07, 0.15, R(i, 3)));
    let y = (1.1 - p * 1.25) * H; let x = (R(i, 4) + 0.025 * sin(t * 1.3 + f32(i) * 2.0)) * W;
    let c = vec2f(x, y);
    if (distance(PX, c) > r + 2.0) { continue; }
    let w = radial2(c - vec2f(0.3 * r), 0.1 * r, c, r);
    if (w >= 0.0) {
      put(grad4(w, 0.0, col(vec3f(255.0), 0.08), 0.7, col(vec3f(190.0, 225.0, 255.0), 0.06), 0.92, col(vec3f(255.0, 200.0, 240.0), 0.3), 1.0, col(vec3f(180.0, 240.0, 255.0), 0.5)) * disc(c, r));
    }
    put(col(vec3f(255.0), 0.85 * arc_stroke(c, r * 0.74, PI * 1.08, PI * 1.42, max(1.0, r * 0.07), true)));
    put(col(vec3f(255.0), 0.8 * disc(c + vec2f(0.4 * r, 0.42 * r), r * 0.08)));
  }
}

fn fx_snow(t: f32) {
  let flakes = i32(round(150.0 * max(W, H) / min(W, H) / 1.78 + 60.0));
  for (var i = 0; i < flakes; i++) {
    let z = pow(R(i, 1), 1.6); let r = mix(3.0, 17.0, z) * M; let v = mix(0.05, 0.19, z) * (0.8 + 0.4 * R(i, 2));
    let y = (fmod(R(i, 3) + v * t * 1.2, 1.1) - 0.05) * H;
    if (abs(PX.y - y) > r + 1.0) { continue; }
    let x = fract(R(i, 4) + 0.012 * t * (0.4 + z) + (0.012 + 0.02 * z) * sin(t * (0.5 + R(i, 5)) + R(i, 6) * TAU)) * W * 1.06 - W * 0.03;
    let d = distance(PX, vec2f(x, y));
    if (d > r + 1.0) { continue; }
    let a = mix(0.45, 0.95, R(i, 7)) * select(1.0, 0.7, z > 0.85);
    put(grad3(d / r, 0.0, col(vec3f(255.0), a), select(0.5, 0.25, z > 0.7), col(vec3f(255.0), a * 0.85), 1.0, vec4f(0.0)) * disc(vec2f(x, y), r));
  }
}

fn fx_rain(t: f32) {
  put(col(vec3f(16.0, 28.0, 44.0), 0.2));
  let n = i32(round(190.0 * max(1.0, W / H)));
  for (var i = 0; i < n; i++) {
    let z = R(i, 1); let len = mix(40.0, 150.0, z) * M; let v = mix(1.1, 2.3, z);
    let q = R(i, 2) + t * v; let p = fract(q); let k = i32(floor(q));
    let y = (p * 1.3 - 0.15) * H;
    if (PX.y < y - 4.0 * M || PX.y > y + len + 4.0 * M) { continue; }
    let x = (R(i, 3 + k % 7) * 1.2 - 0.1) * W - p * 0.06 * W;
    let c = line_round(vec2f(x, y), vec2f(x - len * 0.11, y + len), mix(1.0, 2.6, z) * M);
    if (c > 0.0) { put(col(vec3f(214.0, 232.0, 255.0), mix(0.16, 0.55, z) * c)); }
  }
}

// 花瓣的半宽（y 从 −0.95 到 1，照现版贝塞尔取的点）
fn petal_w(y: f32) -> f32 {
  var ys = array<f32, 5>(-0.95, -0.737, -0.219, 0.421, 1.0);
  var ws = array<f32, 5>(0.14, 0.523, 0.692, 0.551, 0.0);
  if (y < ys[0] || y > ys[4]) { return -1.0; }
  for (var i = 0; i < 4; i++) {
    if (y <= ys[i + 1]) { return mix(ws[i], ws[i + 1], (y - ys[i]) / (ys[i + 1] - ys[i])); }
  }
  return 0.0;
}

fn fx_petals(t: f32) {
  var top = array<vec3f, 3>(vec3f(255.0, 240.0, 244.0), vec3f(255.0, 227.0, 236.0), vec3f(255.0, 214.0, 226.0));
  var bot = array<vec3f, 3>(vec3f(255.0, 159.0, 188.0), vec3f(255.0, 179.0, 200.0), vec3f(249.0, 132.0, 168.0));
  for (var i = 0; i < 44; i++) {
    let fi = f32(i);
    let z = R(i, 1); let r = mix(13.0, 34.0, z) * M; let p = fract(R(i, 2) + t * mix(0.08, 0.17, z)); let y = (p * 1.2 - 0.1) * H;
    if (abs(PX.y - y) > r + 2.0) { continue; }
    let x = (R(i, 3) * 1.25 - 0.05 - p * 0.18 + 0.03 * sin(t * mix(0.8, 1.7, R(i, 4)) + fi)) * W;
    if (abs(PX.x - x) > r + 2.0) { continue; }
    let ang = t * mix(0.5, 1.7, R(i, 5)) * select(-1.0, 1.0, i % 2 == 1) + fi;
    let sy = mix(0.3, 1.0, abs(sin(t * mix(0.9, 2.0, R(i, 6)) + fi)));
    let l = rot2(PX - vec2f(x, y), -ang) / vec2f(r, r * sy);
    let w = petal_w(l.y);
    if (w < 0.0) { continue; }
    var d = w - abs(l.x);
    if (abs(l.x) < 0.14) { d = min(d, l.y - (-0.72 - abs(l.x) / 0.14 * 0.23)); }
    let cv0 = cover(d * r * sy);
    if (cv0 <= 0.0) { continue; }
    let g = mix(top[i % 3], bot[i % 3], clamp((l.y + 1.0) / 2.0, 0.0, 1.0));
    put(col(g, mix(0.75, 0.97, z) * cv0));
  }
}

fn fx_confetti(t: f32) {
  var cs = array<vec3f, 7>(vec3f(255.0, 77.0, 109.0), vec3f(255.0, 210.0, 63.0), vec3f(61.0, 220.0, 151.0), vec3f(76.0, 201.0, 240.0), vec3f(179.0, 136.0, 255.0), vec3f(255.0, 142.0, 60.0), vec3f(255.0));
  for (var i = 0; i < 260; i++) {
    let lp = mix(3.4, 5.6, R(i, 1));
    var start = R(i, 2) * lp;
    if (i < 130) { start = R(i, 2) * 0.9; }
    let s = t - start;
    if (s < 0.0) { continue; }
    let p = fmod(s, lp) / lp; let n = i32(floor(s / lp));
    if (i < 80 && n > 0) { continue; }
    let y = mix(-0.06, 1.08, p) * H;
    if (abs(PX.y - y) > 60.0 * M) { continue; }
    let x = (R(i, 3 + n) + 0.035 * sin(s * (1.2 + R(i, 4) * 1.6) + R(i, 5) * TAU)) * W;
    if (abs(PX.x - x) > 60.0 * M) { continue; }
    let turn = s * mix(2.0, 6.0, R(i, 6)) + R(i, 7) * TAU;
    let flip = cos(s * mix(3.0, 8.0, R(i, 8)) + R(i, 9) * TAU);
    let c = cs[min(6, i32(floor(R(i, 10) * 7.0)))];
    let ga = clamp((1.0 - p) * 6.0, 0.0, 1.0) * 0.95;
    let l = rot2(PX - vec2f(x, y), -turn * 0.5);
    if (i % 9 == 0) { // 卷起来的长彩带
      var d = 1e9;
      var prev = vec2f(0.0);
      for (var k = 0; k <= 14; k++) {
        let uu = f32(k) / 14.0;
        let pt = vec2f(sin(uu * 9.0 + s * 5.0) * 13.0 * M, (uu - 0.5) * 90.0 * M);
        if (k > 0) { d = min(d, seg_dist(l, prev, pt)); }
        prev = pt;
      }
      put(col(c, ga * cover(3.5 * M - d)));
    } else {
      let w = mix(18.0, 34.0, R(i, 11)) * M; let h = mix(13.0, 24.0, R(i, 12)) * M;
      var fl = flip;
      if (fl == 0.0) { fl = 0.01; }
      let dd = min(w * 0.5 - abs(l.x), (h * 0.5 - abs(l.y / fl)) * abs(fl));
      let cvv = cover(dd);
      if (cvv <= 0.0) { continue; }
      put(col(c, ga * cvv));
      if (flip < 0.0) { put(col(vec3f(0.0), 0.25 * ga * cvv)); } else { put(col(vec3f(255.0), 0.14 * ga * cvv)); }
    }
  }
}

fn fx_fireworks(t: f32) {
  addm = true;
  var tones = array<vec3f, 5>(vec3f(255.0, 120.0, 90.0), vec3f(255.0, 214.0, 110.0), vec3f(130.0, 220.0, 255.0), vec3f(255.0, 130.0, 200.0), vec3f(170.0, 255.0, 150.0));
  let b1 = i32(floor(t / 0.55));
  for (var b = max(-2, b1 - 4); b <= b1; b++) {
    let t0 = f32(b) * 0.55; let s = t - t0;
    if (s < 0.0 || s > 2.1) { continue; }
    let i = ((b % 97) + 97) % 97;
    let cx = mix(0.16, 0.84, R(i, 1)) * W; let cy = mix(0.12, 0.5, R(i, 2)) * H; let big = mix(0.2, 0.34, R(i, 3)) * min(W, H) * 1.15;
    let rgb = tones[i % 5];
    let up = clamp(s / 0.45, 0.0, 1.0);
    if (up < 1.0) {
      let y = mix(H * 1.02, cy, 1.0 - (1.0 - up) * (1.0 - up));
      put(col(vec3f(255.0, 230.0, 190.0), 0.9 * (1.0 - up * 0.5)) * line_round(vec2f(cx, y), vec2f(cx, y + 60.0 * M * (1.0 - up)), 4.0 * M));
      continue;
    }
    let q = (s - 0.45) / 1.65; let ex = 1.0 - pow(1.0 - q, 3.0); let fade = pow(1.0 - q, 1.4);
    let drop = q * q * 0.16 * H;
    if (distance(PX, vec2f(cx, cy + drop)) > big + 10.0 * M) {
      if (q < 0.2) { glow(cx, cy, big * 1.4, rgb, 0.5 * (1.0 - q / 0.2)); }
      continue;
    }
    for (var k = 0; k < 64; k++) {
      let a = f32(k) / 64.0 * TAU + R(k, i) * 0.1; let d = big * ex * mix(0.45, 1.0, R(k, i + 5)); let d0 = d * mix(0.72, 0.9, q);
      let dv = vec2f(cos(a), sin(a));
      let p1 = vec2f(cx, cy + drop) + dv * d; let p0 = vec2f(cx, cy + drop * 0.8) + dv * d0;
      let c1 = line_round(p0, p1, mix(3.5, 7.0, R(k, 9)) * M);
      if (c1 > 0.0) { put(col(rgb, fade * (0.6 + 0.4 * sin(t * 24.0 + f32(k) * 3.0)) * c1)); }
      let c2 = disc(p1, 3.4 * M);
      if (c2 > 0.0) { put(col(vec3f(255.0), fade * 0.9 * c2)); }
    }
    if (q < 0.2) { glow(cx, cy, big * 1.4, rgb, 0.5 * (1.0 - q / 0.2)); }
  }
}

// 心形有向距离（iq），尖在下
fn heart_sd(p0: vec2f) -> f32 {
  let p = vec2f(abs(p0.x), p0.y);
  if (p.y + p.x > 1.0) { return length(p - vec2f(0.25, 0.75)) - 0.35355; }
  let a = p - vec2f(0.0, 1.0); let b = p - 0.5 * max(p.x + p.y, 0.0);
  return sqrt(min(dot(a, a), dot(b, b))) * sign(p.x - p.y);
}

fn fx_hearts(t: f32) {
  var ca = array<vec3f, 4>(vec3f(255.0, 92.0, 138.0), vec3f(255.0, 143.0, 177.0), vec3f(255.0, 194.0, 212.0), vec3f(255.0, 77.0, 77.0));
  var cb = array<vec3f, 4>(vec3f(255.0, 45.0, 98.0), vec3f(255.0, 92.0, 138.0), vec3f(255.0, 143.0, 177.0), vec3f(217.0, 20.0, 60.0));
  for (var i = 0; i < 30; i++) {
    let fi = f32(i);
    let lp = mix(3.2, 6.0, R(i, 1)); let s = t + R(i, 2) * lp; let n = floor(s / lp); let p = s / lp - n;
    let z = R(i, 3);
    let r = mix(16.0, 50.0, z * z) * M * (0.5 + 0.5 * clamp(p * 5.0, 0.0, 1.0)) * (1.0 + 0.06 * sin(t * 7.0 + fi));
    let y = mix(1.08, 0.05, pow(p, 0.9)) * H;
    if (abs(PX.y - y) > r * 1.3) { continue; }
    let x = (R(i, 4 + i32(n)) + 0.03 * sin(s * (1.0 + R(i, 5)) * 1.6 + fi)) * W;
    if (abs(PX.x - x) > r * 1.3) { continue; }
    let l = rot2(PX - vec2f(x, y), -0.28 * sin(s * 1.3 + fi * 2.0)) / r;
    let ga = clamp(p * 8.0, 0.0, 1.0) * clamp((1.0 - p) * 2.6, 0.0, 1.0) * mix(0.6, 0.95, z);
    // 现版的心：宽约 2、从 −1（上）到 0.95（尖），把 iq 的心放大 1.77 倍、翻过来
    let d = heart_sd(vec2f(l.x, 0.95 - l.y) / 1.77) * 1.77;
    let cvv = cover(-d * r);
    if (cvv <= 0.0) { continue; }
    let k = min(3, i32(floor(R(i, 6) * 4.0)));
    put(col(mix(ca[k], cb[k], clamp((l.y + 0.9) / 1.9, 0.0, 1.0)), ga * cvv));
    let e = rot2(l - vec2f(-0.5, -0.52), 0.6) / vec2f(0.2, 0.13);
    put(col(vec3f(255.0), 0.45 * ga * cover((1.0 - length(e)) * r * 0.13)));
  }
}

/* ── 胶片复古 ── */
fn fx_oldfilm(t: f32) {
  let f = i32(floor(t * 18.0 + 1e-6));
  put(col(vec3f(20.0, 12.0, 0.0), 0.04 + 0.1 * R(f, 1) * R(f, 2)));
  vignette(0.85, vec3f(12.0, 6.0, 0.0), 0.3 + 0.03 * R(f, 3));
  for (var i = 0; i < 4; i++) {
    let g = i32(floor(f32(f) / f32(3 + i * 2)));
    if (R(g, 40 + i) > 0.55) { continue; }
    let x = (R(g, 50 + i) + (R(f, 60 + i) - 0.5) * 0.004) * W;
    var c = col(vec3f(10.0, 5.0, 0.0), 0.25 + 0.25 * R(f, 70 + i));
    if (i % 2 == 1) { c = col(vec3f(255.0, 245.0, 220.0), 0.2 + 0.25 * R(f, 70 + i)); }
    let lw = (0.8 + 1.6 * R(g, 80 + i)) * M;
    var y0 = R(g, 91 + i) * H * 0.6;
    if (R(g, 90 + i) < 0.6) { y0 = 0.0; }
    put(c * line_butt(vec2f(x, y0), vec2f(x + (R(g, 92 + i) - 0.5) * 8.0 * M, y0 + (0.4 + R(g, 93 + i)) * H), lw));
  }
  for (var i = 0; i < 7; i++) {
    if (R(f, 100 + i) > 0.5) { continue; }
    let x = R(f, 110 + i) * W; let y = R(f, 120 + i) * H; let r = (2.0 + 7.0 * pow(R(f, 130 + i), 2.0)) * M;
    var c = col(vec3f(255.0, 248.0, 225.0), 0.7);
    if (R(f, 140 + i) < 0.6) { c = col(vec3f(15.0, 8.0, 0.0), 0.7); }
    if (i % 3 == 0) {
      let a0 = R(f, 150 + i) * TAU;
      put(c * arc_stroke(vec2f(x, y), r * 3.0, a0, a0 + 1.4, 1.6 * M, false));
    } else {
      let ry = r * (0.4 + 0.6 * R(f, 160 + i));
      let e = rot2(PX - vec2f(x, y), -R(f, 170 + i) * TAU) / vec2f(r, ry);
      put(c * cover((1.0 - length(e)) * ry));
    }
  }
  grain(t, 0.22);
}

// 5×7 点阵字：0–9、冒号、R、E、C
fn glyph_row(g: u32, row: u32) -> u32 {
  var t = array<u32, 98>(
    14u, 17u, 19u, 21u, 25u, 17u, 14u,  4u, 12u, 4u, 4u, 4u, 4u, 14u,  14u, 17u, 1u, 2u, 4u, 8u, 31u,
    31u, 2u, 4u, 2u, 1u, 17u, 14u,  2u, 6u, 10u, 18u, 31u, 2u, 2u,  31u, 16u, 30u, 1u, 1u, 17u, 14u,
    6u, 8u, 16u, 30u, 17u, 17u, 14u,  31u, 1u, 2u, 4u, 8u, 8u, 8u,  14u, 17u, 17u, 14u, 17u, 17u, 14u,
    14u, 17u, 17u, 15u, 1u, 2u, 12u,  0u, 12u, 12u, 0u, 12u, 12u, 0u,  30u, 17u, 17u, 30u, 20u, 18u, 17u,
    31u, 16u, 16u, 30u, 16u, 16u, 31u,  14u, 17u, 16u, 16u, 16u, 17u, 14u);
  return t[g * 7u + row];
}
// 在 (x0, 中线 yc) 起写一个字，字高 h（7 格）
fn glyph(g: u32, x0: f32, yc: f32, h: f32) -> f32 {
  let cell = h / 7.0;
  let q = (PX - vec2f(x0, yc - h * 0.5)) / cell;
  if (q.x < -0.3 || q.y < -0.3 || q.x > 5.3 || q.y > 7.3) { return 0.0; }
  var best = 0.0;
  // 粗一点（600 字重）：每个点画成稍大的方块
  for (var dy = -1; dy <= 1; dy++) {
    for (var dx = -1; dx <= 1; dx++) {
      let cx = i32(floor(q.x)) + dx; let cy = i32(floor(q.y)) + dy;
      if (cx < 0 || cy < 0 || cx > 4 || cy > 6) { continue; }
      if (((glyph_row(g, u32(cy)) >> u32(4 - cx)) & 1u) == 0u) { continue; }
      let d = max(abs(q.x - f32(cx) - 0.5), abs(q.y - f32(cy) - 0.5));
      best = max(best, cover((0.62 - d) * cell));
    }
  }
  return best;
}

fn fx_camcorder(t: f32) {
  let gap = max(2.0, 3.0 * M);
  if (fmod(PX.y, gap * 2.0) < gap) { put(col(vec3f(0.0), 0.09)); }
  vignette(0.4, vec3f(0.0), 0.5);
  let m = 62.0 * M; let L = 92.0 * M; let f = i32(floor(t * 25.0 + 1e-6));
  let white = col(vec3f(255.0), 0.92);
  var corner = 0.0;
  var cxs = array<vec4f, 4>(vec4f(m, m, 1.0, 1.0), vec4f(W - m, m, -1.0, 1.0), vec4f(m, H - m, 1.0, -1.0), vec4f(W - m, H - m, -1.0, -1.0));
  for (var i = 0; i < 4; i++) {
    let c = cxs[i];
    corner = max(corner, line_butt(vec2f(c.x + c.z * L, c.y), vec2f(c.x - c.z * 2.5 * M, c.y), 5.0 * M));
    corner = max(corner, line_butt(vec2f(c.x, c.y - c.w * 2.5 * M), vec2f(c.x, c.y + c.w * L), 5.0 * M));
  }
  let ctr = vec2f(W, H) / 2.0;
  corner = max(corner, line_butt(ctr - vec2f(22.0 * M, 0.0), ctr + vec2f(22.0 * M, 0.0), 3.0 * M));
  corner = max(corner, line_butt(ctr - vec2f(0.0, 22.0 * M), ctr + vec2f(0.0, 22.0 * M), 3.0 * M));
  put(white * corner);
  // 字：40px 等宽，字高约 29px，每字 24px
  let h = 29.0 * M; let adv = 24.0 * M; let yc = m + 64.0 * M;
  var txt = 0.0;
  txt = max(txt, glyph(11u, m + 72.0 * M, yc, h));
  txt = max(txt, glyph(12u, m + 72.0 * M + adv, yc, h));
  txt = max(txt, glyph(13u, m + 72.0 * M + adv * 2.0, yc, h));
  let s = f / 25;
  var tc = array<u32, 8>(u32(s / 60 / 10 % 10), u32(s / 60 % 10), 10u, u32(s % 60 / 10), u32(s % 10), 10u, u32(f % 25 / 10), u32(f % 25 % 10));
  let x0 = W - m - 32.0 * M - adv * 8.0;
  for (var i = 0; i < 8; i++) { txt = max(txt, glyph(tc[i], x0 + adv * f32(i) + 2.0 * M, yc, h)); }
  put(col(vec3f(255.0), txt));
  if (i32(floor(t * 1.6)) % 2 == 0) { put(col(vec3f(255.0, 59.0, 48.0), disc(vec2f(m + 46.0 * M, m + 63.0 * M), 14.0 * M))); }
  // 电池
  let bx = W - m - 104.0 * M; let by = H - m - 84.0 * M; let bw = 66.0 * M; let bh = 34.0 * M; let lw = 3.5 * M;
  let outer = rect(bx - lw / 2.0, by - lw / 2.0, bw + lw, bh + lw); let inner = rect(bx + lw / 2.0, by + lw / 2.0, bw - lw, bh - lw);
  put(white * max(outer - inner, 0.0));
  var fill = rect(W - m - 38.0 * M, H - m - 76.0 * M, 6.0 * M, 18.0 * M);
  for (var i = 0; i < 3; i++) { fill = max(fill, rect(W - m - (98.0 - f32(i) * 19.0) * M, H - m - 78.0 * M, 14.0 * M, 22.0 * M)); }
  put(vec4f(fill));
  let y = (fmod(t * 0.31, 1.4) - 0.2) * H;
  put(grad3(lin_t(0.0, (y - 0.03 * H) / H, 0.0, (y + 0.03 * H) / H), 0.0, vec4f(0.0), 0.5, col(vec3f(255.0), 0.12), 1.0, vec4f(0.0)));
  grain(t, 0.16);
}

fn fx_bars(t: f32) {
  var to = 0.13;
  if (W > H) { to = max(0.05, (1.0 - (W / 2.39) / H) / 2.0); }
  let k = to * H * (1.0 - pow(1.0 - clamp(t / 0.9, 0.0, 1.0), 3.0));
  put(vec4f(0.0, 0.0, 0.0, max(cover(k - PX.y), cover(PX.y - (H - k)))));
}

/* ── 动感 ── */
fn fx_focus(t: f32) {
  let f = i32(floor(t * 12.0 + 1e-6)); let RR = length(vec2f(W, H));
  let c = vec2f(W, H) / 2.0;
  let q = PX - c;
  let pa = atan2(q.y, q.x);
  for (var i = 0; i < 110; i++) {
    let a = (f32(i) + R(i, f) * 0.9) / 110.0 * TAU;
    var da = abs(pa - a); da = min(da, TAU - da);
    if (da > 0.12) { continue; }
    let w = mix(0.003, 0.017, R(i, f + 3)); let inner = mix(0.31, 0.46, R(i, f + 7));
    let e = vec2f(cos(a) * W * inner * 1.12, sin(a) * H * inner * 1.12) + c;
    let cvv = tri(e, c + vec2f(cos(a - w), sin(a - w)) * RR, c + vec2f(cos(a + w), sin(a + w)) * RR);
    if (cvv <= 0.0) { continue; }
    if (R(i, f + 11) < 0.7) { put(col(vec3f(255.0), 0.9 * cvv)); } else { put(col(vec3f(10.0, 10.0, 12.0), 0.75 * cvv)); }
  }
}

fn round_rect_sd(p: vec2f, half: vec2f, r: f32) -> f32 {
  let q = abs(p) - half + vec2f(r);
  return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn fx_neon(t: f32) {
  let m = 44.0 * M; let w = W - m * 2.0; let h = H - m * 2.0; let r = 46.0 * M; let per = 2.0 * (w + h);
  addm = true;
  let c = vec2f(W, H) / 2.0;
  let d = abs(round_rect_sd(PX - c, vec2f(w, h) / 2.0, r));
  // 锥形渐变，从 t×1.6 弧度起顺时针
  let q = PX - c;
  let uu = fract((atan2(q.y, q.x) - t * 1.6) / TAU);
  let gc = grad4(uu, 0.0, vec4f(1.0, 61.0 / 255.0, 139.0 / 255.0, 1.0), 0.25, vec4f(1.0, 157.0 / 255.0, 61.0 / 255.0, 1.0), 0.5, vec4f(53.0 / 255.0, 224.0 / 255.0, 1.0, 1.0), 0.75, vec4f(143.0 / 255.0, 91.0 / 255.0, 1.0, 1.0));
  let gcol = select(gc, mix(vec4f(143.0 / 255.0, 91.0 / 255.0, 1.0, 1.0), vec4f(1.0, 61.0 / 255.0, 139.0 / 255.0, 1.0), (uu - 0.75) / 0.25), uu > 0.75);
  let pulse = 0.88 + 0.12 * sin(t * 5.0);
  var lws = array<vec3f, 3>(vec3f(46.0, 0.35, 30.0), vec3f(20.0, 0.6, 10.0), vec3f(7.0, 1.0, 0.0));
  for (var i = 0; i < 3; i++) {
    let hw = lws[i].x * M * 0.5; let b = lws[i].z * M;
    var cvv = cover(hw - d);
    if (b > 0.0) { cvv = phi((hw - d) / b) - phi((-hw - d) / b); }
    put(gcol * (lws[i].y * pulse * cvv));
  }
  // 白色一段顺着边跑（虚线：0.06 圈亮、0.44 圈空）
  if (d < 6.0 * M) {
    let lo = vec2f(m + r, m + r); let hi = vec2f(m + w - r, m + h - r);
    let cl = clamp(PX, lo, hi); let dl = PX - cl;
    let E = w - 2.0 * r; let F = h - 2.0 * r; let Q = PI * r / 2.0;
    var s = 0.0;
    if (dl.x == 0.0 && dl.y < 0.0) { s = cl.x - lo.x; }
    else if (dl.x > 0.0 && dl.y < 0.0) { s = E + (atan2(dl.y, dl.x) + PI / 2.0) * r; }
    else if (dl.y == 0.0 && dl.x > 0.0) { s = E + Q + (cl.y - lo.y); }
    else if (dl.x > 0.0 && dl.y > 0.0) { s = E + Q + F + atan2(dl.y, dl.x) * r; }
    else if (dl.x == 0.0 && dl.y > 0.0) { s = E + 2.0 * Q + F + (hi.x - cl.x); }
    else if (dl.x < 0.0 && dl.y > 0.0) { s = 2.0 * E + 2.0 * Q + F + (atan2(dl.y, dl.x) - PI / 2.0) * r; }
    else if (dl.x < 0.0 && dl.y == 0.0) { s = 2.0 * E + 3.0 * Q + F + (hi.y - cl.y); }
    else { s = 2.0 * E + 3.0 * Q + 2.0 * F + (atan2(dl.y, dl.x) + PI) * r; }
    let period = per * 0.5; let dash = per * 0.06;
    let ph = fmod(s - t * per * 0.22, period);
    let along = select(min(ph - dash, period - ph), 0.0, ph <= dash);
    let dd = length(vec2f(along, d));
    put(col(vec3f(255.0), 0.95 * cover(4.5 * M - dd)));
  }
}

fn fx_strobe(t: f32) {
  let b = floor(t / 0.5 + 1e-6); let k = exp(-(t - b * 0.5) * 7.0);
  var tones = array<vec3f, 4>(vec3f(255.0, 60.0, 120.0), vec3f(60.0, 160.0, 255.0), vec3f(255.0, 190.0, 60.0), vec3f(150.0, 90.0, 255.0));
  var cs = array<vec2f, 4>(vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0), vec2f(0.0, 1.0));
  addm = true;
  let bi = i32(b);
  for (var i = 0; i < 4; i++) { glow(cs[i].x * W, cs[i].y * H, length(vec2f(W, H)) * 0.62, tones[(i + bi) % 4], k * 0.85); }
  put(col(vec3f(255.0), k * 0.16));
}

/* ── 风格的上层（现版 fx.html 的 look-…） ── */
fn scan(gap: f32, a: f32, rgb: vec3f) { if (fmod(PX.y, gap * 2.0) < gap) { put(col(rgb, a)); } }

fn look_overlay(k: u32, t: f32) {
  let big = max(W, H);
  switch k {
    case 30u: {
      vignette(0.62, vec3f(0.0, 6.0, 14.0), 0.4);
      let c = col(vec3f(0.0, 10.0, 20.0), 0.28); let c2 = col(vec3f(0.0, 10.0, 20.0), 0.36);
      put(grad4(lin_t(0.0, 0.0, 0.0, 1.0), 0.0, c, 0.22, vec4f(0.0), 0.78, vec4f(0.0), 1.0, c2));
      grain(t, 0.07);
    }
    case 31u: {
      glow((0.12 + 0.02 * sin(t * 0.4)) * W, -0.02 * H, big * 0.85, vec3f(255.0, 186.0, 96.0), 0.36 + 0.03 * sin(t * 0.9));
      glow(1.02 * W, H, big * 0.6, vec3f(255.0, 120.0, 70.0), 0.16);
      vignette(0.22, vec3f(60.0, 24.0, 0.0), 0.55);
    }
    case 32u: { vignette(0.55, vec3f(0.0), 0.45); }
    case 33u: {
      put(grad3(lin_t(0.0, 0.0, 0.35, 1.0), 0.0, col(vec3f(255.0), 0.2), 0.38, col(vec3f(238.0, 250.0, 255.0), 0.07), 1.0, col(vec3f(205.0, 240.0, 238.0), 0.1)));
      glow(0.9 * W, -0.05 * H, big * 0.7, vec3f(255.0, 253.0, 240.0), 0.24 + 0.02 * sin(t * 0.7));
    }
    case 34u: {
      vignette(0.6, vec3f(30.0, 14.0, 2.0), 0.36);
      glow((-0.05 + 0.03 * sin(t * 0.5)) * W, (0.4 + 0.2 * sin(t * 0.31)) * H, big * 0.42, vec3f(255.0, 110.0, 40.0), 0.2 + 0.07 * sin(t * 0.8));
      grain(t, 0.13);
    }
    case 35u: { vignette(0.66, vec3f(0.0), 0.38); grain(t, 0.15); }
    case 36u: {
      put(grad3(lin_t(0.0, 0.0, 1.0, 0.35), 0.0, col(vec3f(255.0, 0.0, 140.0), 0.26), 0.42, col(vec3f(120.0, 0.0, 255.0), 0.04), 1.0, col(vec3f(0.0, 220.0, 255.0), 0.24)));
      vignette(0.6, vec3f(10.0, 0.0, 30.0), 0.4);
      scan(max(3.0, round(4.0 * M)), 0.1, vec3f(0.0, 0.0, 20.0));
      let y = (fmod(t * 0.16, 1.3) - 0.15) * H;
      put(grad3(lin_t(0.0, (y - 0.08 * H) / H, 0.0, (y + 0.08 * H) / H), 0.0, vec4f(0.0), 0.5, col(vec3f(0.0, 240.0, 255.0), 0.07), 1.0, vec4f(0.0)));
    }
    default: {}
  }
}

/* ── 剪映常用：会扭画面的 ── */
fn distort(k: u32, t: f32, amt: f32) -> vec4f {
  let uv = PX / u.size;
  switch k {
    case 50u: { // 故障：横条错位 + 红蓝分开，一阵一阵的
      let f = i32(floor(t * 12.0));
      let burst = select(0.25, 1.0, R(f, 1) < 0.45) * amt;
      let band = i32(floor(PX.y / (H / 24.0)));
      var sh = 0.0;
      if (R(band, f + 2) < 0.3 * burst) { sh = (R(band, f + 3) - 0.5) * 0.12 * burst; }
      let sp = 0.012 * burst;
      let r = src(uv + vec2f(sh + sp, 0.0)); let g = src(uv + vec2f(sh, 0.0)); let b = src(uv + vec2f(sh - sp, 0.0));
      return vec4f(r.r, g.g, b.b, max(max(r.a, g.a), b.a));
    }
    case 51u: { // RGB 分离：红往左上、蓝往右下，慢慢呼吸
      let sp = (0.006 + 0.006 * sin(t * 2.0)) * amt * 1.6;
      let r = src(uv + vec2f(-sp, -sp * 0.4)); let g = src(uv); let b = src(uv + vec2f(sp, sp * 0.4));
      return vec4f(r.r, g.g, b.b, max(max(r.a, g.a), b.a));
    }
    case 52u: { // 抖动：每秒 15 下随机挪，放大一点免得露边
      let f = i32(floor(t * 15.0));
      let off = (vec2f(R(f, 1), R(f, 2)) - 0.5) * 0.03 * amt;
      let z = 1.0 + 0.04 * amt;
      return src((uv - 0.5) / z + 0.5 + off);
    }
    case 53u: { // 缩放脉冲：半秒一下，猛放大再落回去
      let ph = fract(t / 0.5);
      let z = 1.0 + 0.08 * amt * exp(-ph * 6.0);
      return src((uv - 0.5) / z + 0.5);
    }
    default: { // 54 暗角呼吸
      let base = src(uv);
      cv = vec4f(0.0);
      vignette((0.55 + 0.3 * sin(t * TAU / 2.0)) * amt, vec3f(0.0), 0.3);
      return over(base, cv);
    }
  }
}

@fragment fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
  setup(pos);
  let t = u.t; let k = u.kind; let amt = u.params[0].x;
  if (k >= 50u) { return distort(k, t, amt); }
  let base = src(PX / u.size);
  switch k {
    case 1u: { fx_bokeh(t); }
    case 2u: { fx_gold(t); }
    case 3u: { fx_stars(t); }
    case 4u: { fx_fireflies(t); }
    case 5u: { fx_leak(t); }
    case 6u: { fx_rays(t); }
    case 7u: { fx_bubbles(t); }
    case 8u: { fx_snow(t); }
    case 9u: { fx_rain(t); }
    case 10u: { fx_petals(t); }
    case 11u: { fx_confetti(t); }
    case 12u: { fx_fireworks(t); }
    case 13u: { fx_hearts(t); }
    case 14u: { grain(t, 0.4); }
    case 15u: { fx_oldfilm(t); }
    case 16u: { fx_camcorder(t); }
    case 17u: { fx_bars(t); }
    case 18u: { vignette(0.9, vec3f(0.0), 0.34); }
    case 19u: { fx_focus(t); }
    case 20u: { fx_neon(t); }
    case 21u: { fx_strobe(t); }
    default: { look_overlay(k, t); }
  }
  return over(base, cv * amt);
}
