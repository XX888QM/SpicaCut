// 美颜 + 美型（478 点人脸关键点那条路）：照现版 vision-composite.mjs 的着色器，变形和调色一遍做完。
// 输出像素 uv 先按几张脸的变形找到原图的 p（瘦脸、下颌、下巴、大眼、瘦鼻），再在 p 取色、在 p 算遮罩（皮肤、嘴唇、眼睛、牙齿、
// 黑眼圈、腮红、眼影）调色——遮罩和画面在同一个坐标里，大眼放大了眼睛，眼睛的遮罩跟着一起放大，不会错开。
// 遮罩不画成图：每个像素直接量到关键点多边形的距离（脸附近才量），边上按现版画遮罩时的 1 像素模糊（512 宽的遮罩图）羽化。
// 颜色一律是伽马值。RGBA 素材出 RGBA（预乘）；NV12 素材出 NV12（Y、UV 各画一遍），合成器照原来的样子画。
// 离脸远的像素（变形管不到、遮罩量不到）原样拷过去（textureLoad），一个值都不差。

struct Face {
  box: vec4<f32>,     // 脸中心（10 和 152 号点的中点，uv）；脸宽（÷ 画面宽）、脸高（÷ 画面高）
  eyes: vec4<f32>,    // 画面左边、右边的眼睛中心（uv）
  nose: vec4<f32>,    // 鼻尖（uv）；下巴尖 152（uv）
  misc: vec4<f32>,    // x 可信度（乘到所有强度上）；y 脸的外轮廓、眼皮羽化多宽（像素）
  bound: vec4<f32>,   // 量遮罩的范围（像素）：左上 xy、右下 zw
  ell: array<vec4<f32>, 4>, // 黑眼圈左右、腮红左右的椭圆（像素）：中心 xy、半轴 zw
  pts: array<vec4<f32>, 48>, // 95 个点（像素），两个一组；顺序见 core 的 faces::MESH
};

struct U {
  size: vec4<f32>,    // 宽 高（像素）；素材种类（0 RGBA 1 NV12）；几张脸
  yr: vec4<f32>,
  yg: vec4<f32>,
  yb: vec4<f32>,
  misc: vec4<f32>,    // x 色度水平偏移（uv）；y 遮罩羽化 σ（像素）；z 磨皮取样间距（像素）
  s0: vec4<f32>,      // 磨皮 提亮 保留纹理 淡化瑕疵
  s1: vec4<f32>,      // 匀肤 压高光 冷暖 红润
  s2: vec4<f32>,      // 肤质细节 黑眼圈 亮眼 白牙
  s3: vec4<f32>,      // 唇色 腮红 眼影
  w0: vec4<f32>,      // 瘦脸 下颌 下巴 大眼
  w1: vec4<f32>,      // 瘦鼻
  lip_c: vec4<f32>,
  blush_c: vec4<f32>,
  shadow_c: vec4<f32>,
  // R'G'B' → NV12 的采样值：y = dot(ry.xyz, rgb) + ry.w，u、v 同样
  ry: vec4<f32>,
  ru: vec4<f32>,
  rv: vec4<f32>,
  faces: array<Face, 8>,
};

@group(0) @binding(0) var t0: texture_2d<f32>;
@group(0) @binding(1) var t1: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var<uniform> u: U;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
  let y = f32(i & 2u) * 2.0 - 1.0;
  return vec4<f32>(x, y, 0.0, 1.0);
}

const LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);
fn lum(c: vec3<f32>) -> f32 { return dot(c, LUMA); }

// 不预乘的颜色和 alpha
fn fetch(p: vec2<f32>) -> vec4<f32> {
  if (u.size.z > 0.5) {
    let y = textureSampleLevel(t0, samp, p, 0.0).r;
    let c = textureSampleLevel(t1, samp, p + vec2<f32>(u.misc.x, 0.0), 0.0).rg;
    let yuv = vec3<f32>(y, c.x, c.y);
    let rgb = vec3<f32>(dot(u.yr.xyz, yuv) + u.yr.w, dot(u.yg.xyz, yuv) + u.yg.w, dot(u.yb.xyz, yuv) + u.yb.w);
    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
  }
  let s = textureSampleLevel(t0, samp, p, 0.0);
  if (s.a <= 0.0) { return vec4<f32>(0.0); }
  return vec4<f32>(s.rgb / s.a, s.a);
}

