
use crate::effects::{Effect, EffectParams};
use crate::filters::Grade;
use crate::layer::LayerState;
use crate::transitions::{self, Transition};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    size: [f32; 2],
    t: f32,
    p: f32,
    kind: u32,
    sub: u32,
    seed: u32,
    flags: u32,
    params: [[f32; 4]; 2],
    la: [[f32; 4]; 4],
    lb: [[f32; 4]; 4],
    grade: [[f32; 4]; 17],
}

const COMMON: &str = include_str!("shaders/common.wgsl");
const LAYER: &str = include_str!("shaders/transition.wgsl");
const EFFECT: &str = include_str!("shaders/effect.wgsl");

pub struct FxRenderer {
    device: wgpu::Device,
    layout: wgpu::BindGroupLayout,
    transition: wgpu::RenderPipeline,
    effect: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
}

impl FxRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fx"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                tex(1),
                tex(2),
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("fx"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipe = |label: &str, src: &str| {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(format!("{COMMON}\n{src}").into()) });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(format.into())] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("fx"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        FxRenderer { device: device.clone(), transition: pipe("转场", LAYER), effect: pipe("特效", EFFECT), layout, sampler }
    }

    fn draw(&self, enc: &mut wgpu::CommandEncoder, pipe: &wgpu::RenderPipeline, u: &Uniforms, a: &wgpu::TextureView, b: &wgpu::TextureView, target: &wgpu::TextureView) {
        let buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("fx"), contents: bytemuck::bytes_of(u), usage: wgpu::BufferUsages::UNIFORM });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fx"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(a) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(b) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fx"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: target, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }

    fn base(size: (u32, u32)) -> Uniforms {
        let mut u = Uniforms::zeroed();
        u.size = [size.0 as f32, size.1 as f32];
        u.la = LayerState::hidden().pack(1.0);
        u.lb = LayerState::hidden().pack(1.0);
        u
    }

    #[allow(clippy::too_many_arguments)]
    pub fn transition(&self, enc: &mut wgpu::CommandEncoder, tr: &Transition, p: f32, seed: u32, a: &wgpu::TextureView, b: &wgpu::TextureView, target: &wgpu::TextureView, size: (u32, u32)) {
        let f = transitions::frame(tr, p);
        let short = size.0.min(size.1) as f32;
        let mut u = Self::base(size);
        u.p = p.clamp(0.0, 1.0);
        u.sub = f.sub;
        u.seed = seed;
        u.la = f.a.pack(short);
        u.lb = f.b.pack(short);
        u.params[0] = f.dip;
        self.draw(enc, &self.transition, &u, a, b, target);
    }

    pub fn layer(&self, enc: &mut wgpu::CommandEncoder, state: &LayerState, input: &wgpu::TextureView, target: &wgpu::TextureView, size: (u32, u32)) {
        let mut u = Self::base(size);
        u.la = state.pack(size.0.min(size.1) as f32);
        self.draw(enc, &self.transition, &u, input, input, target);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn effect(&self, enc: &mut wgpu::CommandEncoder, fx: &Effect, t: f32, params: &EffectParams, grade: Option<&Grade>, input: &wgpu::TextureView, target: &wgpu::TextureView, size: (u32, u32)) {
        let mut u = Self::base(size);
        u.kind = fx.kind;
        u.t = t.max(0.0) * params.speed;
        u.seed = params.seed;
        u.params[0] = [params.intensity, 0.0, 0.0, 0.0];
        if let Some(g) = grade {
            u.flags |= 1;
            u.grade = g.pack();
        }
        self.draw(enc, &self.effect, &u, input, input, target);
    }

    pub fn grade(&self, enc: &mut wgpu::CommandEncoder, grade: &Grade, input: &wgpu::TextureView, target: &wgpu::TextureView, size: (u32, u32)) {
        let mut u = Self::base(size);
        u.flags = 1;
        u.grade = grade.pack();
        u.params[0] = [1.0, 0.0, 0.0, 0.0];
        self.draw(enc, &self.effect, &u, input, input, target);
    }
}

impl FxRenderer {
    #[allow(clippy::too_many_arguments)]
    pub fn filter_named(&self, enc: &mut wgpu::CommandEncoder, name: &str, intensity: f32, t: f32, input: &wgpu::TextureView, target: &wgpu::TextureView, size: (u32, u32)) -> bool {
        let Some(g) = crate::filters::grade_named(name, intensity) else { return false };
        match crate::filters::find_look(name) {
            Some(l) => {
                let over = crate::effects::find(l.id).expect("风格都有上层");
                let p = EffectParams { intensity: intensity.clamp(0.0, 1.0), ..Default::default() };
                self.effect(enc, over, t, &p, Some(&g), input, target, size);
            }
            None => self.grade(enc, &g, input, target, size),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn uniform_size_matches_wgsl() {
        assert_eq!(std::mem::size_of::<super::Uniforms>(), 464);
    }
}
