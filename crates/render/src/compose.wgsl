// 合成器着色器。约定（详见 GPU.md）：所有颜色是“非线性”（伽马编码）的 BT.709/sRGB 值、预乘 alpha，
// 跟浏览器（CSS 混合、滤镜都在伽马空间算）一致。画布是 Rgba16Float。

struct Layer {
  inv: vec4<f32>,       // 画布像素 P → 框坐标 q：q = (dot(inv.xy, P), dot(inv.zw, P)) + off.xy
  off: vec4<f32>,       // off.xy；zw = 框半宽半高（框像素）
  crop: vec4<f32>,      // 裁剪后留下的矩形（q 坐标）：min.x min.y max.x max.y
  content: vec4<f32>,   // xy = 内容半宽高（contain 时比框小）；z = 每框像素多少画布像素；w = 圆角半径（框像素）
  uvmap: vec4<f32>,     // 素材 uv = q * uvmap.xy + uvmap.zw
  misc: vec4<f32>,      // x 不透明度；y 混合模式；z 素材种类(0 RGBA 1 NV12 2 纯色)；w 色度水平偏移（uv）
  color: vec4<f32>,     // 纯色（预乘）
  yr: vec4<f32>,        // YUV → R'G'B' 矩阵的三行：r = dot(yr.xyz, yuv) + yr.w
  yg: vec4<f32>,
  yb: vec4<f32>,
  adj0: vec4<f32>,      // 曝光(档) 色温 色调 对比度
  adj1: vec4<f32>,      // 高光 阴影 饱和度 亮度
  adj2: vec4<f32>,      // 锐化 暗角 颗粒 随机种子
  adj3: vec4<f32>,      // x 有没有调节；y LUT 强度(0 = 没有 LUT)；zw 素材一个像素的 uv 大小
  lutmin: vec4<f32>,    // LUT 定义域下限；w = 边长 N
  lutscale: vec4<f32>,  // 1 / (上限 - 下限)
  mask0: vec4<f32>,     // x 形状(0 无 1 线性 2 镜面 3 圆 4 矩形 5 圆角矩形 6 多边形)；y 反转；z 羽化；w 抗锯齿宽（单位）
  mask1: vec4<f32>,     // 中心（单位）xy；cos、sin
  mask2: vec4<f32>,     // 半宽 半高（单位）；圆角；多边形点数
  mask3: vec4<f32>,     // x 每框像素多少单位（单位 = 框短边为 1）；y 素材 mip 级；z 色度 mip 级
  fx: vec4<f32>,        // 动画：x 裁形(render-fx 的 Clip 编号)；y 裁形大小 k；z 绕竖轴翻转（弧度）
  inner: vec4<f32>,     // 框坐标 → 画面坐标（防抖）：s = (dot(inner.xy, q), dot(inner.zw, q)) + inner_off.xy
  inner_off: vec4<f32>,
  key: vec4<f32>,       // 色度抠图：抠掉的颜色 rgb；w 容差（Cb Cr 距离）
  key2: vec4<f32>,      // x 过渡宽；y 去溢色；z 压哪个通道；w 开没开
  beauty: vec4<f32>,    // x 磨皮；y 美白；zw 磨皮取样间距（uv）
  fx2: vec4<f32>,       // 色相旋转 cos、sin；黑白；反相（CSS 的三个滤镜）
  stroke: vec4<f32>,    // 宽度、中心偏移（宽度倍数）、线型
  stroke_color: vec4<f32>,
  outline: vec4<f32>,   // 沿蒙版边界的描边
  outline_color: vec4<f32>,
  inset: vec4<f32>,     // 内阴影 x、y、模糊半径、扩展
  inset_color: vec4<f32>,
  fade: vec4<f32>,      // 左、上、右、下的羽化比例
  tint: vec4<f32>,      // 只取图层的透明度来画投影
  pts: array<vec4<f32>, 32>,
  radii: vec4<f32>,
};

@group(0) @binding(0) var t0: texture_2d<f32>;
@group(0) @binding(1) var t1: texture_2d<f32>;
@group(0) @binding(2) var backdrop: texture_2d<f32>;
@group(0) @binding(3) var lut: texture_3d<f32>;
@group(0) @binding(4) var samp: sampler;
@group(0) @binding(5) var<uniform> L: Layer;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
  let y = f32(i & 2u) * 2.0 - 1.0;
  return vec4<f32>(x, y, 0.0, 1.0);
}

