
use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;
use yunxin_core as core;
use yunxin_core::faces::{FacePoints, FacePose};

use crate::gpu::{Image, Plane};
use crate::{Gpu, Sources};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reshape {
    pub slim: f32,
    pub eyes: f32,
}
impl Default for Reshape {
    fn default() -> Self {
        Reshape { slim: 0.4, eyes: 0.3 }
    }
}
impl Reshape {
    pub fn of(effects: &[core::EffectRef]) -> Option<Reshape> {
        let e = effects.iter().find(|e| e.name == "reshape")?;
        let d = Reshape::default();
        let p = |k: &str, def: f32| e.params.get(k).map_or(def, |v| (*v as f32).clamp(0.0, 1.0));
        Some(Reshape { slim: p("slim", d.slim), eyes: p("eyes", d.eyes) })
    }
}

pub const EYES_MAX: f32 = 0.2;
pub const SLIM_MAX: f32 = 0.08;
const MAX_FACES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Warp {
    pub c: [f32; 2],
    pub axis: [f32; 2],
    pub r: [f32; 3],
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Scale(f32),
    Push([f32; 2]),
}

fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn warps(poses: &[FacePose], size: [f32; 2], s: Reshape) -> Vec<Warp> {
    let mut out = Vec::new();
    for f in poses.iter().filter(|f| f.weight > 0.001).take(MAX_FACES) {
        let k = f.weight.clamp(0.0, 1.0);
        let px = |q: [f32; 2]| [q[0] * size[0], q[1] * size[1]];
        let (l, r) = (px(f.eyes[0]), px(f.eyes[1]));
        let e = [(l[0] + r[0]) / 2.0, (l[1] + r[1]) / 2.0];
        let v = sub(r, l);
        let d = v[0].hypot(v[1]);
        if d < 4.0 {
            continue;
        }
        let ex = [v[0] / d, v[1] / d];
        let ey = [-ex[1], ex[0]];
        if s.eyes > 0.0 {
            for c in [l, r] {
                out.push(Warp { c, axis: ex, r: [0.45 * d, 0.45 * d, 0.38 * d], kind: Kind::Scale(EYES_MAX * s.eyes * k) });
            }
        }
        if s.slim > 0.0 && ex[0].abs() > 0.5 {
            let (ml, mr) = (px(f.mouth[0]), px(f.mouth[1]));
            let h = dot(sub([(ml[0] + mr[0]) / 2.0, (ml[1] + mr[1]) / 2.0], e), ey).clamp(0.8 * d, 1.4 * d);
            let y0 = 1.05 * h;
            let reach = |bx: f32| (bx - e[0] + ex[1] * y0) / ex[0];
            let (a, b) = (reach(f.bbox[0] * size[0]), reach((f.bbox[0] + f.bbox[2]) * size[0]));
            let mid = (a + b) / 2.0;
            let amt = SLIM_MAX * d * s.slim * k;
            for (side, t) in [(-1.0f32, a), (1.0, b)] {
                let x = mid + side * ((t - mid) * side * 0.92).clamp(0.5 * d, 1.6 * d);
                let c = [e[0] + ex[0] * x + ey[0] * y0, e[1] + ex[1] * x + ey[1] * y0];
                out.push(Warp { c, axis: [side * ex[0], side * ex[1]], r: [0.5 * d, 0.65 * d, 0.9 * h], kind: Kind::Push([-side * ex[0] * amt, -side * ex[1] * amt]) });
            }
        }
    }
    out
}

