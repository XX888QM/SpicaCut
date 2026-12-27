// 转场和片段动画：两层画面各自带动作（la、lb），后一层盖在上面；再按 sub 盖一层画出来的图形。

fn lst(which: u32, k: u32) -> vec4f { if (which == 0u) { return u.la[k]; } return u.lb[k]; }

// 模糊取样：金角螺旋 48 点按高斯加权。r 是 σ（uv 单位）。
// 中心点在画面外就是透明（层的边）；邻居点夹在画面里取，铺满的画面糊了四边也不发暗。
// shortcut: 单遍螺旋取样，σ 很大时有一点颗粒；要更干净就在合成器里做两遍分离高斯。
fn blur_tap(which: u32, uv: vec2f, r: vec2f) -> vec4f {
  if (max(r.x * u.size.x, r.y * u.size.y) < 0.4 || any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { return tap(which, uv); }
  var acc = vec4f(0.0); var wsum = 0.0;
  for (var i = 0; i < 48; i++) {
    let rr = sqrt((f32(i) + 0.5) / 48.0) * 2.4;
    let a = f32(i) * 2.39996323;
    let w = exp(-0.5 * rr * rr);
    acc += tap_edge(which, uv + vec2f(cos(a), sin(a)) * rr * r) * w;
    wsum += w;
  }
  return acc / wsum;
}

// 五角星（尖朝上，内外半径比 0.46）的有向距离，外半径 r
fn star_sd(p0: vec2f, r: f32) -> f32 {
  // 折到一个尖的那一角里，再算到两条边的距离
  var p = vec2f(p0.x, -p0.y);
  let an = PI / 5.0;
  var a = atan2(p.x, p.y);
  a = fmod(a + an, 2.0 * an) - an;
  let q = length(p) * vec2f(sin(abs(a)), cos(a));
  let tip = vec2f(0.0, r);
  let inner = 0.46 * r * vec2f(sin(an), cos(an));
  let e = inner - tip;
  let h = clamp(dot(q - tip, e) / dot(e, e), 0.0, 1.0);
  let d = length(q - tip - e * h);
  let s = e.x * (q.y - tip.y) - e.y * (q.x - tip.x);
  return select(-d, d, s < 0.0); // 里面为正
}

// 裁形：lp 是层里的像素位置，返回覆盖率
fn clip_mask(lp: vec2f, shape: f32, k: f32) -> f32 {
  let s = u32(shape + 0.5);
  if (s == 0u) { return 1.0; }
  if (k <= 0.0) { return 0.0; }
  let f = lp / u.size;
  let c = u.size * 0.5;
  switch s {
    case 1u: { // 圆：CSS 百分比半径 = k × 对角线/√2
      let r = k * length(u.size) / 1.41421356;
      return cover(r - distance(lp, c));
    }
    case 2u: { // 菱形：|x|+|y| ≤ 1.05k（各按宽高的比例）
      let n = abs(f - 0.5);
      return cover((1.05 * k - n.x - n.y) * min(W, H));
    }
    case 3u: { // 五角星：外半径 k×画面高
      return cover(star_sd(lp - c, k * max(H, length(c) / (2.6 * 0.46))));
    }
    case 4u: { // 斜着划开：x ≤ 1.45k − 0.45y
      let g = length(vec2f(1.0 / W, 0.45 / H));
      return cover((1.45 * k - 0.45 * f.y - f.x) / g);
    }
    case 5u: { // 百叶窗：8 条竖条
      let sx = fract(f.x * 8.0);
      return cover((1.02 * k - sx) * W / 8.0);
    }
    case 6u: { // 表针扫过 k 圈（从 12 点顺时针，按现版的 160%/110% 比例）
      if (k >= 0.999) { return 1.0; }
      if (k <= 0.001) { return 0.0; }
      let q = (f - 0.5) * 100.0;
      var a = atan2(q.x / 160.0, -q.y / 110.0);
      if (a < 0.0) { a += TAU; }
      let r = length(lp - c);
      return cover(min(a, k * TAU - a) * r);
    }
    case 7u: { // 从中间往左右拉开
      return cover((0.5 * k - abs(f.x - 0.5)) * W);
    }
    case 8u: { // 从左往右擦，软边
      let soft = 0.12;
      return clamp((k * (1.0 + soft) - f.x) / soft, 0.0, 1.0);
    }
    default: { return 1.0; }
  }
}

// 一层画面在当前像素的颜色（预乘）
fn layer(which: u32) -> vec4f {
  let s0 = lst(which, 0u); let s1 = lst(which, 1u); let s2 = lst(which, 2u);
  if (s2.w < 0.5 || s1.y <= 0.0) { return vec4f(0.0); }
  let c = u.size * 0.5;
  var q = PX - c - vec2f(s0.x * W, s0.y * H);
  q = rot2(q, -s0.w);
  q = q / max(s0.z, 1e-4);
  if (abs(s1.x) > 1e-4) { // 透视翻转（perspective 1.39 倍宽）
    let d = 1.39 * W; let th = s1.x;
    let den = d * cos(th) - q.x * sin(th);
    if (den <= 1e-3) { return vec4f(0.0); }
    let x = q.x * d / den;
    q = vec2f(x, q.y * (d + x * sin(th)) / d);
  }
  let lp = q + c;
  let m = clip_mask(lp, s2.y, s2.z);
  if (m <= 0.0) { return vec4f(0.0); }
  var o = blur_tap(which, lp / u.size, vec2f(s1.z) / u.size);
  // 亮度、饱和度（CSS brightness / saturate）
  // CSS 滤镜每一步都夹在 0–1（预乘：夹到 alpha）
  var rgb = min(o.rgb * s1.w, vec3f(o.a));
  let sv = s2.x;
  if (abs(sv - 1.0) > 1e-4) {
    let m0 = vec3f(0.213 + 0.787 * sv, 0.715 - 0.715 * sv, 0.072 - 0.072 * sv);
    let m1 = vec3f(0.213 - 0.213 * sv, 0.715 + 0.285 * sv, 0.072 - 0.072 * sv);
    let m2 = vec3f(0.213 - 0.213 * sv, 0.715 - 0.715 * sv, 0.072 + 0.928 * sv);
    rgb = vec3f(dot(m0, rgb), dot(m1, rgb), dot(m2, rgb));
  }
  o = vec4f(clamp(rgb, vec3f(0.0), vec3f(o.a)), o.a);
  return o * m * s1.y;
}

/* ── 盖在中间的那层（现版 shelf/cut.html），p 是转场进度 ── */

fn page_flare(p: f32) {
  let k = sin(p * PI); let RR = length(vec2f(W, H));
  addm = true;
  var x0 = array<f32, 3>(-0.3, -0.5, -0.1);
  var x1 = array<f32, 3>(1.1, 0.9, 1.4);
  var ys = array<f32, 3>(0.3, 0.75, 0.5);
  var rs = array<f32, 3>(0.8, 0.7, 0.6);
  var cs = array<vec3f, 3>(vec3f(255.0, 110.0, 40.0), vec3f(255.0, 70.0, 90.0), vec3f(255.0, 210.0, 120.0));
  var al = array<f32, 3>(1.0, 0.9, 1.0);
  for (var i = 0; i < 3; i++) {
    let x = mix(x0[i], x1[i], p) * W;
    let d = distance(PX, vec2f(x, ys[i] * H)) / (rs[i] * RR);
    if (d < 1.0) { put(col(cs[i], al[i] * k * (1.0 - d) * (1.0 - d))); }
  }
  addm = false;
  put(col(vec3f(255.0, 247.0, 232.0), clamp((k - 0.72) / 0.22, 0.0, 1.0)));
}

// 点在四边形里（偶奇规则）
fn in_quad(p: vec2f, a: vec2f, b: vec2f, c: vec2f, d: vec2f) -> bool {
  var v = array<vec2f, 4>(a, b, c, d);
  var inside = false;
  for (var i = 0; i < 4; i++) {
    let p1 = v[i]; let p2 = v[(i + 3) % 4];
    if ((p1.y > p.y) != (p2.y > p.y)) {
      let x = (p2.x - p1.x) * (p.y - p1.y) / (p2.y - p1.y) + p1.x;
      if (p.x < x) { inside = !inside; }
    }
  }
  return inside;
}

fn page_iris(p: f32) {
  var k = 0.0;
  if (p < 0.5) { k = ease3(p * 2.0); } else { k = ease3(2.0 - p * 2.0); }
  let RR = length(vec2f(W, H)) / 2.0; let r = RR * 1.02 * (1.0 - k * 1.02); let far = RR * 3.0; let spin = k * 0.75;
  let q = PX - vec2f(W, H) / 2.0;
  for (var i = 0; i < 8; i++) {
    let a = f32(i) / 8.0 * TAU + spin; let b = a + TAU / 8.0; let t = a + PI / 2.0;
    let p0 = vec2f(cos(a), sin(a)) * r; let p1 = vec2f(cos(b), sin(b)) * r;
    let p2 = p1 + vec2f(cos(b + 0.35), sin(b + 0.35)) * far;
    let p3 = p0 + vec2f(cos(a - 0.1), sin(a - 0.1)) * far;
    if (in_quad(q, p0, p1, p2, p3)) {
      let e = vec2f(cos(t), sin(t)) * RR - p0;
      let g = clamp(dot(q - p0, e) / max(dot(e, e), 1e-6), 0.0, 1.0);
      put(vec4f(mix(vec3f(38.0, 36.0, 31.0), vec3f(11.0, 10.0, 9.0), g) / 255.0, 1.0));
    }
    let dl = min(min(seg_dist(q, p0, p1), seg_dist(q, p1, p2)), min(seg_dist(q, p2, p3), seg_dist(q, p3, p0)));
    put(col(vec3f(255.0), 0.10 * cover(M - dl)));
  }
}

fn page_mist(p: f32) {
  let k = pow(sin(p * PI), 2.6); let diag = length(vec2f(W, H));
  for (var i = 0; i < 46; i++) {
    let uu = clamp((k - RC(i, 1) * 0.35) / 0.65, 0.0, 1.0);
    if (uu <= 0.0) { continue; }
    let x = (RC(i, 2) * 1.2 - 0.1 + (p - 0.5) * mix(-0.35, 0.35, RC(i, 3))) * W;
    let y = (RC(i, 4) * 1.2 - 0.1) * H;
    let r = mix(0.25, 0.55, RC(i, 5)) * diag * (0.4 + 0.6 * uu);
    let d = distance(PX, vec2f(x, y)) / r;
    if (d >= 1.0) { continue; }
    let s = 232.0 + floor(RC(i, 6) * 23.0);
    let c0 = col(vec3f(s, s, min(255.0, s + 6.0)), 0.8 * uu);
    let c1 = col(vec3f(s, s, min(255.0, s + 6.0)), 0.36 * uu);
    put(grad3(d, 0.0, c0, 0.5, c1, 1.0, vec4f(0.0)));
  }
  put(col(vec3f(244.0, 246.0, 250.0), clamp((k - 0.86) / 0.1, 0.0, 1.0)));
}

fn page_stripes(p: f32) {
  var tones = array<vec3f, 3>(vec3f(244.0, 236.0, 220.0), vec3f(168.0, 213.0, 43.0), vec3f(31.0, 29.0, 25.0));
  let slant = 0.36 * H; let span = W + slant;
  for (var i = 0; i < 3; i++) {
    let fi = f32(i);
    let head = ease3(clamp((p - fi * 0.07) / 0.43, 0.0, 1.0));
    let tail = ease3(clamp((p - 0.55 - fi * 0.07) / 0.31, 0.0, 1.0));
    let x0 = -slant + (span + slant) * tail - select(0.0, slant, tail == 0.0);
    let x1 = -slant + (span + slant * 2.0) * head;
    if (x1 <= x0) { continue; }
    let sh = slant * (1.0 - PX.y / H);
    put(col(tones[i], cover(min(PX.x - (x0 + sh), (x1 + sh) - PX.x))));
  }
}

fn page_dots(p: f32) {
  let s = max(W, H) / 11.0; let cols = ceil(W / s) + 1.0; let rows = ceil(H / s) + 1.0; let full = s * 0.74;
  var best = 0.0;
  for (var y = 0.0; y < rows; y += 1.0) {
    for (var x = 0.0; x < cols; x += 1.0) {
      var k = 0.0;
      let off = (x / cols) * 0.6 + (y / rows) * 0.5;
      if (p < 0.5) { k = ease3(clamp(p * 2.05 * 2.1 - off, 0.0, 1.0)); } else { k = 1.0 - ease3(clamp((p - 0.5) * 2.05 * 2.1 - off, 0.0, 1.0)); }
      if (k <= 0.001) { continue; }
      let o = select(0.0, s / 2.0, fmod(y, 2.0) > 0.5);
      best = max(best, disc(vec2f((x - 0.25) * s + o, (y + 0.25) * s), full * k));
    }
  }
  if (p > 0.47 && p < 0.53) { best = 1.0; }
  put(col(vec3f(168.0, 213.0, 43.0), best));
}

fn page_tiles(p: f32) {
  let s = min(W, H) / 8.0;
  var tones = array<vec3f, 4>(vec3f(31.0, 29.0, 25.0), vec3f(38.0, 35.0, 32.0), vec3f(47.0, 43.0, 38.0), vec3f(25.0, 23.0, 20.0));
  let x = floor(PX.x / s); let y = floor(PX.y / s);
  let i = i32(y) * 97 + i32(x);
  let on = RC(i, 1) * 0.34; let off = 0.52 + RC(i, 2) * 0.34;
  var k = 0.0;
  if (p < 0.5) { k = clamp((p - on) / 0.12, 0.0, 1.0); } else { k = 1.0 - clamp((p - off) / 0.12, 0.0, 1.0); }
  if (k <= 0.0) { return; }
  var c = tones[i % 4];
  if (RC(i, 3) < 0.07) { c = vec3f(168.0, 213.0, 43.0); }
  let z = s * ease3(k) + 1.0;
  put(col(c, rect((x + 0.5) * s - z / 2.0, (y + 0.5) * s - z / 2.0, z, z)));
}

fn page_glitch(p: f32) {
  let f = i32(floor(p * 14.0)); let k = sin(p * PI);
  var cs = array<vec4f, 4>(col(vec3f(255.0, 0.0, 90.0), 0.75), col(vec3f(0.0, 240.0, 255.0), 0.75), col(vec3f(255.0), 0.85), col(vec3f(12.0, 12.0, 20.0), 0.9));
  for (var i = 0; i < 26; i++) {
    if (RC(i, f) > k) { continue; }
    let y = RC(i, f + 1) * H; let h = mix(0.01, 0.09, RC(i, f + 2)) * H; let x = (RC(i, f + 3) - 0.3) * W;
    let w = mix(0.2, 0.9, RC(i, f + 4)) * W;
    let c = rect(x, y, w, h);
    if (c > 0.0) { put(cs[i % 4] * c); }
  }
  if (p > 0.38 && p < 0.62) {
    var g = vec4f(18.0 / 255.0, 18.0 / 255.0, 26.0 / 255.0, 1.0);
    for (var i = 0; i < 900; i++) {
      let rx = RC(i, f + 5) * W; let ry = RC(i, f + 6) * H;
      if (PX.x < rx || PX.y < ry) { continue; }
      if (PX.x > rx + mix(4.0, 60.0, RC(i, f + 7)) * M || PX.y > ry + mix(3.0, 9.0, RC(i, f + 8)) * M) { continue; }
      let v = floor(RC(i, f + 9) * 235.0) / 255.0;
      g = vec4f(v, v, v, 1.0);
    }
    var bars = array<vec3f, 3>(vec3f(1.0, 0.0, 90.0 / 255.0), vec3f(0.0, 240.0 / 255.0, 1.0), vec3f(1.0, 230.0 / 255.0, 0.0));
    for (var i = 0; i < 5; i++) {
      let y = RC(i, f + 20) * H;
      if (PX.y >= y && PX.y < y + mix(6.0, 34.0, RC(i, f + 21)) * M) { g = vec4f(bars[i % 3], 1.0); }
    }
    cv = g;
  }
}

/* ── 剪映常用里我们原来没有的、要专门写的 ── */

// 翻页：前一个镜头从右下角卷起来翻走，露出后一个
fn special_curl(p: f32) -> vec4f {
  let dir = normalize(vec2f(1.0, 0.45));
  let rr = 0.09 * max(W, H);
  // 画面在卷动方向上的范围
  let ext = abs(dir.x) * W + abs(dir.y) * H;
  let x = dot(PX, dir);
  let l = mix(ext + 2.0, -PI * rr * 0.5 - rr * 4.0, p);
  let bkg = tap(1u, PX / u.size);
  let back = vec4f(0.93, 0.92, 0.9, 1.0);
  if (x < l) {
    // 平的地方；可能被翻过来的那截盖住
    let xp = 2.0 * l + PI * rr - x;
    if (xp <= ext) {
      let pp = PX + dir * (xp - x);
      let a = tap(0u, pp / u.size);
      if (a.a > 0.0) { return mix(a, back * a.a, 0.75); }
    }
    let a = tap(0u, PX / u.size);
    return a;
  }
  let d = x - l;
  if (d < rr) {
    let th = asin(d / rr);
    let xb = l + rr * (PI - th);
    if (xb <= ext) {
      let a = tap(0u, (PX + dir * (xb - x)) / u.size);
      if (a.a > 0.0) { return mix(a, back * a.a, 0.75) * (0.8 + 0.2 * cos(th)); }
    }
    let xf = l + rr * th;
    let a = tap(0u, (PX + dir * (xf - x)) / u.size);
    if (a.a > 0.0) { return vec4f(a.rgb * (0.55 + 0.45 * cos(th)), a.a); }
  }
  // 后一个镜头，卷边旁边有一道影子
  let sh = 1.0 - 0.45 * exp(-max(d - rr, 0.0) / (rr * 0.6));
  return vec4f(bkg.rgb * sh, bkg.a);
}

// 故障：横条错位 + 红蓝分开，中间换镜头
fn special_glitch(p: f32) -> vec4f {
  let k = sin(p * PI);
  let f = i32(floor(p * 24.0));
  let band = floor(PX.y / (H / 18.0));
  let r0 = RC(i32(band), f);
  var shift = 0.0;
  if (r0 < 0.55 * k) { shift = (RC(i32(band), f + 3) - 0.5) * 0.35 * k; }
  let which = select(0u, 1u, p >= 0.5 != (r0 < 0.2 * k));
  let uv = PX / u.size + vec2f(shift, 0.0);
  let sp = 0.025 * k;
  let r = tap_edge(which, uv + vec2f(sp, 0.0));
  let g = tap_edge(which, uv);
  let b = tap_edge(which, uv - vec2f(sp, 0.0));
  var o = vec4f(r.r, g.g, b.b, max(max(r.a, g.a), b.a));
  // 扫描线
  o = vec4f(o.rgb * (1.0 - 0.18 * k * step(0.5, fract(PX.y / max(2.0, 3.0 * M)))), o.a);
  return o;
}

// 光效：一道斜光扫过，正中间亮到发白，同时叠化过去
fn special_light(p: f32) -> vec4f {
  let a = tap(0u, PX / u.size); let b = tap(1u, PX / u.size);
  let m = smoothstep(0.35, 0.65, p);
  var o = mix(a, b, m);
  let k = pow(sin(p * PI), 2.0);
  let pos = mix(-0.6, 1.6, p);
  let s = (PX.x / W) * 0.8 + (PX.y / H) * 0.35;
  let beam = exp(-pow((s - pos) / 0.08, 2.0));
  let glowc = vec3f(1.0, 0.95, 0.85);
  let add = glowc * (beam * 0.75 * k + k * 0.3);
  o = vec4f(min(o.rgb + add * max(o.a, k), vec3f(1.0)), max(o.a, min(1.0, k)));
  return o;
}

@fragment fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
  setup(pos);
  let p = u.p;
  if (u.sub == 9u) { return special_curl(p); }
  if (u.sub == 10u) { return special_glitch(p); }
  if (u.sub == 11u) { return special_light(p); }
  var o = over(layer(0u), layer(1u));
  switch u.sub {
    case 1u: { cv = vec4f(u.params[0].rgb * u.params[0].a, u.params[0].a); }
    case 2u: { page_flare(p); }
    case 3u: { page_iris(p); }
    case 4u: { page_mist(p); }
    case 5u: { page_stripes(p); }
    case 6u: { page_dots(p); }
    case 7u: { page_tiles(p); }
    case 8u: { page_glitch(p); }
    default: {}
  }
  return over(o, cv);
}