fn sd_box(p: vec2<f32>, b: vec2<f32>) -> f32 {
  let d = abs(p) - b;
  return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0);
}
fn sd_round_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
  return sd_box(p, b - vec2<f32>(r)) - r;
}
fn sd_layer_box(p: vec2<f32>) -> f32 {
  let row = select(L.radii.xy, L.radii.wz, p.y > 0.0);
  return sd_round_box(p, L.off.zw, select(row.x, row.y, p.x > 0.0));
}
fn clipped_edge_area(a: vec2f, step: vec2f, extent: vec2f) -> f32 {
  if (step.y == 0.0) { return 0.0; }
  let y = clamp(vec2f(a.y, a.y + step.y), vec2f(0.0), vec2f(extent.y));
  if (y.x == y.y) { return 0.0; }
  let x = a.x + step.x * ((y - a.y) / step.y);
  let clipped = clamp(x, vec2f(0.0), vec2f(extent.x));
  let mean = 0.5 * (clipped.x + clipped.y);
  let width = abs(x.x - x.y);
  if (width < 1e-6) { return (y.y - y.x) * mean; }
  let full = clamp(max(x.x, x.y) - extent.x, 0.0, width);
  return (y.y - y.x) * (mean * abs(clipped.x - clipped.y) + extent.x * full) / width;
}
fn crop_coverage(lo: vec2f, hi: vec2f) -> f32 {
  let half_span = 0.5 * (abs(L.inv.xz) + abs(L.inv.yw));
  let start = max(lo, -half_span);
  let end = min(hi, half_span);
  if (any(end <= start)) { return 0.0; }
  let pixel = vec2f(length(L.inv.xy), length(L.inv.zw));
  let x = L.inv.xz / pixel;
  let y = L.inv.yw / pixel;
  let a = -start / pixel - 0.5 * (x + y);
  let size = (end - start) / pixel;
  let area = clipped_edge_area(a, x, size) + clipped_edge_area(a + x, y, size)
           - clipped_edge_area(a + y, x, size) - clipped_edge_area(a, y, size);
  return min(abs(area), 1.0);
}
// 线性过渡：边上 0.5，宽 f
fn ramp(x: f32, f: f32) -> f32 {
  return clamp(0.5 - x / f, 0.0, 1.0);
}
fn erf(x: f32) -> f32 {
  // Abramowitz–Stegun 7.1.26，误差 < 1.5e-7
  let s = sign(x);
  let a = abs(x);
  let t = 1.0 / (1.0 + 0.3275911 * a);
  let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * exp(-a * a);
  return s * y;
}
// 高斯模糊过的边（SVG feGaussianBlur，σ = 羽化/3），没羽化就按抗锯齿宽做线性过渡
fn soft(d: f32, f: f32, aa: f32) -> f32 {
  if (f <= 0.0) { return ramp(d, aa); }
  let sigma = f / 3.0;
  return 0.5 * (1.0 - erf(d / (sigma * 1.41421356)));
}
fn pt(i: u32) -> vec2<f32> {
  let v = L.pts[i >> 1u];
  if ((i & 1u) == 0u) { return v.xy; }
  return v.zw;
}
fn sd_poly(p: vec2<f32>, n: u32) -> f32 {
  var d = dot(p - pt(0u), p - pt(0u));
  var s = 1.0;
  var j = n - 1u;
  for (var i = 0u; i < n; i = i + 1u) {
    let vi = pt(i);
    let vj = pt(j);
    let e = vj - vi;
    let w = p - vi;
    let b = w - e * clamp(dot(w, e) / dot(e, e), 0.0, 1.0);
    d = min(d, dot(b, b));
    let c1 = p.y >= vi.y;
    let c2 = p.y < vj.y;
    let c3 = e.x * w.y > e.y * w.x;
    if ((c1 && c2 && c3) || (!c1 && !c2 && !c3)) { s = -s; }
    j = i;
  }
  return s * sqrt(d);
}

