// 公用：参数、全屏三角、固定随机数、画布式的叠加。
// 纹理约定：RGBA8，预乘，数值是 sRGB 编码；颜色运算在 sRGB 上做（跟 CSS/画布一样）。

struct U {
  size: vec2f, t: f32, p: f32,
  kind: u32, sub: u32, seed: u32, flags: u32,
  params: array<vec4f, 2>,
  la: array<vec4f, 4>,
  lb: array<vec4f, 4>,
  grade: array<vec4f, 17>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var tex_a: texture_2d<f32>;
@group(0) @binding(2) var tex_b: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

const TAU: f32 = 6.2831853;
const PI: f32 = 3.14159265;

struct VOut { @builtin(position) pos: vec4f };

@vertex fn vs(@builtin(vertex_index) i: u32) -> VOut {
  var o: VOut;
  o.pos = vec4f(select(-1.0, 3.0, i == 1u), select(-1.0, 3.0, i == 2u), 0.0, 1.0);
  return o;
}

// 当前像素（左上为原点）、画面宽高、短边 1080 的比例
var<private> PX: vec2f;
var<private> W: f32;
var<private> H: f32;
var<private> M: f32;
// 画布：预乘的颜色，add = 'lighter'，否则 'source-over'
var<private> cv: vec4f;
var<private> addm: bool;

fn setup(pos: vec4f) {
  PX = pos.xy; W = u.size.x; H = u.size.y; M = min(W, H) / 1080.0;
  cv = vec4f(0.0); addm = false;
}

// 现版 fx.html 的 rnd（多一步搅拌）
fn rnd_fx(a: i32, b0: i32) -> f32 {
  let b = b0 + i32(u.seed) * 1009;
  var x: u32 = ((bitcast<u32>(a + 1) ^ 0x9e3779b9u) * 0x85ebca6bu) ^ (bitcast<u32>(b + 7) * 0xc2b2ae35u);
  x = x ^ (x >> 13u); x = x * 0x5bd1e995u; x = x ^ (x >> 15u); x = x * 0x27d4eb2fu; x = x ^ (x >> 13u);
  return min(f32(x) / 4294967296.0, 0.99999994);
}
fn R(a: i32, b: i32) -> f32 { return rnd_fx(a, b); }
// 现版 cut.html 的 rnd
fn RC(a: i32, b0: i32) -> f32 {
  let b = b0 + i32(u.seed) * 1009;
  var x: u32 = ((bitcast<u32>(a + 1) ^ 0x9e3779b9u) * 0x85ebca6bu) ^ (bitcast<u32>(b + 7) * 0xc2b2ae35u);
  x = x ^ (x >> 13u); x = x * 0x5bd1e995u; x = x ^ (x >> 15u);
  return min(f32(x) / 4294967296.0, 0.99999994);
}

fn fmod(x: f32, m: f32) -> f32 { return x - floor(x / m) * m; }
fn ease3(x: f32) -> f32 { if (x < 0.5) { return 4.0 * x * x * x; } let k = -2.0 * x + 2.0; return 1.0 - k * k * k / 2.0; }
fn rot2(v: vec2f, a: f32) -> vec2f { let c = cos(a); let s = sin(a); return vec2f(c * v.x - s * v.y, s * v.x + c * v.y); }

// 颜色：rgb 0–255、不透明度 → 预乘
fn col(rgb: vec3f, a: f32) -> vec4f { let k = clamp(a, 0.0, 1.0); return vec4f(rgb / 255.0 * k, k); }
fn put(s: vec4f) {
  if (addm) { cv = min(cv + s, vec4f(1.0)); } else { cv = s + cv * (1.0 - s.a); }
}
fn over(dst: vec4f, src: vec4f) -> vec4f { return src + dst * (1.0 - src.a); }

// 覆盖率：d 是“离边还有几像素”（里面为正）
fn cover(d: f32) -> f32 { return clamp(d + 0.5, 0.0, 1.0); }
fn disc(c: vec2f, r: f32) -> f32 { return cover(r - distance(PX, c)); }
fn seg_dist(p: vec2f, a: vec2f, b: vec2f) -> f32 {
  let pa = p - a; let ba = b - a;
  let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
  return length(pa - ba * h);
}
// 圆头线段
fn line_round(a: vec2f, b: vec2f, w: f32) -> f32 { return cover(w * 0.5 - seg_dist(PX, a, b)); }
// 平头线段
fn line_butt(a: vec2f, b: vec2f, w: f32) -> f32 {
  let ba = b - a; let l = length(ba); if (l < 1e-4) { return 0.0; }
  let d = ba / l; let q = PX - a;
  let along = dot(q, d); let side = abs(d.x * q.y - d.y * q.x);
  return cover(min(w * 0.5 - side, min(along, l - along)));
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> f32 {
  return cover(min(min(PX.x - x, x + w - PX.x), min(PX.y - y, y + h - PX.y)));
}
// 点在三角形里的覆盖
fn tri(a: vec2f, b: vec2f, c: vec2f) -> f32 {
  let s = sign((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x));
  var d = 1e9;
  let e0 = b - a; let e1 = c - b; let e2 = a - c;
  d = min(d, s * (e0.x * (PX.y - a.y) - e0.y * (PX.x - a.x)) / max(length(e0), 1e-5));
  d = min(d, s * (e1.x * (PX.y - b.y) - e1.y * (PX.x - b.x)) / max(length(e1), 1e-5));
  d = min(d, s * (e2.x * (PX.y - c.y) - e2.y * (PX.x - c.x)) / max(length(e2), 1e-5));
  return cover(d);
}
// 高斯模糊过的台阶：x 个 σ
fn phi(x: f32) -> f32 { return 1.0 / (1.0 + exp(-1.702 * x)); }

// 画布式渐变：几个停点（预乘颜色）之间直线插
fn grad2(t: f32, o0: f32, c0: vec4f, o1: f32, c1: vec4f) -> vec4f {
  return mix(c0, c1, clamp((t - o0) / max(o1 - o0, 1e-6), 0.0, 1.0));
}
fn grad3(t: f32, o0: f32, c0: vec4f, o1: f32, c1: vec4f, o2: f32, c2: vec4f) -> vec4f {
  if (t <= o1) { return grad2(t, o0, c0, o1, c1); }
  return grad2(t, o1, c1, o2, c2);
}
fn grad4(t: f32, o0: f32, c0: vec4f, o1: f32, c1: vec4f, o2: f32, c2: vec4f, o3: f32, c3: vec4f) -> vec4f {
  if (t <= o1) { return grad2(t, o0, c0, o1, c1); }
  if (t <= o2) { return grad2(t, o1, c1, o2, c2); }
  return grad2(t, o2, c2, o3, c3);
}
// 线性渐变的位置（x0,y0 → x1,y1，按画面比例）
fn lin_t(x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
  let a = vec2f(x0 * W, y0 * H); let d = vec2f(x1 * W, y1 * H) - a;
  return dot(PX - a, d) / max(dot(d, d), 1e-6);
}
// 现版 glow：中心亮、往外按 (1-u)^2.2 变淡
fn glow(x: f32, y: f32, r: f32, rgb: vec3f, a: f32) {
  let d = distance(PX, vec2f(x, y)) / max(r, 1e-3);
  if (d >= 1.0) { return; }
  put(col(rgb, a * pow(1.0 - d, 2.2)));
}
// 现版 vignette：从 from 处开始往外按 u² 变暗
fn vignette(a: f32, rgb: vec3f, from0: f32) {
  let r = length(vec2f(W, H)) / 2.0;
  let d = distance(PX, vec2f(W, H) / 2.0);
  let k = clamp((d - r * from0) / (r - r * from0), 0.0, 1.0);
  put(col(rgb, a * k * k));
}

// 取样时坐标夹在画面里（边上那一圈往外延伸）：模糊、错位这类只是“借邻居的颜色”，不能把四边借成透明压暗
fn tap_edge(which: u32, uv: vec2f) -> vec4f {
  let c = clamp(uv, vec2f(0.0), vec2f(1.0));
  if (which == 0u) { return textureSampleLevel(tex_a, samp, c, 0.0); }
  return textureSampleLevel(tex_b, samp, c, 0.0);
}
// 画面外是透明（层缩小、挪开、翻页露出来的地方）
fn tap(which: u32, uv: vec2f) -> vec4f {
  if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { return vec4f(0.0); }
  if (which == 0u) { return textureSampleLevel(tex_a, samp, uv, 0.0); }
  return textureSampleLevel(tex_b, samp, uv, 0.0);
}