/* ───────── 变形（现版 warp，坐标先按画面高为单位放平） ───────── */

fn region(p: vec2<f32>, c: vec2<f32>, r: vec2<f32>) -> f32 {
  let d = (p - c) / max(r, vec2<f32>(0.00001));
  return pow(max(0.0, 1.0 - dot(d, d)), 2.0);
}
fn bulge(p: vec2<f32>, c: vec2<f32>, r: vec2<f32>, amount: f32) -> vec2<f32> {
  return p - (p - c) * region(p, c, r) * amount;
}
fn local(p: vec2<f32>, center: vec2<f32>, axis: vec2<f32>, vertical: vec2<f32>, aspect: vec2<f32>) -> vec2<f32> {
  let d = p * aspect - center;
  return vec2<f32>(dot(d, axis), dot(d, vertical));
}

fn warp(p0: vec2<f32>) -> vec2<f32> {
  var p = p0;
  let aspect = vec2<f32>(u.size.x / u.size.y, 1.0);
  let n = u32(u.size.w);
  for (var i = 0u; i < n; i = i + 1u) {
    let f = u.faces[i];
    let k = f.misc.x;
    let center = f.box.xy * aspect;
    let size = f.box.zw * aspect;
    var axis = normalize((f.eyes.zw - f.eyes.xy) * aspect + vec2<f32>(0.000001, 0.0));
    if (axis.x < 0.0) { axis = -axis; }
    let vertical = vec2<f32>(-axis.y, axis.x);
    var q = local(p, center, axis, vertical, aspect);
    // 离脸远的不算（变形的几块都在这个椭圆里），一个像素都不挪
    if (dot(q / (size * vec2<f32>(0.8, 0.85)), q / (size * vec2<f32>(0.8, 0.85))) >= 1.0) { continue; }
    let le = local(f.eyes.xy, center, axis, vertical, aspect);
    let re = local(f.eyes.zw, center, axis, vertical, aspect);
    let np = local(f.nose.xy, center, axis, vertical, aspect);
    let chin_at = local(f.nose.zw, center, axis, vertical, aspect);
    let face = region(q, vec2<f32>(0.0), size * vec2<f32>(0.63, 0.65));
    // 脸转得厉害（鼻尖偏离两眼中间）时正脸的变形减弱，最少留 25%
    let pose = clamp(1.0 - abs(np.x - (le.x + re.x) * 0.5) / max(0.0001, abs(re.x - le.x)) * 0.85, 0.25, 1.0);
    q.x = q.x + q.x * u.w0.x * k * 0.18 * face * pose;
    let lower = region(q, vec2<f32>(0.0, chin_at.y * 0.55), size * vec2<f32>(0.6, 0.4));
    q.x = q.x + q.x * u.w0.y * k * 0.17 * lower * pose;
    q.y = q.y - u.w0.z * k * size.y * 0.045 * region(q, chin_at, size * vec2<f32>(0.42, 0.24));
    q = bulge(q, le, size * vec2<f32>(0.20, 0.14), u.w0.w * k * 0.24);
    q = bulge(q, re, size * vec2<f32>(0.20, 0.14), u.w0.w * k * 0.24);
    q.x = q.x + (q.x - np.x) * u.w1.x * k * 0.22 * region(q, np, size * vec2<f32>(0.20, 0.22)) * pose;
    p = (center + axis * q.x + vertical * q.y) / aspect;
  }
  return clamp(p, vec2<f32>(0.0), vec2<f32>(1.0));
}

/* ───────── 遮罩（在原图坐标 p 上量，像素） ───────── */

