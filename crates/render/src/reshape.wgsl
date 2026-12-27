// 美型：按几块椭圆把画面局部挪一挪（大眼 = 以眼睛为中心放大，瘦脸 = 把脸颊、下颌往里推）。
// 每个平面（RGBA，或 NV12 的 Y、UV）各画一遍：输出像素 p 去原图的 warp(p) 取色。椭圆外一律原样取（textureLoad，一个值都不差）。
// 跟 reshape.rs 的 source_of 一模一样（那边有测试）。

struct Prim {
  // 中心（像素）、椭圆 x 轴方向（单位向量）
  c_axis: vec4<f32>,
  // 半轴：x 正方向、x 负方向、y（像素）；种类 0 放大 1 推
  r_kind: vec4<f32>,
  // 放大：x = 强度 a（中心放大 1/(1-a)）；推：xy = 中心挪多少（像素）
  v: vec4<f32>,
};

struct U {
  // 整张图宽高、这个平面宽高
  size: vec4<f32>,
  // x = 几块
  n: vec4<u32>,
  prims: array<Prim, 32>,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> u: U;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
  let y = f32(i & 2u) * 2.0 - 1.0;
  return vec4<f32>(x, y, 0.0, 1.0);
}

fn warp(p0: vec2<f32>) -> vec2<f32> {
  var p = p0;
  for (var i = 0u; i < u.n.x; i = i + 1u) {
    let pr = u.prims[i];
    let c = pr.c_axis.xy;
    let ax = pr.c_axis.zw;
    let d = p - c;
    let x = dot(d, ax);
    let y = dot(d, vec2<f32>(-ax.y, ax.x));
    let rx = select(pr.r_kind.y, pr.r_kind.x, x >= 0.0);
    let r2 = (x / rx) * (x / rx) + (y / pr.r_kind.z) * (y / pr.r_kind.z);
    if (r2 >= 1.0) {
      continue;
    }
    let w = (1.0 - r2) * (1.0 - r2);
    if (pr.r_kind.w < 0.5) {
      p = c + d * (1.0 - pr.v.x * w);
    } else {
      p = p - pr.v.xy * w;
    }
  }
  return p;
}

@fragment
fn fs_warp(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let p = pos.xy / u.size.zw * u.size.xy;
  let q = warp(p);
  if (all(q == p)) {
    return textureLoad(src, vec2<i32>(pos.xy), 0);
  }
  return textureSampleLevel(src, samp, q / u.size.xy, 0.0);
}
