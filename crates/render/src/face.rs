
use std::collections::HashMap;
use std::sync::Arc;

use wgpu::util::DeviceExt;
use yunxin_core::faces::{FacePose, MESH, mesh};
use yunxin_core::fields::EFFECTS;
use yunxin_core::EffectRef;

use crate::gpu::{Image, ImageKind};
use crate::Gpu;

const MAX_FACES: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub smooth: f32,
    pub whiten: f32,
    pub texture: f32,
    pub blemish: f32,
    pub even: f32,
    pub highlights: f32,
    pub warm: f32,
    pub rosy: f32,
    pub detail: f32,
    pub dark_circles: f32,
    pub eye_bright: f32,
    pub teeth: f32,
    pub lip: f32,
    pub blush: f32,
    pub shadow: f32,
    pub lip_rgb: [f32; 3],
    pub blush_rgb: [f32; 3],
    pub shadow_rgb: [f32; 3],
    pub slim: f32,
    pub eyes: f32,
    pub jaw: f32,
    pub chin: f32,
    pub nose: f32,
}

fn spec(name: &str, key: &str) -> (f64, f64, f64) {
    EFFECTS.iter().find(|x| x.0 == name).and_then(|x| x.2.iter().find(|p| p.0 == key)).map_or((0.0, 1.0, 0.0), |p| (p.2, p.3, p.4))
}

fn param(effects: &[EffectRef], name: &str, key: &str) -> Option<f64> {
    let e = effects.iter().find(|e| e.name == name)?;
    let (lo, hi, d) = spec(name, key);
    Some(e.params.get(key).copied().unwrap_or(d).clamp(lo, hi))
}

fn rgb(v: f64) -> [f32; 3] {
    let c = v.round() as u32;
    [c >> 16, c >> 8, c].map(|x| (x & 255) as f32 / 255.0)
}

impl Look {
    pub fn of(effects: &[EffectRef]) -> Option<Look> {
        if !effects.iter().any(|e| e.name == "beauty" || e.name == "reshape") {
            return None;
        }
        let b = |k: &str| param(effects, "beauty", k).unwrap_or(0.0) as f32;
        let r = |k: &str| param(effects, "reshape", k).unwrap_or(0.0) as f32;
        let c = |k: &str| rgb(param(effects, "beauty", k).unwrap_or(spec("beauty", k).2));
        Some(Look {
            smooth: b("smooth"),
            whiten: b("whiten"),
            texture: b("texture"),
            blemish: b("blemish"),
            even: b("even"),
            highlights: b("highlights"),
            warm: b("warm"),
            rosy: b("rosy"),
            detail: b("detail"),
            dark_circles: b("dark_circles"),
            eye_bright: b("eye_bright"),
            teeth: b("teeth"),
            lip: b("lip"),
            blush: b("blush"),
            shadow: b("shadow"),
            lip_rgb: c("lip_rgb"),
            blush_rgb: c("blush_rgb"),
            shadow_rgb: c("shadow_rgb"),
            slim: r("slim"),
            eyes: r("eyes"),
            jaw: r("jaw"),
            chin: r("chin"),
            nose: r("nose"),
        })
    }

    pub fn any(&self) -> bool {
        [self.smooth, self.whiten, self.blemish, self.even, self.highlights, self.warm, self.rosy, self.detail, self.dark_circles, self.eye_bright, self.teeth, self.lip, self.blush, self.shadow, self.slim, self.eyes, self.jaw, self.chin, self.nose]
            .iter()
            .any(|v| *v != 0.0)
    }

    pub fn needs_mesh(&self) -> bool {
        [self.blemish, self.even, self.highlights, self.warm, self.rosy, self.detail, self.dark_circles, self.eye_bright, self.teeth, self.lip, self.blush, self.shadow, self.jaw, self.chin, self.nose].iter().any(|v| *v != 0.0)
    }
}

const FACE_VEC4: usize = 9 + 48;
const HEAD_VEC4: usize = 17;

