
use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::gpu::{Image, ImageKind};
use crate::Gpu;

pub const CUTOUT_SOFTNESS: f32 = 0.3;
const FEATHER_MAX: f32 = 4.0;
const BACK_REACH: f32 = 4.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct U {
    v: [[f32; 4]; 8],
}

pub(crate) struct Cutter {
    pipe: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    dummy: wgpu::TextureView,
    out: HashMap<String, Arc<Image>>,
}

fn tex(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
        count: None,
    }
}

impl Cutter {
    pub(crate) fn new(gpu: &Gpu) -> Cutter {
        let d = &gpu.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("matte"), source: wgpu::ShaderSource::Wgsl(include_str!("matte.wgsl").into()) });
        let bgl = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("matte"),
            entries: &[
                tex(0),
                tex(1),
                tex(2),
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("matte"), bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let pipe = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("matte"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_cut"), compilation_options: Default::default(), targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())] }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor { label: Some("matte"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let dummy = d
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("matte-dummy"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default());
        Cutter { pipe, bgl, sampler, dummy, out: HashMap::new() }
    }

    pub(crate) fn cut(&mut self, gpu: &Gpu, key: &str, src: &Image, matte: &Image, fx: &yunxin_core::EffectRef) -> Arc<Image> {
        let (w, h) = (src.width, src.height);
        let img = match self.out.get(key) {
            Some(i) if i.width == w && i.height == h => i.clone(),
            _ => {
                let t = gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("cutout"),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 32 - w.max(h).max(1).leading_zeros(),
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                });
                let i = Arc::new(Image::from_texture(t));
                self.out.insert(key.to_string(), i.clone());
                i
            }
        };
        let mut v = [[0.0f32; 4]; 8];
        let nv12 = |i: &Image| matches!(i.kind, ImageKind::Nv12 { .. });
        if let ImageKind::Nv12 { matrix, full_range } = src.kind {
            let rows = Image::yuv_rows(matrix, full_range);
            v[..3].copy_from_slice(&rows);
        }
        let limited = matches!(matte.kind, ImageKind::Nv12 { full_range: false, .. });
        v[3] = [nv12(src) as u32 as f32, nv12(matte) as u32 as f32, limited as u32 as f32, if nv12(src) { 0.5 / w as f32 } else { 0.0 }];
        v[4] = [w as f32, h as f32, 1.0 / matte.width.max(1) as f32, 1.0 / matte.height.max(1) as f32];
        let p = |k: &str, d: f32| fx.params.get(k).map_or(d, |x| *x as f32);
        v[5] = [p("softness", CUTOUT_SOFTNESS).clamp(0., 1.) * FEATHER_MAX, BACK_REACH, p("shrink", 0.).clamp(-1., 1.), p("despill", 0.35).clamp(0., 1.)];
        let rgb = p("color_rgb", 65280.).clamp(0., 16_777_215.) as u32;
        let [r, g, b] = [rgb >> 16, rgb >> 8, rgb].map(|c| (c & 255) as f32 / 255.);
        v[6] = [r, g, b, p("mode", 1.)];
        v[7] = [p("key_tolerance", 0.25).clamp(0., 1.) * 0.9, 0.005 + p("key_softness", 0.15).clamp(0., 1.) * 0.45, 0., 0.];
        let buf = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("matte"), contents: bytemuck::bytes_of(&U { v }), usage: wgpu::BufferUsages::UNIFORM });
        let s1 = src.planes.get(1).map(|p| &p.view).unwrap_or(&self.dummy);
        let bg = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("matte"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&src.planes[0].view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(s1) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&matte.planes[0].view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: buf.as_entire_binding() },
            ],
        });
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cutout"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &img.planes[0].levels[0],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(&self.pipe);
            rp.set_bind_group(0, &bg, &[]);
            rp.draw(0..3, 0..1);
        }
        gpu.queue.submit([enc.finish()]);
        img.mark_changed();
        img
    }
}