// 返回蒙版透明度及有符号边距（框像素，向外为正），描边不受羽化宽度影响。
fn mask_alpha(q: vec2<f32>) -> vec2<f32> {
  let shape = u32(L.mask0.x);
  if (shape == 0u) { return vec2<f32>(1.0, 0.0); }
  let aa = L.mask0.w;
  let f = L.mask0.z;
  let d = q * L.mask3.x - L.mask1.xy;
  let c = L.mask1.z;
  let s = L.mask1.w;
  let p = vec2<f32>(c * d.x + s * d.y, -s * d.x + c * d.y);
  let hw = L.mask2.x;
  let hh = L.mask2.y;
  var a = 1.0;
  var edge = 0.0;
  if (shape == 1u) {
    edge = -p.y;
    a = ramp(edge, max(f, aa));
  } else if (shape == 2u) {
    edge = abs(p.y) - hh;
    a = ramp(edge, max(min(f, 2.0 * hh), aa));
  } else if (shape == 3u) {
    let mean = (hw + hh) * 0.5;
    let radii = vec2<f32>(max(hw, 1e-6), max(hh, 1e-6));
    let rho = length(p / radii);
    edge = (rho - 1.0) * select(min(hw, hh), rho / max(length(p / (radii * radii)), 1e-6), rho > 0.0);
    a = ramp((rho - 1.0) * mean, max(min(f, 2.0 * mean), aa));
  } else if (shape == 4u) {
    edge = sd_box(p, vec2<f32>(hw, hh));
    let fe = max(min(f, 2.0 * min(hw, hh)), aa);
    a = ramp(abs(p.x) - hw, fe) * ramp(abs(p.y) - hh, fe);
  } else if (shape == 5u) {
    let r = min(L.mask2.z, min(hw, hh));
    edge = sd_round_box(p, vec2<f32>(hw, hh), r);
    a = soft(edge, min(f, 2.0 * min(hw, hh)), aa);
  } else {
    edge = sd_poly(p, u32(L.mask2.w));
    a = soft(edge, min(f, 2.0 * min(hw, hh)), aa);
  }
  if (L.mask0.y > 0.5) { a = 1.0 - a; edge = -edge; }
  return vec2<f32>(a, edge / L.mask3.x);
}

fn stroke_alpha(edge: f32, line: vec4<f32>, along: f32) -> f32 {
  let width = line.x;
  if (width <= 0.0) { return 0.0; }
  let dist = edge - line.y * width;
  var d = abs(dist) - 0.5 * width;
  if (line.z > 0.0) {
    let dotted = line.z > 1.5;
    let period = select(6.0, 2.0, dotted) * width;
    let gap = (fract(along / period + 0.5) - 0.5) * period;
    d = select(max(d, abs(gap) - 1.5 * width), length(vec2<f32>(dist, gap)) - 0.5 * width, dotted);
  }
  return clamp(0.5 - d * L.content.z, 0.0, 1.0);
}

fn paint(base: vec4<f32>, color: vec4<f32>, coverage: f32) -> vec4<f32> {
  let a = color.a * coverage;
  return vec4<f32>(color.rgb, 1.0) * a + base * (1.0 - a);
}