fn pt(f: u32, i: u32) -> vec2<f32> {
  let v = u.faces[f].pts[i >> 1u];
  return select(v.zw, v.xy, (i & 1u) == 0u);
}
// 第几个点：普通的一组是 start + i；眼影（side 0 左 1 右）是眼睛上沿 4 个 + 眉毛下沿 5 个（倒着走）
fn poly_pt(f: u32, start: u32, i: u32, shadow: bool) -> vec2<f32> {
  if (!shadow) { return pt(f, start + i); }
  let eye = select(36u, 42u, start == 1u);
  let brow = select(68u, 78u, start == 1u);
  if (i < 4u) { return pt(f, eye + i); }
  return pt(f, brow + 8u - i);
}
// 到多边形的有向距离（里面是负的）
fn sd_poly(f: u32, start: u32, n: u32, shadow: bool, p: vec2<f32>) -> f32 {
  var d = 1e9;
  var s = 1.0;
  var j = n - 1u;
  for (var i = 0u; i < n; i = i + 1u) {
    let vi = poly_pt(f, start, i, shadow);
    let vj = poly_pt(f, start, j, shadow);
    let e = vj - vi;
    let w = p - vi;
    let b = w - e * clamp(dot(w, e) / max(dot(e, e), 1e-9), 0.0, 1.0);
    d = min(d, dot(b, b));
    let c1 = p.y >= vi.y;
    let c2 = p.y < vj.y;
    let c3 = e.x * w.y > e.y * w.x;
    if ((c1 && c2 && c3) || (!c1 && !c2 && !c3)) { s = -s; }
    j = i;
  }
  return s * sqrt(d);
}
// 有向距离 → 盖住多少：边上在 ±k 像素里渐变
fn cover_k(sd: f32, k: f32) -> f32 {
  return 1.0 - smoothstep(-k, k, sd);
}
// 五官的边照现版画遮罩时的 1 像素模糊（512 宽的遮罩图）
fn cover(sd: f32) -> f32 { return cover_k(sd, 2.0 * u.misc.y); }
fn poly(f: u32, start: u32, n: u32, p: vec2<f32>) -> f32 { return cover(sd_poly(f, start, n, false, p)); }
// 黑眼圈、腮红的椭圆：中间满、往外慢慢淡（现版是硬边的圆片，拉高了像贴上去的）
fn ellipse(e: vec4<f32>, p: vec2<f32>) -> f32 {
  let r = max(e.zw, vec2<f32>(0.5));
  return 1.0 - smoothstep(0.4, 1.1, length((p - e.xy) / r));
}

struct Masks {
  skin: f32,
  feat: vec4<f32>,   // 嘴唇、眼睛、牙齿（内唇）、黑眼圈
  paint: vec2<f32>,  // 腮红、眼影
};

fn masks(p: vec2<f32>) -> Masks {
  var m: Masks;
  m.skin = 0.0;
  m.feat = vec4<f32>(0.0);
  m.paint = vec2<f32>(0.0);
  let px = p * u.size.xy;
  let n = u32(u.size.w);
  for (var f = 0u; f < n; f = f + 1u) {
    let b = u.faces[f].bound;
    if (px.x < b.x || px.y < b.y || px.x > b.z || px.y > b.w) { continue; }
    let k = u.faces[f].misc.x;
    let eye_l = poly(f, 36u, 6u, px);
    let eye_r = poly(f, 42u, 6u, px);
    let lips = poly(f, 48u, 12u, px);
    let inner = poly(f, 60u, 8u, px);
    // 脸的外轮廓羽化宽一点（脸宽的 4%）：额头、下颌那条边不会一刀切
    let soft = u.faces[f].misc.y;
    let skin = cover_k(sd_poly(f, 0u, 36u, false, px), soft) * (1.0 - eye_l) * (1.0 - eye_r) * (1.0 - lips) * (1.0 - poly(f, 68u, 10u, px)) * (1.0 - poly(f, 78u, 10u, px));
    m.skin = max(m.skin, k * skin);
    let dark = max(ellipse(u.faces[f].ell[0], px), ellipse(u.faces[f].ell[1], px));
    m.feat = max(m.feat, k * vec4<f32>(lips * (1.0 - inner), max(eye_l, eye_r), inner, dark));
    var shadow = 0.0;
    if (u.s3.z > 0.0) {
      shadow = max(cover_k(sd_poly(f, 0u, 9u, true, px), soft), cover_k(sd_poly(f, 1u, 9u, true, px), soft));
    }
    let cheek = max(ellipse(u.faces[f].ell[2], px), ellipse(u.faces[f].ell[3], px));
    m.paint = max(m.paint, k * vec2<f32>(cheek, shadow));
  }
  return m;
}