fn inverse_rows(m: [[f32; 4]; 3]) -> [[f32; 4]; 3] {
    let a = |r: usize, c: usize| m[r][c] as f64;
    let det = a(0, 0) * (a(1, 1) * a(2, 2) - a(1, 2) * a(2, 1)) - a(0, 1) * (a(1, 0) * a(2, 2) - a(1, 2) * a(2, 0)) + a(0, 2) * (a(1, 0) * a(2, 1) - a(1, 1) * a(2, 0));
    let inv = |r: usize, c: usize| {
        let (r1, r2, c1, c2) = ((c + 1) % 3, (c + 2) % 3, (r + 1) % 3, (r + 2) % 3);
        (a(r1, c1) * a(r2, c2) - a(r1, c2) * a(r2, c1)) / det
    };
    std::array::from_fn(|r| {
        let row = [inv(r, 0), inv(r, 1), inv(r, 2)];
        let off = -(row[0] * a(0, 3) + row[1] * a(1, 3) + row[2] * a(2, 3));
        [row[0] as f32, row[1] as f32, row[2] as f32, off as f32]
    })
}

fn mean(p: &[[f32; 2]]) -> [f32; 2] {
    let n = p.len().max(1) as f32;
    [p.iter().map(|q| q[0]).sum::<f32>() / n, p.iter().map(|q| q[1]).sum::<f32>() / n]
}

pub(crate) fn uniform(poses: &[FacePose], size: [f32; 2], look: &Look, yuv: Option<[[f32; 4]; 3]>) -> Vec<[f32; 4]> {
    let [w, h] = size;
    let sigma = (w / 512.0).max(0.5);
    let faces: Vec<&FacePose> = poses.iter().filter(|f| f.weight > 0.001 && f.mesh.len() == MESH.len()).take(MAX_FACES).collect();
    let mut v = vec![[0f32; 4]; HEAD_VEC4 + MAX_FACES * FACE_VEC4];
    v[0] = [w, h, if yuv.is_some() { 1.0 } else { 0.0 }, faces.len() as f32];
    if let Some(rows) = yuv {
        v[1..4].copy_from_slice(&rows);
        v[14..17].copy_from_slice(&inverse_rows(rows));
    }
    v[4] = [if yuv.is_some() { 0.5 / w } else { 0.0 }, sigma, 2.0 + 5.0 * look.smooth, 0.0];
    v[5] = [look.smooth, look.whiten, look.texture, look.blemish];
    v[6] = [look.even, look.highlights, look.warm, look.rosy];
    v[7] = [look.detail, look.dark_circles, look.eye_bright, look.teeth];
    v[8] = [look.lip, look.blush, look.shadow, 0.0];
    v[9] = [look.slim, look.jaw, look.chin, look.eyes];
    v[10] = [look.nose, 0.0, 0.0, 0.0];
    let c3 = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
    v[11] = c3(look.lip_rgb);
    v[12] = c3(look.blush_rgb);
    v[13] = c3(look.shadow_rgb);
    for (i, f) in faces.iter().enumerate() {
        let m = &f.mesh;
        let at = |id: u16| m[mesh::slot(id).expect("MESH 里有这个点")];
        let (l, r) = (mean(&m[mesh::LEFT_EYE]), mean(&m[mesh::RIGHT_EYE]));
        let (top, chin, cl, cr) = (at(10), at(152), at(234), at(454));
        let o = HEAD_VEC4 + i * FACE_VEC4;
        v[o] = [(top[0] + chin[0]) / 2.0, (top[1] + chin[1]) / 2.0, ((cr[0] - cl[0]) * w).hypot((cr[1] - cl[1]) * h) / w, ((chin[0] - top[0]) * w).hypot((chin[1] - top[1]) * h) / h];
        v[o + 1] = [l[0], l[1], r[0], r[1]];
        let nose = m[mesh::NOSE_TIP];
        v[o + 2] = [nose[0], nose[1], chin[0], chin[1]];
        let soft = (0.04 * ((cr[0] - cl[0]) * w).hypot((cr[1] - cl[1]) * h)).max(2.0 * sigma);
        v[o + 3] = [f.weight.clamp(0.0, 1.0), soft, 0.0, 0.0];
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for q in m {
            lo = [lo[0].min(q[0] * w), lo[1].min(q[1] * h)];
            hi = [hi[0].max(q[0] * w), hi[1].max(q[1] * h)];
        }
        let pad = (4.0 * sigma).max(soft) + 2.0;
        v[o + 4] = [lo[0] - pad, lo[1] - pad, hi[0] + pad, hi[1] + pad];
        for (k, eye) in [mesh::LEFT_EYE, mesh::RIGHT_EYE].into_iter().enumerate() {
            let c = mean(&m[eye.clone()]);
            let rx = (m[eye.start][0] - m[eye.start + 3][0]).abs() * 0.58;
            v[o + 5 + k] = [c[0] * w, (c[1] + rx * 0.4) * h, rx * w, rx * 0.23 * h];
        }
        let fw = (cr[0] - cl[0]).abs();
        for (k, cheek) in [mesh::LEFT_CHEEK, mesh::RIGHT_CHEEK].into_iter().enumerate() {
            let c = mean(&m[cheek]);
            v[o + 7 + k] = [c[0] * w, c[1] * h, fw * 0.14 * w, fw * 0.065 * h];
        }
        for (j, q) in m.iter().enumerate() {
            let slot = &mut v[o + 9 + j / 2];
            slot[(j % 2) * 2] = q[0] * w;
            slot[(j % 2) * 2 + 1] = q[1] * h;
        }
    }
    v
}