// 片段动画的裁形，照 render-fx 的 clip_mask，在框里算（lp 框像素，左上为原点；sz 框大小）。d 以框像素算，乘 px 换成画布像素抗锯齿
fn cover_px(d: f32) -> f32 { return clamp(d * L.content.z + 0.5, 0.0, 1.0); }
fn star_sd(p0: vec2<f32>, r: f32) -> f32 {
  let p = vec2<f32>(p0.x, -p0.y);
  let an = 3.14159265 / 5.0;
  var a = atan2(p.x, p.y);
  a = (a + an) - floor((a + an) / (2.0 * an)) * (2.0 * an) - an;
  let q = length(p) * vec2<f32>(sin(abs(a)), cos(a));
  let tip = vec2<f32>(0.0, r);
  let inner = 0.46 * r * vec2<f32>(sin(an), cos(an));
  let e = inner - tip;
  let h = clamp(dot(q - tip, e) / dot(e, e), 0.0, 1.0);
  let d = length(q - tip - e * h);
  let s = e.x * (q.y - tip.y) - e.y * (q.x - tip.x);
  return select(-d, d, s < 0.0);
}
fn clip_shape(lp: vec2<f32>, sz: vec2<f32>) -> f32 {
  let s = u32(L.fx.x + 0.5);
  if (s == 0u) { return 1.0; }
  let k = L.fx.y;
  if (k <= 0.0) { return 0.0; }
  let W = sz.x;
  let H = sz.y;
  let f = lp / sz;
  let c = sz * 0.5;
  switch s {
    case 1u: { return cover_px(k * length(sz) / 1.41421356 - distance(lp, c)); }
    case 2u: { let n = abs(f - 0.5); return cover_px((1.05 * k - n.x - n.y) * min(W, H)); }
    case 3u: { return cover_px(star_sd(lp - c, k * max(H, length(c) / (2.6 * 0.46)))); }
    case 4u: { let g = length(vec2<f32>(1.0 / W, 0.45 / H)); return cover_px((1.45 * k - 0.45 * f.y - f.x) / g); }
    case 5u: { let sx = fract(f.x * 8.0); return cover_px((1.02 * k - sx) * W / 8.0); }
    case 6u: {
      if (k >= 0.999) { return 1.0; }
      if (k <= 0.001) { return 0.0; }
      let qq = (f - 0.5) * 100.0;
      var a = atan2(qq.x / 160.0, -qq.y / 110.0);
      if (a < 0.0) { a = a + 6.2831853; }
      return cover_px(min(a, k * 6.2831853 - a) * length(lp - c));
    }
    case 7u: { return cover_px((0.5 * k - abs(f.x - 0.5)) * W); }
    case 8u: { return clamp((k * 1.12 - f.x) / 0.12, 0.0, 1.0); }
    default: { return 1.0; }
  }
}

// bias：多取几级 mip（美颜认皮肤用模糊过的颜色）
fn fetch_raw(uv: vec2<f32>, bias: f32) -> vec4<f32> {
  let kind = u32(L.misc.z);
  if (kind == 2u) { return L.color; }
  if (kind == 1u) {
    let y = textureSampleLevel(t0, samp, uv, L.mask3.y + bias).r;
    let c = textureSampleLevel(t1, samp, uv + vec2<f32>(L.misc.w, 0.0), L.mask3.z + bias).rg;
    let yuv = vec3<f32>(y, c.x, c.y);
    let rgb = vec3<f32>(dot(L.yr.xyz, yuv) + L.yr.w, dot(L.yg.xyz, yuv) + L.yg.w, dot(L.yb.xyz, yuv) + L.yb.w);
    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
  }
  return textureSampleLevel(t0, samp, uv, L.mask3.y + bias);
}

fn to_lin(c: vec3<f32>) -> vec3<f32> {
  let lo = c / 12.92;
  let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
  return select(hi, lo, c <= vec3<f32>(0.04045));
}
fn to_gam(l: vec3<f32>) -> vec3<f32> {
  let lo = l * 12.92;
  let hi = 1.055 * pow(l, vec3<f32>(1.0 / 2.4)) - 0.055;
  return select(hi, lo, l <= vec3<f32>(0.0031308));
}
const LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);

// BT.709 的 Cb、Cr（伽马值，-0.5–0.5）
fn cbcr(c: vec3<f32>) -> vec2<f32> {
  let y = dot(c, LUMA);
  return vec2<f32>((c.b - y) / 1.8556, (c.r - y) / 1.5748);
}

// 取素材（预乘），开了色度抠图就顺手抠掉：Cb Cr 离抠掉的颜色近 → 透明（同 OBS 的色度键），再压主通道的溢色
fn fetch(uv: vec2<f32>) -> vec4<f32> {
  let s = fetch_raw(uv, 0.0);
  if (L.key2.w < 0.5 || s.a <= 0.0) { return s; }
  var c = s.rgb / s.a;
  let a = pow(clamp((distance(cbcr(c), cbcr(L.key.rgb)) - L.key.w) / L.key2.x, 0.0, 1.0), 1.5);
  let i = u32(L.key2.z);
  let other = max(c[(i + 1u) % 3u], c[(i + 2u) % 3u]);
  c[i] = c[i] - L.key2.y * max(c[i] - other, 0.0);
  return vec4<f32>(c, 1.0) * (s.a * a);
}

