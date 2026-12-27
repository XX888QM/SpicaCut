// 智能抠像：素材这一帧 × 遮罩视频这一帧（灰度，白 = 留下）→ 预乘的 RGBA（素材大小）。见 matte.rs。

struct U {
  yr: vec4<f32>,    // 素材是 NV12 时：YUV → R'G'B' 的三行（同合成器）
  yg: vec4<f32>,
  yb: vec4<f32>,
  kind: vec4<f32>,  // x 素材种类（0 RGBA 1 NV12）；y 遮罩种类（0 RGBA 1 NV12）；z 遮罩是有限范围（1）；w 素材色度水平偏移（uv）
  size: vec4<f32>,  // xy 输出宽高；zw 遮罩一个像素的 uv
  soft: vec4<f32>,  // x 羽化半径；y 找背景色的距离；z 边缘收缩；w 去溢色
  key: vec4<f32>,   // rgb 背景色；w 抠像模式
  range: vec4<f32>, // xy 颜色容差、过渡宽度
};

@group(0) @binding(0) var s0: texture_2d<f32>;
@group(0) @binding(1) var s1: texture_2d<f32>;
@group(0) @binding(2) var m0: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var<uniform> u: U;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
  let y = f32(i & 2u) * 2.0 - 1.0;
  return vec4<f32>(x, y, 0.0, 1.0);
}

// 素材（不预乘的颜色 + 透明度）
fn src(uv: vec2<f32>) -> vec4<f32> {
  if (u.kind.x > 0.5) {
    let y = textureSampleLevel(s0, samp, uv, 0.0).r;
    let c = textureSampleLevel(s1, samp, uv + vec2<f32>(u.kind.w, 0.0), 0.0).rg;
    let yuv = vec3<f32>(y, c.x, c.y);
    let rgb = vec3<f32>(dot(u.yr.xyz, yuv) + u.yr.w, dot(u.yg.xyz, yuv) + u.yg.w, dot(u.yb.xyz, yuv) + u.yb.w);
    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
  }
  let s = textureSampleLevel(s0, samp, uv, 0.0);
  return vec4<f32>(select(vec3<f32>(0.0), s.rgb / s.a, s.a > 0.0), s.a);
}

fn chroma(c: vec3<f32>) -> vec2<f32> {
  let y = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
  return c.br - vec2<f32>(y);
}

fn matte(uv: vec2<f32>) -> f32 {
  if (u.key.w == 3.0) {
    let d = distance(chroma(src(uv).rgb), chroma(u.key.rgb));
    return smoothstep(u.range.x, u.range.x + u.range.y, d);
  }
  var v = textureSampleLevel(m0, samp, uv, 0.0).r;
  if (u.kind.z > 0.5) { v = (v - 16.0 / 255.0) * (255.0 / 219.0); }
  return clamp(v, 0.0, 1.0);
}

@fragment
fn fs_cut(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy / u.size.xy;
  let px = u.size.zw;
  // 羽化：九个点（中心 4、边 2、角 1），间距 = 半径；半径 0 就是遮罩自己（双线性放大，顺带抹掉压缩的小方块）
  var a = matte(uv);
  let r = u.soft.x;
  if (r > 0.05 || u.soft.z != 0.0) {
    var sum = a * 4.0;
    var lo = a;
    var hi = a;
    for (var x = -1; x <= 1; x = x + 1) {
      for (var y = -1; y <= 1; y = y + 1) {
        if (x == 0 && y == 0) { continue; }
        let w = select(1.0, 2.0, x == 0 || y == 0);
        let b = matte(uv + vec2<f32>(f32(x), f32(y)) * px * max(r, 0.25));
        sum = sum + b * w;
        lo = min(lo, b);
        hi = max(hi, b);
      }
    }
    if (r > 0.05) { a = sum / 16.0; }
    a = mix(a, select(hi, lo, u.soft.z > 0.0), abs(u.soft.z));
  }
  if (u.key.w == 0.0) { a = smoothstep(0.25, 0.75, a); }
  let s = src(uv);
  var c = s.rgb;
  // 半透明的边（头发丝）里混着原背景的颜色：从旁边确定是背景的地方估出背景色，减掉它（现版 vision-composite 的去毛边）
  if (u.soft.w > 0.0 && a > 0.015 && a < 0.985) {
    var back = vec3<f32>(0.0);
    var bw = 0.0;
    for (var x = -1; x <= 1; x = x + 1) {
      for (var y = -1; y <= 1; y = y + 1) {
        if (x == 0 && y == 0) { continue; }
        let q = uv + vec2<f32>(f32(x), f32(y)) * px * u.soft.y;
        let w = pow(1.0 - matte(q), 6.0);
        back = back + src(q).rgb * w;
        bw = bw + w;
      }
    }
    if (bw > 0.1) {
      let fg = clamp((c - (1.0 - a) * back / bw) / max(a, 0.15), vec3<f32>(0.0), vec3<f32>(1.0));
      c = mix(c, fg, u.soft.w * (1.0 - smoothstep(0.7, 1.0, a)));
    }
  }
  if (u.key.w == 3.0 && u.key.g - max(u.key.r, u.key.b) >= 0.1) {
    c.g -= max(0.0, c.g - max(c.r, c.b)) * u.soft.w;
  }
  let alpha = a * s.a;
  return vec4<f32>(c * alpha, alpha);
}