pub fn source_of(p: [f32; 2], warps: &[Warp]) -> [f32; 2] {
    let mut p = p;
    for w in warps {
        let d = sub(p, w.c);
        let x = dot(d, w.axis);
        let y = dot(d, [-w.axis[1], w.axis[0]]);
        let rx = if x >= 0.0 { w.r[0] } else { w.r[1] };
        let r2 = (x / rx) * (x / rx) + (y / w.r[2]) * (y / w.r[2]);
        if r2 >= 1.0 {
            continue;
        }
        let f = (1.0 - r2) * (1.0 - r2);
        p = match w.kind {
            Kind::Scale(a) => [w.c[0] + d[0] * (1.0 - a * f), w.c[1] + d[1] * (1.0 - a * f)],
            Kind::Push(m) => [p[0] - m[0] * f, p[1] - m[1] * f],
        };
    }
    p
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct U {
    size: [f32; 4],
    n: [u32; 4],
    prims: [[[f32; 4]; 3]; 32],
}

pub struct Reshaper {
    bgl: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    module: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
    pipes: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    out: HashMap<String, Arc<Image>>,
    faces: HashMap<String, Arc<FacePoints>>,
}

impl Reshaper {
    pub fn new(gpu: &Gpu) -> Reshaper {
        let d = &gpu.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("reshape"), source: wgpu::ShaderSource::Wgsl(include_str!("reshape.wgsl").into()) });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let bgl = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("reshape"),
            entries: &[
                entry(0, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(2, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
            ],
        });
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("reshape"), bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor { label: Some("reshape"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        Reshaper { bgl, layout, module, sampler, pipes: HashMap::new(), out: HashMap::new(), faces: HashMap::new() }
    }

    pub fn points(&mut self, path: &str, src: &mut dyn Sources) -> Option<Arc<FacePoints>> {
        if let Some(p) = self.faces.get(path) {
            return Some(p.clone());
        }
        let p = src.face_points(path).and_then(|t| FacePoints::parse(&t)).map(Arc::new)?;
        self.faces.insert(path.to_string(), p.clone());
        Some(p)
    }

    pub fn apply(&mut self, gpu: &Gpu, l: &core::Layer, img: Arc<Image>, src: &mut dyn Sources) -> Arc<Image> {
        let (Some(path), Some(s)) = (&l.face_points, Reshape::of(&l.visual.effects)) else { return img };
        if s.slim <= 0.0 && s.eyes <= 0.0 {
            return img;
        }
        let Some(pts) = self.points(path, src) else { return img };
        let m = match &l.source {
            core::Source::Freeze { at, .. } => *at,
            _ => l.source_time,
        };
        let w = warps(&pts.at(m), [img.width as f32, img.height as f32], s);
        if w.is_empty() {
            return img;
        }
        self.warp(gpu, &l.clip.0, &img, &w)
    }

    pub fn warp(&mut self, gpu: &Gpu, key: &str, img: &Image, warps: &[Warp]) -> Arc<Image> {
        let out = match self.out.get(key) {
            Some(o) if o.width == img.width && o.height == img.height && o.kind == img.kind && o.planes.len() == img.planes.len() => o.clone(),
            _ => {
                let planes = img.planes.iter().map(|p| new_plane(gpu, p.texture.width(), p.texture.height(), p.texture.format())).collect();
                let o = Arc::new(Image { width: img.width, height: img.height, kind: img.kind, planes, mips_dirty: true.into() });
                self.out.insert(key.to_string(), o.clone());
                o
            }
        };
        let mut u = U { size: [img.width as f32, img.height as f32, 0.0, 0.0], n: [warps.len().min(32) as u32, 0, 0, 0], prims: [[[0.0; 4]; 3]; 32] };
        for (slot, w) in u.prims.iter_mut().zip(warps) {
            let (kind, v) = match w.kind {
                Kind::Scale(a) => (0.0, [a, 0.0, 0.0, 0.0]),
                Kind::Push(m) => (1.0, [m[0], m[1], 0.0, 0.0]),
            };
            *slot = [[w.c[0], w.c[1], w.axis[0], w.axis[1]], [w.r[0].max(1e-3), w.r[1].max(1e-3), w.r[2].max(1e-3), kind], v];
        }
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        for (from, to) in img.planes.iter().zip(&out.planes) {
            let format = from.texture.format();
            let (module, layout) = (&self.module, &self.layout);
            let pipe = self.pipes.entry(format).or_insert_with(|| {
                gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("reshape"),
                    layout: Some(layout),
                    vertex: wgpu::VertexState { module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState { module, entry_point: Some("fs_warp"), compilation_options: Default::default(), targets: &[Some(format.into())] }),
                    multiview_mask: None,
                    cache: None,
                })
            });
            u.size[2..].copy_from_slice(&[from.texture.width() as f32, from.texture.height() as f32]);
            let buf = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("reshape"), contents: bytemuck::bytes_of(&u), usage: wgpu::BufferUsages::UNIFORM });
            let bg = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("reshape"),
                layout: &self.bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&from.view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: buf.as_entire_binding() },
                ],
            });
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("reshape"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &to.levels[0],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(pipe);
            rp.set_bind_group(0, &bg, &[]);
            rp.draw(0..3, 0..1);
        }
        gpu.queue.submit([enc.finish()]);
        out.mark_changed();
        out
    }
}

pub(crate) fn new_plane(gpu: &Gpu, w: u32, h: u32, format: wgpu::TextureFormat) -> Plane {
    let count = 32 - w.max(h).max(1).leading_zeros();
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("reshape"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let levels = (0..count).map(|i| texture.create_view(&wgpu::TextureViewDescriptor { base_mip_level: i, mip_level_count: Some(1), ..Default::default() })).collect();
    Plane { view: texture.create_view(&Default::default()), texture, levels }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn far_pixels_untouched_and_no_fold() {
        let pose = FacePose { eyes: [[0.4, 0.3], [0.6, 0.3]], nose: [0.5, 0.36], mouth: [[0.45, 0.42], [0.55, 0.42]], bbox: [0.28, 0.2, 0.44, 0.4], weight: 1.0, mesh: vec![] };
        let size = [1000.0, 1000.0];
        let w = warps(std::slice::from_ref(&pose), size, Reshape { slim: 1.0, eyes: 1.0 });
        assert_eq!(w.len(), 4);
        assert_eq!(source_of([50.0, 50.0], &w), [50.0, 50.0], "远处一点不动");
        assert_eq!(source_of([500.0, 950.0], &w), [500.0, 950.0]);
        for y in (150..800).step_by(10) {
            let mut last = f32::MIN;
            for x in 0..1000 {
                let s = source_of([x as f32, y as f32], &w);
                assert!(s[0] > last, "第 {y} 行第 {x} 列折回来了");
                last = s[0];
            }
        }
        assert!(warps(&[FacePose { weight: 0.0, ..pose.clone() }], size, Reshape { slim: 1.0, eyes: 1.0 }).is_empty());
    }
}