// 像不像皮肤 0–1（不用模型，不认脸）：色相在红到橙黄之间（8°–62°，0° = +Cr），饱和度（色度/亮度）0.04–0.55，亮度 > 0.1（黑发不算）。
// 米色墙、木头这类同色相的也会算进来，靠双边模糊保住它们的边
fn skin(c: vec3<f32>) -> f32 {
  let y = dot(c, LUMA);
  let k = cbcr(c);
  let hue = degrees(atan2(-k.x, k.y));
  let sat = length(k) / max(y, 1e-3);
  return smoothstep(8.0, 16.0, hue) * (1.0 - smoothstep(50.0, 62.0, hue))
    * smoothstep(0.04, 0.08, sat) * (1.0 - smoothstep(0.4, 0.55, sat))
    * smoothstep(0.10, 0.20, y);
}

// 美颜：肤色像素上 5×5 双边模糊（颜色差大的邻居不算，边不糊）混回去，再提亮（照现版 vision-composite 的磨皮、提亮）。
// 认皮肤用多取 3 级 mip（8×8 平均）的颜色：视频压缩的 8×8 色块在肤色边界上一块算一块不算，逐像素认会花成方块
fn beauty(s: vec4<f32>, uv: vec2<f32>) -> vec4<f32> {
  let c0 = s.rgb / s.a;
  let lp = fetch_raw(uv, 3.0);
  let w0 = skin(lp.rgb / max(lp.a, 1e-6));
  if (w0 <= 0.01) { return s; }
  var c = c0;
  if (L.beauty.x > 0.0) {
    var sum = vec3<f32>(0.0);
    var wsum = 0.0;
    for (var x = -2; x <= 2; x = x + 1) {
      for (var y = -2; y <= 2; y = y + 1) {
        let n = fetch(uv + vec2<f32>(f32(x), f32(y)) * L.beauty.zw);
        let d = n.rgb / max(n.a, 1e-6) - c0;
        let w = exp(-dot(d, d) * 48.0 - f32(x * x + y * y) * 0.28);
        sum = sum + n.rgb * w;
        wsum = wsum + n.a * w;
      }
    }
    c = mix(c0, sum / max(wsum, 1e-6), min(L.beauty.x * 0.8, 0.95) * w0);
  }
  // 美白只提亮受光的皮肤：棕色头发的亮丝也是肤色色相，暗处不提，不然发丝发灰发花
  c = mix(c, 1.0 - (1.0 - c) * (1.0 - 0.25 * L.beauty.y), w0 * smoothstep(0.2, 0.5, dot(c0, LUMA)));
  return vec4<f32>(c * s.a, s.a);
}

fn hash(p: vec2<f32>, seed: f32) -> f32 {
  var h = dot(p, vec2<f32>(127.1, 311.7)) + seed * 74.7;
  return fract(sin(h) * 43758.5453);
}

