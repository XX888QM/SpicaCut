// 辅助小步骤：缩放拷贝、高斯模糊、打码区域、输出 RGBA8 / NV12。

struct P {
  a: vec4<f32>,
  b: vec4<f32>,
  c: vec4<f32>,
  d: vec4<f32>,
  e: vec4<f32>,
  f: vec4<f32>,
};

@group(0) @binding(0) var ta: texture_2d<f32>;
@group(0) @binding(1) var tb: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var<uniform> U: P;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
  let y = f32(i & 2u) * 2.0 - 1.0;
  return vec4<f32>(x, y, 0.0, 1.0);
}

// 把 ta 整张拉到目标上（双线性）。目标正好是一半大时等于 2×2 平均。U.a.xy = 目标尺寸
@fragment
fn fs_resample(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  return textureSampleLevel(ta, samp, pos.xy / U.a.xy, 0.0);
}

// 发光取亮部：不预乘的亮度 0.6–1 渐入，只留亮的（预乘）
@fragment
fn fs_bright(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let c = textureLoad(ta, vec2<i32>(pos.xy), 0);
  if (c.a <= 0.0) { return vec4<f32>(0.0); }
  return c * smoothstep(0.6, 1.0, dot(c.rgb / c.a, vec3<f32>(0.2126, 0.7152, 0.0722)));
}

// 可分离高斯：U.a.xy = 目标尺寸，U.a.zw = 一步的 uv 方向，U.b.x = σ（像素），U.b.y = 半径（整数）
@fragment
fn fs_blur(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy / U.a.xy;
  let sigma = U.b.x;
  let r = i32(U.b.y);
  var acc = vec4<f32>(0.0);
  var wsum = 0.0;
  for (var i = -r; i <= r; i = i + 1) {
    let x = f32(i);
    let w = exp(-0.5 * x * x / (sigma * sigma));
    acc = acc + w * textureSampleLevel(ta, samp, uv + U.a.zw * x, 0.0);
    wsum = wsum + w;
  }
  return acc / wsum;
}

// 打码区域：ta = 画布，tb = 模糊过的画布（小图，双线性放大）
// U.a = 画布→框 逆矩阵；U.b.xy = 逆平移，zw = 画布尺寸；U.c = 框→画布 正矩阵；U.d.xy = 正平移，zw = 每框像素多少画布像素(z)、羽化(w, 框像素)
// U.e.xy = 区域中心（框像素），zw = 半宽半高；U.f.x = 形状(0 矩形 1 椭圆)，y = 种类(0 马赛克 1 模糊)，z = 马赛克格子（框像素）
@fragment
fn fs_region(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let Pp = pos.xy;
  let base = textureLoad(ta, vec2<i32>(Pp), 0);
  let q = vec2<f32>(dot(U.a.xy, Pp), dot(U.a.zw, Pp)) + U.b.xy;
  let rel = q - U.e.xy;
  var d = 0.0;
  if (U.f.x < 0.5) {
    let dd = abs(rel) - U.e.zw;
    d = length(max(dd, vec2<f32>(0.0))) + min(max(dd.x, dd.y), 0.0);
  } else {
    d = (length(rel / max(U.e.zw, vec2<f32>(1e-6))) - 1.0) * min(U.e.z, U.e.w);
  }
  let aa = 1.0 / max(U.d.z, 1e-6);
  let a = clamp(0.5 - d / max(U.d.w, aa), 0.0, 1.0);
  if (a <= 0.0) { return base; }
  var v = vec4<f32>(0.0);
  if (U.f.y < 0.5) {
    let cell = U.f.z;
    let qc = U.e.xy + (floor(rel / cell) + 0.5) * cell;
    let pc = vec2<f32>(dot(U.c.xy, qc), dot(U.c.zw, qc)) + U.d.xy;
    let dims = vec2<i32>(textureDimensions(ta));
    v = textureLoad(ta, clamp(vec2<i32>(pc), vec2<i32>(0), dims - 1), 0);
  } else {
    v = textureSampleLevel(tb, samp, Pp / U.b.zw, 0.0);
  }
  return mix(base, v, a);
}

// 输出：画布（预乘，叠在黑底上就是 rgb 本身）→ RGBA8
@fragment
fn fs_out(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  return clamp(textureLoad(ta, vec2<i32>(pos.xy), 0), vec4<f32>(0.0), vec4<f32>(1.0));
}

// NV12（BT.709 有限范围）：U.a = Y 行（Kr Kg Kb 0），U.b = Cb 行，U.c = Cr 行（已含 224/255、219/255 和偏移，w 为偏移）
@fragment
fn fs_y(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let c = clamp(textureLoad(ta, vec2<i32>(pos.xy), 0).rgb, vec3<f32>(0.0), vec3<f32>(1.0));
  return vec4<f32>(dot(U.a.xyz, c) + U.a.w, 0.0, 0.0, 1.0);
}
@fragment
fn fs_uv(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  // 一个色度点 = 2×2 亮度点的平均（采在四个像素中间）
  let dims = vec2<f32>(textureDimensions(ta));
  let c = clamp(textureSampleLevel(ta, samp, pos.xy * 2.0 / dims, 0.0).rgb, vec3<f32>(0.0), vec3<f32>(1.0));
  return vec4<f32>(dot(U.b.xyz, c) + U.b.w, dot(U.c.xyz, c) + U.c.w, 0.0, 1.0);
}