pub struct FacePass {
    bgl: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    module: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
    pipes: HashMap<(wgpu::TextureFormat, &'static str), wgpu::RenderPipeline>,
    out: HashMap<String, Arc<Image>>,
}

impl FacePass {
    pub fn new(gpu: &Gpu) -> FacePass {
        let d = &gpu.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("face"), source: wgpu::ShaderSource::Wgsl(include_str!("face.wgsl").into()) });
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let bgl = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("face"),
            entries: &[
                tex(0),
                tex(1),
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("face"), bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor { label: Some("face"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        FacePass { bgl, layout, module, sampler, pipes: HashMap::new(), out: HashMap::new() }
    }

    pub fn apply(&mut self, gpu: &Gpu, key: &str, img: Arc<Image>, poses: &[FacePose], look: &Look) -> Arc<Image> {
        let yuv = match img.kind {
            ImageKind::Nv12 { matrix, full_range } => Some(Image::yuv_rows(matrix, full_range)),
            ImageKind::Rgba => None,
        };
        let u = uniform(poses, [img.width as f32, img.height as f32], look, yuv);
        if u[0][3] < 0.5 {
            return img;
        }
        let same = |o: &Image| o.width == img.width && o.height == img.height && o.kind == img.kind && o.planes.len() == img.planes.len() && o.planes.iter().zip(&img.planes).all(|(a, b)| a.texture.format() == b.texture.format());
        let out = match self.out.get(key) {
            Some(o) if same(o) => o.clone(),
            _ => {
                let planes = img.planes.iter().map(|p| crate::reshape::new_plane(gpu, p.texture.width(), p.texture.height(), p.texture.format())).collect();
                let o = Arc::new(Image { width: img.width, height: img.height, kind: img.kind, planes, mips_dirty: true.into() });
                self.out.insert(key.to_string(), o.clone());
                o
            }
        };
        let buf = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("face"), contents: bytemuck::cast_slice(&u), usage: wgpu::BufferUsages::UNIFORM });
        let second = img.planes.get(1).unwrap_or(&img.planes[0]);
        let bg = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("face"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&img.planes[0].view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&second.view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: buf.as_entire_binding() },
            ],
        });
        let entries: &[&'static str] = if yuv.is_some() { &["fs_y", "fs_uv"] } else { &["fs_face"] };
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        for (plane, &entry) in out.planes.iter().zip(entries) {
            let format = plane.texture.format();
            let (module, layout) = (&self.module, &self.layout);
            let pipe = self.pipes.entry((format, entry)).or_insert_with(|| {
                gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("face"),
                    layout: Some(layout),
                    vertex: wgpu::VertexState { module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState { module, entry_point: Some(entry), compilation_options: Default::default(), targets: &[Some(format.into())] }),
                    multiview_mask: None,
                    cache: None,
                })
            });
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("face"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &plane.levels[0],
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

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(name: &str, kv: &[(&str, f64)]) -> EffectRef {
        EffectRef { name: name.into(), params: kv.iter().map(|(k, v)| (k.to_string(), *v)).collect() }
    }

    #[test]
    fn look_reads_defaults_ranges_and_colours() {
        assert_eq!(Look::of(&[]), None);
        let l = Look::of(&[fx("beauty", &[("lip", 2.0), ("warm", -3.0)])]).unwrap();
        assert_eq!((l.smooth, l.whiten, l.texture, l.lip, l.warm, l.slim), (0.4, 0.2, 0.6, 1.0, -1.0, 0.0));
        assert_eq!(l.lip_rgb, [0xa6 as f32 / 255.0, 0x21 as f32 / 255.0, 0x38 as f32 / 255.0]);
        assert!(l.any() && l.needs_mesh());
        let r = Look::of(&[fx("reshape", &[("chin", -0.5)])]).unwrap();
        assert_eq!((r.slim, r.eyes, r.chin, r.smooth), (0.4, 0.3, -0.5, 0.0));
        assert_eq!(r.shadow_rgb, rgb(0x72505b as f64), "没开美颜颜色也按默认");
        assert!(r.needs_mesh());
        assert!(!Look::of(&[fx("beauty", &[]), fx("reshape", &[])]).unwrap().needs_mesh(), "默认的只有老办法也画得出的几项");
    }

    #[test]
    fn uniform_packs_faces_with_mesh_only() {
        let mesh: Vec<[f32; 2]> = (0..MESH.len()).map(|i| [0.3 + (i % 10) as f32 * 0.04, 0.2 + (i / 10) as f32 * 0.04]).collect();
        let with = FacePose { weight: 0.8, mesh: mesh.clone(), ..Default::default() };
        let without = FacePose { weight: 1.0, ..Default::default() };
        let gone = FacePose { weight: 0.0, mesh, ..Default::default() };
        let u = uniform(&[without, with.clone(), gone], [1000.0, 2000.0], &Look { lip: 0.5, ..Default::default() }, None);
        assert_eq!(u[0], [1000.0, 2000.0, 0.0, 1.0], "只有带 95 点、可信度不是 0 的那张");
        assert_eq!(u.len(), HEAD_VEC4 + MAX_FACES * FACE_VEC4);
        let o = HEAD_VEC4;
        assert_eq!(u[o + 3][0], 0.8);
        assert_eq!(u[o + 9], [with.mesh[0][0] * 1000.0, with.mesh[0][1] * 2000.0, with.mesh[1][0] * 1000.0, with.mesh[1][1] * 2000.0]);
        let b = u[o + 4];
        assert!(b[0] < 300.0 && b[2] > 660.0 && b[1] < 400.0 && b[3] > 1120.0, "{b:?}");
        assert_eq!(u[8][0], 0.5);
    }

    #[test]
    fn yuv_round_trip() {
        for full in [false, true] {
            let m = Image::yuv_rows(crate::YuvMatrix::Bt709, full);
            let inv = inverse_rows(m);
            for yuv in [[0.2f32, 0.4, 0.6], [0.9, 0.5, 0.5], [0.5, 0.3, 0.7]] {
                let rgb: Vec<f32> = m.iter().map(|r| r[0] * yuv[0] + r[1] * yuv[1] + r[2] * yuv[2] + r[3]).collect();
                for (k, r) in inv.iter().enumerate() {
                    let back = r[0] * rgb[0] + r[1] * rgb[1] + r[2] * rgb[2] + r[3];
                    assert!((back - yuv[k]).abs() < 1e-5, "{full} {yuv:?} {k}: {back}");
                }
            }
        }
    }

    #[test]
    fn layout_matches_shader() {
        let wgsl = include_str!("face.wgsl");
        let count = |name: &str, until: &str| -> usize {
            let body = &wgsl[wgsl.find(&format!("struct {name} {{")).unwrap()..];
            let body = &body[..body.find(until).unwrap()];
            body.lines().map(|l| l.trim()).filter(|l| l.contains(": vec4<f32>,")).count() + body.lines().filter_map(|l| l.split("array<vec4<f32>, ").nth(1)).map(|n| n.split('>').next().unwrap().parse::<usize>().unwrap()).sum::<usize>()
        };
        assert_eq!(count("U", "faces:"), HEAD_VEC4);
        assert_eq!(count("Face", "};"), FACE_VEC4);
        assert!(wgsl.contains(&format!("faces: array<Face, {MAX_FACES}>")));
    }
}