// 这一点离每张脸都远（变形的椭圆外、量遮罩的范围外）：原样
fn untouched(uv: vec2<f32>) -> bool {
  let aspect = vec2<f32>(u.size.x / u.size.y, 1.0);
  let px = uv * u.size.xy;
  let n = u32(u.size.w);
  for (var i = 0u; i < n; i = i + 1u) {
    let f = u.faces[i];
    let b = f.bound;
    if (px.x >= b.x && px.y >= b.y && px.x <= b.z && px.y <= b.w) { return false; }
    var axis = normalize((f.eyes.zw - f.eyes.xy) * aspect + vec2<f32>(0.000001, 0.0));
    if (axis.x < 0.0) { axis = -axis; }
    let q = local(uv, f.box.xy * aspect, axis, vec2<f32>(-axis.y, axis.x), aspect) / (f.box.zw * aspect * vec2<f32>(0.8, 0.85));
    if (dot(q, q) < 1.0) { return false; }
  }
  return true;
}

/* ───────── 调色（现版 main 的那一段，顺序、系数照搬） ───────── */

struct Shaded {
  c: vec4<f32>,      // 变形、调色后的颜色（不预乘）和 alpha
  o: vec3<f32>,      // 原来那一点的颜色（调色前）
  p: vec2<f32>,      // 去原图哪取的（uv）
};

