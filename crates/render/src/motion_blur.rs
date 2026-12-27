
use crate::{BlendMode, FrameBuilder, Gpu, Layer};
use yunxin_core as core;

pub const PREVIEW_SAMPLES: u32 = 4;

pub fn times(t: core::Us, rate: core::Fps, mb: Option<&core::MotionBlur>, cap: Option<u32>) -> Vec<core::Us> {
    let Some(m) = mb else { return Vec::new() };
    let n = m.samples.clamp(2, 64).min(cap.unwrap_or(64).max(2));
    let shutter = if m.shutter.is_finite() { m.shutter.clamp(0.0, 1.0) } else { 0.0 };
    if m.samples < 2 || shutter <= 0.0 || rate.num == 0 || rate.den == 0 {
        return Vec::new();
    }
    let frame = 1e6 * rate.den as f64 / rate.num as f64;
    (0..n).map(|k| t + ((k as f64 / n as f64 - 0.5) * shutter * frame).round() as core::Us).collect()
}

pub fn at_sample<'a>(base: &Layer<'a>, s: &Layer) -> Layer<'a> {
    Layer {
        center: s.center,
        scale: s.scale,
        rotation: s.rotation,
        anchor: s.anchor,
        opacity: s.opacity,
        crop: s.crop,
        mask: s.mask,
        clip: s.clip,
        rotate_y: s.rotate_y,
        blur: s.blur,
        ..base.clone()
    }
}

pub fn moved(a: &Layer, b: &Layer) -> bool {
    a.center != b.center
        || a.scale != b.scale
        || a.rotation != b.rotation
        || a.anchor != b.anchor
        || a.opacity != b.opacity
        || a.crop != b.crop
        || a.mask != b.mask
        || a.clip != b.clip
        || a.rotate_y != b.rotate_y
        || a.blur != b.blur
}

pub(crate) struct MotionPass {
    pipe: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
}

const SHADER: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<uniform> w: vec4<f32>;
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
  let y = f32(i & 2u) * 2.0 - 1.0;
  return vec4<f32>(x, y, 0.0, 1.0);
}
@fragment
fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
  return textureLoad(src, vec2<i32>(p.xy), 0) * w.x;
}
"#;

impl MotionPass {
    pub(crate) fn new(gpu: &Gpu) -> MotionPass {
        let d = &gpu.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("motion_blur"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let bgl = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("motion_blur"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("motion_blur"), bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let add = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let pipe = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("motion_blur"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::Rgba16Float, blend: Some(wgpu::BlendState { color: add, alpha: add }), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        MotionPass { pipe, bgl }
    }

    pub(crate) fn draw(&self, gpu: &Gpu, b: &mut FrameBuilder, samples: &[Layer], blend: BlendMode) {
        use wgpu::util::DeviceExt;
        let (acc_t, acc_v) = b.scratch(3);
        let pass = |enc: &mut wgpu::CommandEncoder, load: wgpu::LoadOp<wgpu::Color>, bg: Option<&wgpu::BindGroup>| {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("motion_blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &acc_v, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some(bg) = bg {
                rp.set_pipeline(&self.pipe);
                rp.set_bind_group(0, bg, &[]);
                rp.draw(0..3, 0..1);
            }
        };
        pass(b.encoder(), wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), None);
        let weight = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("motion_blur"),
            contents: bytemuck::cast_slice(&[1.0 / samples.len().max(1) as f32, 0.0, 0.0, 0.0]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        for s in samples {
            let one = Layer { blend: BlendMode::Normal, ..s.clone() };
            let (_, iv) = b.isolated(3, std::slice::from_ref(&one));
            let bg = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("motion_blur"),
                layout: &self.bgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&iv) }, wgpu::BindGroupEntry { binding: 1, resource: weight.as_entire_binding() }],
            });
            pass(b.encoder(), wgpu::LoadOp::Load, Some(&bg));
        }
        b.overlay(&acc_t, &acc_v, 1.0, blend);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_follow_the_reference_formula() {
        let mb = core::MotionBlur { samples: 4, shutter: 0.5 };
        assert_eq!(times(1_000_000, core::Fps::new(30, 1), Some(&mb), None), vec![991_667, 995_833, 1_000_000, 1_004_167]);
        assert!(times(0, core::Fps::new(30, 1), None, None).is_empty());
        assert!(times(0, core::Fps::new(30, 1), Some(&core::MotionBlur { samples: 8, shutter: 0.0 }), None).is_empty());
        assert_eq!(times(0, core::Fps::new(30, 1), Some(&core::MotionBlur { samples: 32, shutter: 1.0 }), Some(PREVIEW_SAMPLES)).len(), 4);
    }
}