// 不预乘的颜色进来：调节（曝光到饱和度）→ LUT（HSL、曲线、色轮 + .cube + 滤镜烤成的一张，现版也是先调节再这些）→ 亮度 → 色相、黑白、反相 → 暗角、颗粒
fn grade(c0: vec3<f32>, buv: vec2<f32>, P: vec2<f32>) -> vec3<f32> {
  var c = c0;
  if (L.adj3.x > 0.5) {
    var l = to_lin(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)));
    let e = L.adj0.x;
    l = l * exp2(vec3<f32>(e + 0.4 * L.adj0.y, e - 0.3 * L.adj0.z, e - 0.4 * L.adj0.y));
    if (L.adj0.w != 0.0) {
      // 以中灰 0.18 为轴，对数域里拉斜率（现版：对比度 100 = 2^0.6 倍）
      let k = exp2(0.6 * L.adj0.w);
      l = 0.18 * pow(max(l, vec3<f32>(0.0)) / 0.18, vec3<f32>(k));
    }
    if (L.adj1.x != 0.0 || L.adj1.y != 0.0) {
      let stops = log2(max(dot(l, LUMA), 1e-6) / 0.18);
      let wh = smoothstep(0.0, 3.0, stops);
      let ws = 1.0 - smoothstep(-5.0, 0.0, stops);
      l = l * exp2(L.adj1.x * wh + L.adj1.y * ws);
    }
    let y = dot(l, LUMA);
    l = vec3<f32>(y) + (l - vec3<f32>(y)) * (1.0 + L.adj1.z);
    c = to_gam(max(l, vec3<f32>(0.0)));
  }
  if (L.adj3.y > 0.0) {
    let n = L.lutmin.w;
    let u = clamp((c - L.lutmin.xyz) * L.lutscale.xyz, vec3<f32>(0.0), vec3<f32>(1.0));
    let g = textureSampleLevel(lut, samp, u * ((n - 1.0) / n) + 0.5 / n, 0.0).rgb;
    c = mix(c, g, L.adj3.y);
  }
  // 亮度是 CSS 的 brightness()：现版画在整条调色后面
  if (L.adj3.x > 0.5) {
    c = c * (1.0 + L.adj1.w);
  }
  // 色相、黑白、反相：照 W3C 滤镜的矩阵在伽马值上算（跟现版 CSS filter 一样），每步截到 0–1
  if (L.fx2.y != 0.0 || L.fx2.x < 1.0) {
    let k = L.fx2.x;
    let s = L.fx2.y;
    c = clamp(vec3<f32>(
      dot(c, vec3<f32>(0.213 + 0.787 * k - 0.213 * s, 0.715 - 0.715 * k - 0.715 * s, 0.072 - 0.072 * k + 0.928 * s)),
      dot(c, vec3<f32>(0.213 - 0.213 * k + 0.143 * s, 0.715 + 0.285 * k + 0.140 * s, 0.072 - 0.072 * k - 0.283 * s)),
      dot(c, vec3<f32>(0.213 - 0.213 * k - 0.787 * s, 0.715 - 0.715 * k + 0.715 * s, 0.072 + 0.928 * k + 0.072 * s))), vec3<f32>(0.0), vec3<f32>(1.0));
  }
  if (L.fx2.z > 0.0) {
    c = mix(c, vec3<f32>(dot(c, vec3<f32>(0.2126, 0.7152, 0.0722))), L.fx2.z);
  }
  if (L.fx2.w > 0.0) {
    c = mix(c, 1.0 - c, L.fx2.w);
  }
  if (L.adj2.y > 0.0) {
    let r = length((buv - 0.5) * 2.0) / 1.41421356;
    c = c * (1.0 - L.adj2.y * smoothstep(0.3, 1.0, r));
  }
  if (L.adj2.z > 0.0) {
    c = c + (hash(floor(P), L.adj2.w) - 0.5) * 0.25 * L.adj2.z;
  }
  return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn blend_ch(m: u32, cb: vec3<f32>, cs: vec3<f32>) -> vec3<f32> {
  switch m {
    case 1u: { return cb * cs; }
    case 2u: { return cb + cs - cb * cs; }
    case 3u: { // overlay = hard-light 角色互换
      return select(cs + (2.0 * cb - 1.0) - cs * (2.0 * cb - 1.0), 2.0 * cb * cs, cb <= vec3<f32>(0.5));
    }
    case 4u: { return min(cb, cs); }
    case 5u: { return max(cb, cs); }
    case 6u: { // color-dodge
      let r = min(vec3<f32>(1.0), cb / max(1.0 - cs, vec3<f32>(1e-6)));
      return select(select(r, vec3<f32>(1.0), cs >= vec3<f32>(1.0)), vec3<f32>(0.0), cb <= vec3<f32>(0.0));
    }
    case 7u: { // color-burn
      let r = 1.0 - min(vec3<f32>(1.0), (1.0 - cb) / max(cs, vec3<f32>(1e-6)));
      return select(select(r, vec3<f32>(0.0), cs <= vec3<f32>(0.0)), vec3<f32>(1.0), cb >= vec3<f32>(1.0));
    }
    case 8u: { // hard-light
      return select(cb + (2.0 * cs - 1.0) - cb * (2.0 * cs - 1.0), 2.0 * cs * cb, cs <= vec3<f32>(0.5));
    }
    case 9u: { // soft-light（W3C）
      let d = select(sqrt(cb), ((16.0 * cb - 12.0) * cb + 4.0) * cb, cb <= vec3<f32>(0.25));
      return select(cb + (2.0 * cs - 1.0) * (d - cb), cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb), cs <= vec3<f32>(0.5));
    }
    case 10u: { return abs(cb - cs); }
    case 11u: { return cb + cs - 2.0 * cb * cs; }
    // 不分通道的（W3C compositing 的 SetLum / SetSat）
    case 13u: { return set_lum(set_sat(cs, sat3(cb)), lum3(cb)); }
    case 14u: { return set_lum(set_sat(cb, sat3(cs)), lum3(cb)); }
    case 15u: { return set_lum(cs, lum3(cb)); }
    case 16u: { return set_lum(cb, lum3(cs)); }
    default: { return cs; }
  }
}