// 输出像素 uv（0–1）这一点
fn shade(uv: vec2<f32>) -> Shaded {
  var s: Shaded;
  let p = warp(uv);
  let o = fetch(p);
  s.p = p;
  s.o = o.rgb;
  s.c = vec4<f32>(0.0);
  if (o.a <= 0.0) { return s; }
  let original = o.rgb;
  let px = 1.0 / u.size.xy;
  let smooth_ = u.s0.x;
  let light = u.s0.y;
  let texture_ = u.s0.z;
  let blemish = u.s0.w;
  let detail = u.s2.x;
  var blurred = original;
  if (smooth_ > 0.0 || detail > 0.0 || blemish > 0.0) {
    let st = px * u.misc.z;
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var x = -2; x <= 2; x = x + 1) {
      for (var y = -2; y <= 2; y = y + 1) {
        let c = fetch(p + vec2<f32>(f32(x), f32(y)) * st).rgb;
        let diff = c - original;
        let w = exp(-dot(diff, diff) * 48.0 - f32(x * x + y * y) * 0.28);
        sum = sum + c * w;
        weight = weight + w;
      }
    }
    blurred = sum / max(weight, 0.00001);
  }
  let m = masks(p);
  // 脸里饱和度很高的（化妆品）、很暗的（头发）不算皮肤
  let spread = max(original.r, max(original.g, original.b)) - min(original.r, min(original.g, original.b));
  let skin = m.skin * smoothstep(0.06, 0.20, lum(original)) * (1.0 - smoothstep(0.5, 0.85, spread));
  // 分频：磨掉大的不匀，留住细的毛孔
  let fine = (fetch(p + vec2<f32>(px.x, 0.0)).rgb + fetch(p - vec2<f32>(px.x, 0.0)).rgb + fetch(p + vec2<f32>(0.0, px.y)).rgb + fetch(p - vec2<f32>(0.0, px.y)).rgb) * 0.25;
  let micro = original - fine;
  let blemish_gate = smoothstep(0.018, 0.09, lum(blurred) - lum(original));
  var retouched = mix(original, blurred, clamp(smooth_ * 0.8 + blemish * blemish_gate * 0.85, 0.0, 0.95));
  retouched = retouched + micro * texture_ * smooth_ * 0.65 * (1.0 - blemish_gate * blemish);
  var color = mix(original, retouched, skin);
  color = color + skin * detail * (original - blurred) * 0.7;
  let l = lum(color);
  let even_color = mix(color, vec3<f32>(l), 0.12) + vec3<f32>(0.012, 0.002, -0.008);
  color = mix(color, even_color, skin * u.s1.x);
  color = mix(color, 1.0 - (1.0 - color) * (1.0 - light * 0.23), skin);
  // 压高光：不凭空造出过曝处没有的细节。现版的门是 0.68–0.98，拉满时更亮的反而压得比旁边暗，脸上出一圈圈的边；
  // 放宽到 0.55–1（最亮处压的一样多），亮的永远还是亮的
  let highlight_gate = smoothstep(0.55, 1.0, lum(color));
  color = color * (1.0 - skin * u.s1.y * highlight_gate * 0.22);
  color = color + skin * (u.s1.z * vec3<f32>(0.055, 0.009, -0.025) + u.s1.w * vec3<f32>(0.035, -0.006, 0.009));
  color = color + m.feat.w * u.s2.y * (1.0 - color) * 0.13 * skin;
  let white_gate = smoothstep(0.28, 0.65, lum(original)) * (1.0 - smoothstep(0.14, 0.35, spread));
  color = mix(color, vec3<f32>(lum(color)), m.feat.z * u.s2.w * white_gate * 0.65);
  color = color + m.feat.z * u.s2.w * white_gate * (1.0 - color) * 0.32;
  color = color + m.feat.y * u.s2.z * (1.0 - color) * white_gate * 0.17;
  // 上色按亮度换色，留住原来的纹理和光影
  let lip_color = u.lip_c.rgb * (lum(color) / max(0.05, lum(u.lip_c.rgb)));
  color = mix(color, lip_color, m.feat.x * u.s3.x * 0.48);
  let blush_color = u.blush_c.rgb * (lum(color) / max(0.05, lum(u.blush_c.rgb)));
  color = mix(color, blush_color, m.paint.x * u.s3.y * 0.24 * skin);
  color = mix(color, color * mix(vec3<f32>(1.0), u.shadow_c.rgb, 0.55), m.paint.y * u.s3.z * 0.38 * (1.0 - m.feat.y));
  s.c = vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)), o.a);
  return s;
}

@fragment
fn fs_face(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy / u.size.xy;
  if (untouched(uv)) { return textureLoad(t0, vec2<i32>(pos.xy), 0); }
  let c = shade(uv).c;
  return vec4<f32>(c.rgb * c.a, c.a);
}

// NV12：原图在 p 的采样值加上调色改了多少（换回 YUV）。不直接把调好的 RGB 换回去：太暗太艳的颜色换成 RGB 时截过，
// 换回去会变；只加改动，没调色的地方一个值都不差
// Y 平面（跟画面一样大）
@fragment
fn fs_y(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy / u.size.xy;
  if (untouched(uv)) { return textureLoad(t0, vec2<i32>(pos.xy), 0); }
  let s = shade(uv);
  let y = textureSampleLevel(t0, samp, s.p, 0.0).r;
  return vec4<f32>(y + dot(u.ry.xyz, s.c.rgb - s.o), 0.0, 0.0, 1.0);
}

// UV 平面（半宽半高）：色度点对着的那个画面位置（合成器取色度时往右偏半个像素，这里反过来）
@fragment
fn fs_uv(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy / (u.size.xy * 0.5) - vec2<f32>(u.misc.x, 0.0);
  if (untouched(uv)) { return textureLoad(t1, vec2<i32>(pos.xy), 0); }
  let s = shade(uv);
  let c = textureSampleLevel(t1, samp, s.p + vec2<f32>(u.misc.x, 0.0), 0.0).rg;
  let d = s.c.rgb - s.o;
  return vec4<f32>(c.x + dot(u.ru.xyz, d), c.y + dot(u.rv.xyz, d), 0.0, 1.0);
}