fn lum3(c: vec3<f32>) -> f32 { return dot(c, vec3<f32>(0.3, 0.59, 0.11)); }
fn sat3(c: vec3<f32>) -> f32 { return max(max(c.r, c.g), c.b) - min(min(c.r, c.g), c.b); }
fn clip_color(c: vec3<f32>) -> vec3<f32> {
  let l = lum3(c);
  let n = min(min(c.r, c.g), c.b);
  let x = max(max(c.r, c.g), c.b);
  var o = c;
  if (n < 0.0) { o = l + (o - l) * l / max(l - n, 1e-6); }
  if (x > 1.0) { o = l + (o - l) * (1.0 - l) / max(x - l, 1e-6); }
  return o;
}
fn set_lum(c: vec3<f32>, l: f32) -> vec3<f32> { return clip_color(c + (l - lum3(c))); }
fn set_sat(c: vec3<f32>, s: f32) -> vec3<f32> {
  // 最大的那个通道变成 s、最小的变成 0、中间的按比例（三个一样时全 0）
  let n = min(min(c.r, c.g), c.b);
  let x = max(max(c.r, c.g), c.b);
  if (x <= n) { return vec3<f32>(0.0); }
  return (c - n) * s / (x - n);
}

@fragment
fn fs_layer(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let P = pos.xy;
  let dst = textureLoad(backdrop, vec2<i32>(P), 0);
  var q = vec2<f32>(dot(L.inv.xy, P), dot(L.inv.zw, P)) + L.off.xy;
  if (abs(L.fx.z) > 1e-4) { // 绕竖轴翻转，透视视距 1.39 倍框宽（同 render-fx）
    let dd = 1.39 * 2.0 * L.off.z;
    let den = dd * cos(L.fx.z) - q.x * sin(L.fx.z);
    if (den <= 1e-3) { return dst; }
    let x = q.x * dd / den;
    q = vec2<f32>(x, q.y * (dd + x * sin(L.fx.z)) / dd);
  }
  // 框（圆角）、裁剪、contain 留边三者取交集，按画布像素抗锯齿
  let d_box = sd_layer_box(q);
  let cc = (L.crop.xy + L.crop.zw) * 0.5;
  let d_crop = sd_box(q - cc, (L.crop.zw - L.crop.xy) * 0.5);
  let d_content = sd_box(q, L.content.xy);
  let edge = max(max(d_box, d_crop), d_content);
  var cov = clamp(0.5 - edge * L.content.z, 0.0, 1.0);
  let lo = max(L.crop.xy, -L.content.xy);
  let hi = min(L.crop.zw, L.content.xy);
  if (any(hi - lo < abs(L.inv.xz) + abs(L.inv.yw))) {
    if (any(hi <= lo)) { return dst; }
    cov = crop_coverage(lo - q, hi - q);
    if (L.content.w > 0.0) { cov = min(cov, cover_px(-d_box)); }
  }
  let delta = abs(q - cc) - (L.crop.zw - L.crop.xy) * 0.5;
  let along = select(q.x, q.y, delta.x > delta.y);
  let stroke = stroke_alpha(edge, L.stroke, along);
  if (cov <= 0.0 && stroke <= 0.0) { return dst; }
  let mask = mask_alpha(q);
  var outline = 0.0;
  if (L.mask0.x > 0.0 && L.outline.x > 0.0) {
    outline = cov * stroke_alpha(mask.y, L.outline, along);
  }
  if (mask.x <= 0.0 && outline <= 0.0) { return dst; }
  var clip = clip_shape(q + L.off.zw, 2.0 * L.off.zw);
  if (any(L.fade > vec4<f32>(0.0))) {
    let uv_box = (q - L.crop.xy) / max(L.crop.zw - L.crop.xy, vec2<f32>(1e-6));
    let factors = select(vec4<f32>(1.0), clamp(vec4<f32>(uv_box, 1.0 - uv_box) / max(L.fade, vec4<f32>(1e-6)), vec4<f32>(0.0), vec4<f32>(1.0)), L.fade > vec4<f32>(0.0));
    clip *= factors.x * factors.y * factors.z * factors.w;
  }
  if (L.fx.w > 0.5) {
    let blurred = textureSampleLevel(t0, samp, P / vec2<f32>(textureDimensions(backdrop)), 0.0);
    return mix(dst, blurred, cov * mask.x * clip * L.misc.x);
  }
  let qs = vec2<f32>(dot(L.inner.xy, q), dot(L.inner.zw, q)) + L.inner_off.xy;
  let uv = qs * L.uvmap.xy + L.uvmap.zw;
  var src = fetch(uv);
  if (L.adj2.x > 0.0 && u32(L.misc.z) != 2u) {
    let t = L.adj3.zw;
    let n = fetch(uv + vec2<f32>(t.x, 0.0)) + fetch(uv - vec2<f32>(t.x, 0.0)) + fetch(uv + vec2<f32>(0.0, t.y)) + fetch(uv - vec2<f32>(0.0, t.y));
    src = clamp(src + L.adj2.x * (src - n * 0.25), vec4<f32>(0.0), vec4<f32>(1.0));
    src = vec4<f32>(min(src.rgb, vec3<f32>(src.a)), src.a);
  }
  if (src.a > 0.0 && (L.beauty.x > 0.0 || L.beauty.y > 0.0)) {
    src = beauty(src, uv);
  }
  if (src.a > 0.0 && (L.adj3.x > 0.5 || L.adj3.y > 0.0 || L.adj2.y > 0.0 || L.adj2.z > 0.0 || L.fx2.y != 0.0 || L.fx2.x < 1.0 || L.fx2.z > 0.0 || L.fx2.w > 0.0)) {
    let buv = q / (2.0 * L.off.zw) + 0.5;
    src = vec4<f32>(grade(src.rgb / src.a, buv, P) * src.a, src.a);
  }
  if (L.inset_color.a > 0.0) {
    let shifted = q - L.inset.xy;
    let inset = max(sd_layer_box(shifted), sd_box(shifted - cc, (L.crop.zw - L.crop.xy) * 0.5));
    let shade = soft(-inset - L.inset.w, 1.5 * L.inset.z, 1.0 / L.content.z);
    src = paint(src, L.inset_color, shade);
  }
  src = paint(src * cov, L.stroke_color, stroke) * mask.x;
  src = paint(src, L.outline_color, outline) * (clip * L.misc.x);
  if (L.tint.a > 0.0) { src = vec4<f32>(L.tint.rgb, 1.0) * (src.a * L.tint.a); }
  let m = u32(L.misc.y);
  if (m == 12u) { // add（plus-lighter）
    return min(src + dst, vec4<f32>(1.0));
  }
  if (m == 0u) {
    return src + dst * (1.0 - src.a);
  }
  // W3C 合成：co = cs(1-ab) + cb(1-as) + as·ab·B(Cb, Cs)
  let cb = select(vec3<f32>(0.0), dst.rgb / dst.a, dst.a > 0.0);
  let cs = select(vec3<f32>(0.0), src.rgb / src.a, src.a > 0.0);
  let b = clamp(blend_ch(m, cb, cs), vec3<f32>(0.0), vec3<f32>(1.0));
  let rgb = src.rgb * (1.0 - dst.a) + dst.rgb * (1.0 - src.a) + src.a * dst.a * b;
  return vec4<f32>(rgb, src.a + dst.a * (1.0 - src.a));
}
