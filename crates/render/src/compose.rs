
use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::gpu::{Image, ImageKind};
use crate::{err, Background, BlendMode, Fit, Frame, Gpu, Layer, MaskShape, RegionKind, Result, Source};

const CANVAS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const OUT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LayerU {
    v: [[f32; 4]; 27],
    ink: [[f32; 4]; 8],
    pts: [[f32; 4]; 32],
    radii: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct PassU {
    v: [[f32; 4]; 6],
}

pub struct Compositor {
    gpu: Gpu,
    layer_bgl: wgpu::BindGroupLayout,
    pass_bgl: wgpu::BindGroupLayout,
    layer_pipe: wgpu::RenderPipeline,
    resample: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    region: wgpu::RenderPipeline,
    bright: wgpu::RenderPipeline,
    out: wgpu::RenderPipeline,
    y_pipe: wgpu::RenderPipeline,
    uv_pipe: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    mip: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    dummy2d: wgpu::TextureView,
    dummy3d: wgpu::TextureView,
    cache: HashMap<(&'static str, u32, u32), (wgpu::Texture, wgpu::TextureView)>,
    last: Option<(wgpu::TextureView, u32, u32)>,
}

fn tex_entry(binding: u32, dim: wgpu::TextureViewDimension) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: dim,
            multisampled: false,
        },
        count: None,
    }
}
fn other_entries(first: u32) -> [wgpu::BindGroupLayoutEntry; 2] {
    [
        wgpu::BindGroupLayoutEntry {
            binding: first,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        },
        wgpu::BindGroupLayoutEntry {
            binding: first + 1,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        },
    ]
}

fn pipeline(gpu: &Gpu, layout: &wgpu::BindGroupLayout, module: &wgpu::ShaderModule, entry: &str, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let pl = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(entry),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry),
        layout: Some(&pl),
        vertex: wgpu::VertexState { module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn premul(c: [f32; 4]) -> [f32; 4] {
    [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]]
}

fn background_layer<'a>(bg: &Background<'a>, w: u32, h: u32) -> Layer<'a> {
    let size = [w as f32, h as f32];
    let center = size.map(|x| x * 0.5);
    match bg {
        Background::Color(c) => Layer::new(Source::Solid(*c), size, center),
        Background::Image { image, blur, regions, adjust, lut } => {
            let s = (size[0] / image.width as f32).max(size[1] / image.height as f32);
            let mut l = Layer::new(Source::Image(image), [image.width as f32 * s, image.height as f32 * s], center);
            l.blur = *blur;
            l.regions = regions.clone();
            l.adjust = *adjust;
            l.lut = *lut;
            l
        }
    }
}

impl Compositor {
    pub fn new(gpu: &Gpu) -> Compositor {
        let d = &gpu.device;
        let layer_mod = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("compose"),
            source: wgpu::ShaderSource::Wgsl(include_str!("compose.wgsl").into()),
        });
        let pass_mod = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("passes"),
            source: wgpu::ShaderSource::Wgsl(include_str!("passes.wgsl").into()),
        });
        use wgpu::TextureViewDimension::{D2, D3};
        let [s4, u5] = other_entries(4);
        let layer_bgl = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("layer"),
            entries: &[tex_entry(0, D2), tex_entry(1, D2), tex_entry(2, D2), tex_entry(3, D3), s4, u5],
        });
        let [s2, u3] = other_entries(2);
        let pass_bgl = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pass"),
            entries: &[tex_entry(0, D2), tex_entry(1, D2), s2, u3],
        });
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let dummy = |dim: wgpu::TextureDimension, format| {
            d.create_texture(&wgpu::TextureDescriptor {
                label: Some("dummy"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: dim,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default())
        };
        Compositor {
            gpu: gpu.clone(),
            layer_pipe: pipeline(gpu, &layer_bgl, &layer_mod, "fs_layer", CANVAS),
            resample: pipeline(gpu, &pass_bgl, &pass_mod, "fs_resample", CANVAS),
            blur: pipeline(gpu, &pass_bgl, &pass_mod, "fs_blur", CANVAS),
            region: pipeline(gpu, &pass_bgl, &pass_mod, "fs_region", CANVAS),
            bright: pipeline(gpu, &pass_bgl, &pass_mod, "fs_bright", CANVAS),
            out: pipeline(gpu, &pass_bgl, &pass_mod, "fs_out", OUT),
            y_pipe: pipeline(gpu, &pass_bgl, &pass_mod, "fs_y", wgpu::TextureFormat::R8Unorm),
            uv_pipe: pipeline(gpu, &pass_bgl, &pass_mod, "fs_uv", wgpu::TextureFormat::Rg8Unorm),
            mip: [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::R8Unorm, wgpu::TextureFormat::Rg8Unorm, CANVAS]
                .into_iter()
                .map(|f| (f, pipeline(gpu, &pass_bgl, &pass_mod, "fs_resample", f)))
                .collect(),
            layer_bgl,
            pass_bgl,
            sampler,
            dummy2d: dummy(wgpu::TextureDimension::D2, wgpu::TextureFormat::Rgba8Unorm),
            dummy3d: dummy(wgpu::TextureDimension::D3, wgpu::TextureFormat::Rgba16Float),
            cache: HashMap::new(),
            last: None,
        }
    }

    fn tex(&mut self, key: &'static str, w: u32, h: u32, format: wgpu::TextureFormat) -> (wgpu::Texture, wgpu::TextureView) {
        let gpu = &self.gpu;
        self.cache
            .entry((key, w, h))
            .or_insert_with(|| {
                let t = gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(key),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                });
                let v = t.create_view(&Default::default());
                (t, v)
            })
            .clone()
    }
    fn view(&mut self, key: &'static str, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::TextureView {
        self.tex(key, w, h, format).1
    }

    fn draw(&self, enc: &mut wgpu::CommandEncoder, pipe: &wgpu::RenderPipeline, bg: &wgpu::BindGroup, target: &wgpu::TextureView) {
        let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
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
        rp.set_bind_group(0, bg, &[]);
        rp.draw(0..3, 0..1);
    }

    fn clear(enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, c: [f32; 4]) {
        let c = premul(c);
        enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: c[0] as f64, g: c[1] as f64, b: c[2] as f64, a: c[3] as f64 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }

    fn pass(&self, enc: &mut wgpu::CommandEncoder, pipe: &wgpu::RenderPipeline, a: &wgpu::TextureView, b: Option<&wgpu::TextureView>, u: PassU, target: &wgpu::TextureView) {
        let buf = self.gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(&u),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bg = self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pass_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(a) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(b.unwrap_or(&self.dummy2d)) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: buf.as_entire_binding() },
            ],
        });
        self.draw(enc, pipe, &bg, target);
    }

    fn blur(&mut self, enc: &mut wgpu::CommandEncoder, src: &wgpu::TextureView, w: u32, h: u32, sigma: f32) -> (wgpu::Texture, wgpu::TextureView) {
        const DOWN: [&str; 8] = ["down0", "down1", "down2", "down3", "down4", "down5", "down6", "down7"];
        let (mut cur, mut cw, mut ch, mut s) = (src.clone(), w, h, sigma);
        for key in DOWN {
            if s <= 3.0 || cw <= 8 || ch <= 8 {
                break;
            }
            let (nw, nh) = (cw.div_ceil(2), ch.div_ceil(2));
            let dst = self.view(key, nw, nh, CANVAS);
            let u = PassU { v: [[nw as f32, nh as f32, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4]] };
            self.pass(enc, &self.resample, &cur, None, u, &dst);
            (cur, cw, ch, s) = (dst, nw, nh, s * nw as f32 / cw as f32);
        }
        let radius = (3.0 * s).ceil().max(1.0);
        let hview = self.view("blur_h", cw, ch, CANVAS);
        let v = self.tex("blur_v", cw, ch, CANVAS);
        let size = [cw as f32, ch as f32];
        let mk = |dx: f32, dy: f32| PassU { v: [[size[0], size[1], dx, dy], [s, radius, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4]] };
        self.pass(enc, &self.blur, &cur, None, mk(1.0 / size[0], 0.0), &hview);
        self.pass(enc, &self.blur, &hview, None, mk(0.0, 1.0 / size[1]), &v.1);
        v
    }

    pub fn render(&mut self, frame: &Frame) -> Result<()> {
        let mut b = self.begin(frame.width, frame.height, &frame.background, frame.seed)?;
        for l in &frame.layers {
            b.layer(l);
        }
        b.finish();
        Ok(())
    }

    pub fn begin<'c>(&'c mut self, w: u32, h: u32, background: &Background, seed: u32) -> Result<FrameBuilder<'c>> {
        let max = self.gpu.device.limits().max_texture_dimension_2d;
        if w == 0 || h == 0 || w > max || h > max {
            return err(format!("画布大小 {w}×{h} 不行（1–{max}）"));
        }
        let canvases = [self.view("canvas_a", w, h, CANVAS), self.view("canvas_b", w, h, CANVAS)];
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        let mut cur = 0usize;
        match background {
            Background::Color(c) => Self::clear(&mut enc, &canvases[0], *c),
            Background::Image { .. } => {
                Self::clear(&mut enc, &canvases[0], [0.0; 4]);
                let l = background_layer(background, w, h);
                self.draw_layer(&mut enc, &l, seed, &canvases, &mut cur, (w, h));
            }
        }
        Ok(FrameBuilder { c: self, enc, size: (w, h), seed, cur, canvases })
    }

    fn draw_backdrop(&mut self, enc: &mut wgpu::CommandEncoder, l: &Layer, src: &wgpu::TextureView, dst: &wgpu::TextureView, target: &wgpu::TextureView, (w, h): (u32, u32)) {
        let (t, v) = self.blur(enc, src, w, h, l.look.backdrop_blur.min(w.max(h) as f32));
        let img = Image::wrap(t, v);
        let glass = Layer { source: Source::Image(&img), ..l.clone() };
        self.layer(enc, &glass, 0, dst, target);
    }

    fn draw_layer(&mut self, enc: &mut wgpu::CommandEncoder, l: &Layer, seed: u32, pair: &[wgpu::TextureView; 2], cur: &mut usize, (w, h): (u32, u32)) {
        if l.opacity <= 0.0 || l.size[0] <= 0.0 || l.size[1] <= 0.0 {
            return;
        }
        if l.look.fill.is_some() || l.look.shadow.is_some() || l.look.backdrop_blur > 0.3 {
            let mut front = l.clone();
            if let Some(fill) = front.look.fill.take() {
                let mut under = background_layer(&fill, w, h);
                if matches!(fill, Background::Image { .. }) {
                    under.scale = [1.12; 2];
                    under.blur *= 1.12;
                    under.adjust.brightness = (under.adjust.brightness + 1.0) * 0.72 - 1.0;
                    under.adjust.saturation = (under.adjust.saturation + 1.0) * 1.15 - 1.0;
                }
                under.opacity = l.opacity;
                self.draw_layer(enc, &under, seed, pair, cur, (w, h));
            }
            if l.look.backdrop_blur > 0.3 {
                self.draw_backdrop(enc, &front, &pair[*cur], &pair[*cur], &pair[1 - *cur], (w, h));
                *cur = 1 - *cur;
            }
            front.look.backdrop_blur = 0.0;
            if let Some(s) = front.look.shadow.take().filter(|s| s.color.0[3] > 0) {
                let mut shadow = front.clone();
                let (m, _) = l.forward();
                shadow.center[0] += m[0] * s.x as f32 + m[1] * s.y as f32;
                shadow.center[1] += m[2] * s.x as f32 + m[3] * s.y as f32;
                shadow.look.ink[7] = crate::core_adapter::color(s.color);
                shadow.blur = (s.blur as f32 * l.scale[0].abs().min(l.scale[1].abs())).hypot(l.blur).min(w.max(h) as f32);
                shadow.glow = 0.0;
                shadow.blend = BlendMode::Normal;
                shadow.regions.clear();
                self.draw_layer(enc, &shadow, seed, pair, cur, (w, h));
            }
            self.draw_layer(enc, &front, seed, pair, cur, (w, h));
            return;
        }
        if l.glow > 0.3 {
            self.draw_layer(enc, &Layer { glow: 0.0, ..l.clone() }, seed, pair, cur, (w, h));
            let inner_pair = [self.view("glow_a", w, h, CANVAS), self.view("glow_b", w, h, CANVAS)];
            Self::clear(enc, &inner_pair[0], [0.0; 4]);
            let inner = Layer { glow: 0.0, opacity: 1.0, blend: BlendMode::Normal, ..l.clone() };
            let mut c = 0;
            self.draw_layer(enc, &inner, seed, &inner_pair, &mut c, (w, h));
            let bright = self.view("glow_bright", w, h, CANVAS);
            self.pass(enc, &self.bright, &inner_pair[c], None, PassU::default(), &bright);
            let (t, v) = self.blur(enc, &bright, w, h, l.glow);
            self.overlay(enc, &t, &v, 0.85 * l.opacity, BlendMode::Add, pair, cur, (w, h));
            return;
        }
        if l.blur > 0.3 {
            let inner_pair = [self.view("lblur_a", w, h, CANVAS), self.view("lblur_b", w, h, CANVAS)];
            Self::clear(enc, &inner_pair[0], [0.0; 4]);
            let inner = Layer { blur: 0.0, opacity: 1.0, blend: BlendMode::Normal, ..l.clone() };
            let mut c = 0;
            self.draw_layer(enc, &inner, seed, &inner_pair, &mut c, (w, h));
            let (t, v) = self.blur(enc, &inner_pair[c], w, h, l.blur);
            self.overlay(enc, &t, &v, l.opacity, l.blend, pair, cur, (w, h));
            return;
        }
        self.layer(enc, l, seed, &pair[*cur], &pair[1 - *cur]);
        *cur = 1 - *cur;
        for r in &l.regions {
            if matches!(r.kind, RegionKind::Blur(s) if s <= 0.3) {
                continue;
            }
            let blurred = match r.kind {
                RegionKind::Blur(s) => Some(self.blur(enc, &pair[*cur], w, h, s).1),
                _ => None,
            };
            let u = region_uniform(l, r, w, h);
            self.pass(enc, &self.region, &pair[*cur], blurred.as_ref(), u, &pair[1 - *cur]);
            *cur = 1 - *cur;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn overlay(&mut self, enc: &mut wgpu::CommandEncoder, t: &wgpu::Texture, v: &wgpu::TextureView, opacity: f32, blend: BlendMode, pair: &[wgpu::TextureView; 2], cur: &mut usize, (w, h): (u32, u32)) {
        let img = Image::wrap(t.clone(), v.clone());
        let mut l = Layer::new(Source::Image(&img), [w as f32, h as f32], [w as f32 / 2.0, h as f32 / 2.0]);
        l.opacity = opacity;
        l.blend = blend;
        self.layer(enc, &l, 0, &pair[*cur], &pair[1 - *cur]);
        *cur = 1 - *cur;
    }

    fn layer(&self, enc: &mut wgpu::CommandEncoder, l: &Layer, seed: u32, backdrop: &wgpu::TextureView, target: &wgpu::TextureView) {
        let (img, u) = layer_uniform(l, seed);
        if let Some(i) = img {
            if (u.v[19][1] > 0.01 || u.v[25][0] + u.v[25][1] > 0.0) && i.mips_dirty.load(std::sync::atomic::Ordering::Relaxed) {
                for p in &i.planes {
                    let Some(pipe) = self.mip.get(&p.texture.format()) else { continue };
                    for k in 1..p.levels.len() {
                        let size = p.texture.size().mip_level_size(k as u32, wgpu::TextureDimension::D2);
                        let u = PassU { v: [[size.width as f32, size.height as f32, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4]] };
                        self.pass(enc, pipe, &p.levels[k - 1], None, u, &p.levels[k]);
                    }
                }
                i.mips_dirty.store(false, std::sync::atomic::Ordering::Relaxed);
            }
        }
        let buf = self.gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(&u),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let t0 = img.map(|i| &i.planes[0].view).unwrap_or(&self.dummy2d);
        let t1 = img.and_then(|i| i.planes.get(1)).map(|p| &p.view).unwrap_or(&self.dummy2d);
        let lut = l.lut.map(|(x, _)| &x.view).unwrap_or(&self.dummy3d);
        let bg = self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layer_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(t0) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(t1) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(backdrop) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(lut) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 5, resource: buf.as_entire_binding() },
            ],
        });
        self.draw(enc, &self.layer_pipe, &bg, target);
    }

    pub fn output(&self) -> Option<&wgpu::Texture> {
        let (_, w, h) = self.last.as_ref()?;
        self.cache.get(&("out", *w, *h)).map(|t| &t.0)
    }

    pub fn read_rgba(&mut self) -> Result<Vec<u8>> {
        let Some((_, w, h)) = self.last.clone() else { return err("还没画过任何一帧") };
        let t = self.cache[&("out", w, h)].0.clone();
        self.read_texture(&t, w, h, 4)
    }

    pub fn read_nv12(&mut self) -> Result<Vec<u8>> {
        let Some((canvas, w, h)) = self.last.clone() else { return err("还没画过任何一帧") };
        if !w.is_multiple_of(2) || !h.is_multiple_of(2) {
            return err(format!("NV12 要求宽高是偶数，现在是 {w}×{h}"));
        }
        let yv = self.view("nv12_y", w, h, wgpu::TextureFormat::R8Unorm);
        let uvv = self.view("nv12_uv", w / 2, h / 2, wgpu::TextureFormat::Rg8Unorm);
        let (kr, kb) = (0.2126f32, 0.0722f32);
        let kg = 1.0 - kr - kb;
        let ys = 219.0 / 255.0;
        let cs = 224.0 / 255.0;
        let u = PassU {
            v: [
                [kr * ys, kg * ys, kb * ys, 16.0 / 255.0],
                [-kr / (2.0 * (1.0 - kb)) * cs, -kg / (2.0 * (1.0 - kb)) * cs, 0.5 * cs, 128.0 / 255.0],
                [0.5 * cs, -kg / (2.0 * (1.0 - kr)) * cs, -kb / (2.0 * (1.0 - kr)) * cs, 128.0 / 255.0],
                [0.0; 4],
                [0.0; 4],
                [0.0; 4],
            ],
        };
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.pass(&mut enc, &self.y_pipe, &canvas, None, u, &yv);
        self.pass(&mut enc, &self.uv_pipe, &canvas, None, u, &uvv);
        self.gpu.queue.submit([enc.finish()]);
        let yt = self.cache[&("nv12_y", w, h)].0.clone();
        let uvt = self.cache[&("nv12_uv", w / 2, h / 2)].0.clone();
        let mut out = self.read_texture(&yt, w, h, 1)?;
        out.extend(self.read_texture(&uvt, w / 2, h / 2, 2)?);
        Ok(out)
    }

    fn read_texture(&mut self, t: &wgpu::Texture, w: u32, h: u32, bpp: u32) -> Result<Vec<u8>> {
        let row = w * bpp;
        let padded = row.div_ceil(256) * 256;
        let buf = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (padded * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            t.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.gpu.queue.submit([enc.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buf.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r);
        });
        self.gpu.device.poll(wgpu::PollType::wait_indefinitely()).or_else(|e| err(format!("等显卡出错：{e}")))?;
        rx.recv().or_else(|_| err("读回画面失败"))?.or_else(|e| err(format!("读回画面失败：{e}")))?;
        let data = buf.get_mapped_range(..).or_else(|e| err(format!("读回画面失败：{e:?}")))?;
        let mut out = Vec::with_capacity((row * h) as usize);
        for y in 0..h as usize {
            out.extend_from_slice(&data[y * padded as usize..y * padded as usize + row as usize]);
        }
        Ok(out)
    }
}

fn blend_index(b: BlendMode) -> f32 {
    use BlendMode::*;
    (match b {
        Normal => 0,
        Multiply => 1,
        Screen => 2,
        Overlay => 3,
        Darken => 4,
        Lighten => 5,
        ColorDodge => 6,
        ColorBurn => 7,
        HardLight => 8,
        SoftLight => 9,
        Difference => 10,
        Exclusion => 11,
        Add => 12,
        Hue => 13,
        Saturation => 14,
        Color => 15,
        Luminosity => 16,
    }) as f32
}

fn star_points() -> Vec<[f32; 2]> {
    (0..10)
        .map(|k| {
            let a = (-90.0 + k as f32 * 36.0).to_radians();
            let r = if k % 2 == 1 { 0.382 } else { 1.0 };
            [r * a.cos(), r * a.sin()]
        })
        .collect()
}

fn heart_points() -> Vec<[f32; 2]> {
    const SEGS: [[f32; 6]; 6] = [
        [-0.55, 0.62, -1.0, 0.22, -1.0, -0.32],
        [-1.0, -0.72, -0.72, -1.0, -0.45, -1.0],
        [-0.22, -1.0, -0.06, -0.86, 0.0, -0.68],
        [0.06, -0.86, 0.22, -1.0, 0.45, -1.0],
        [0.72, -1.0, 1.0, -0.72, 1.0, -0.32],
        [1.0, 0.22, 0.55, 0.62, 0.0, 1.0],
    ];
    let mut p0 = [0.0f32, 1.0];
    let mut out = Vec::new();
    for s in SEGS {
        let (p1, p2, p3) = ([s[0], s[1]], [s[2], s[3]], [s[4], s[5]]);
        for i in 1..=10 {
            let t = i as f32 / 10.0;
            let u = 1.0 - t;
            let f = |k: usize| u * u * u * p0[k] + 3.0 * u * u * t * p1[k] + 3.0 * u * t * t * p2[k] + t * t * t * p3[k];
            out.push([f(0), f(1)]);
        }
        p0 = p3;
    }
    out
}

fn layer_uniform<'a>(l: &Layer<'a>, seed: u32) -> (Option<&'a Image>, LayerU) {
    let mut v = [[0.0f32; 4]; 27];
    let mut pts = [[0.0f32; 4]; 32];
    let (m, off) = l.inverse();
    let [bw, bh] = l.size;
    let (hx, hy) = (bw / 2.0, bh / 2.0);
    let short = bw.min(bh);
    let px = l.scale[0].abs().min(l.scale[1].abs()).max(1e-6);
    let (img, kind, color, iw, ih) = match l.source {
        Source::Image(i) => (Some(i), if matches!(i.kind, ImageKind::Nv12 { .. }) { 1.0 } else { 0.0 }, [0.0; 4], i.width as f32, i.height as f32),
        Source::Solid(c) => (None, 2.0, premul(c), bw, bh),
    };
    let fit = if kind == 2.0 { Fit::Fill } else { l.fit };
    let shown = match fit {
        Fit::Fill => [bw, bh],
        Fit::Contain => {
            let s = (bw / iw).min(bh / ih);
            [iw * s, ih * s]
        }
        Fit::Cover => {
            let s = (bw / iw).max(bh / ih);
            [iw * s, ih * s]
        }
    };
    let c = l.crop;
    v[0] = m;
    v[1] = [off[0], off[1], hx, hy];
    v[2] = [-hx + c[0] * bw, -hy + c[1] * bh, hx - c[2] * bw, hy - c[3] * bh];
    let content = if fit == Fit::Contain { [shown[0] / 2.0, shown[1] / 2.0] } else { [hx, hy] };
    let radii = l.look.corner_radii.unwrap_or([l.corner_radius; 4]).map(|r| (r.clamp(0.0, 0.5) * short).max(0.0));
    v[3] = [content[0], content[1], px, radii.into_iter().fold(0.0, f32::max)];
    v[4] = [1.0 / shown[0], 1.0 / shown[1], 0.5, 0.5];
    v[5] = [l.opacity.clamp(0.0, 1.0), blend_index(l.blend), kind, if kind == 1.0 { 0.5 / iw } else { 0.0 }];
    v[6] = color;
    if let Some(Image { kind: ImageKind::Nv12 { matrix, full_range }, .. }) = img {
        let rows = Image::yuv_rows(*matrix, *full_range);
        v[7] = rows[0];
        v[8] = rows[1];
        v[9] = rows[2];
    }
    let a = &l.adjust;
    v[10] = [a.exposure * 2.0, a.temperature, a.tint, a.contrast];
    v[11] = [a.highlights, a.shadows, a.saturation, a.brightness];
    let sharpen = a.sharpen + l.beauty.map_or(0.0, |b| b.sharpen);
    v[12] = [sharpen.clamp(0.0, 1.0), a.vignette.clamp(0.0, 1.0), a.grain.clamp(0.0, 1.0), (seed % 9973) as f32];
    v[13] = [if a.any_tone() { 1.0 } else { 0.0 }, l.lut.map(|x| x.1.clamp(0.0, 1.0)).unwrap_or(0.0), 1.0 / iw, 1.0 / ih];
    if let Some((lut, _)) = l.lut {
        v[14] = [lut.domain_min[0], lut.domain_min[1], lut.domain_min[2], lut.size as f32];
        let span = |k: usize| 1.0 / (lut.domain_max[k] - lut.domain_min[k]);
        v[15] = [span(0), span(1), span(2), 0.0];
    }
    if let Some(mk) = &l.mask {
        let (s, co) = mk.rotation.to_radians().sin_cos();
        let (hw, hh) = (mk.w * bw / short / 2.0, mk.h * bh / short / 2.0);
        let (shape, hh, poly) = match mk.shape {
            MaskShape::Linear => (1.0, hh, None),
            MaskShape::Mirror => (2.0, mk.h / 2.0, None),
            MaskShape::Ellipse => (3.0, hh, None),
            MaskShape::Rect if mk.radius > 0.0 => (5.0, hh, None),
            MaskShape::Rect => (4.0, hh, None),
            MaskShape::Star => (6.0, hh, Some(star_points())),
            MaskShape::Heart => (6.0, hh, Some(heart_points())),
        };
        let n = poly.as_ref().map(|p| p.len()).unwrap_or(0);
        if let Some(p) = poly {
            for (i, q) in p.iter().enumerate() {
                let slot = &mut pts[i / 2];
                slot[(i % 2) * 2] = q[0] * hw;
                slot[(i % 2) * 2 + 1] = q[1] * hh;
            }
        }
        v[16] = [shape, if mk.invert { 1.0 } else { 0.0 }, mk.feather.max(0.0), 1.0 / (short * px)];
        v[17] = [mk.x * bw / short, mk.y * bh / short, co, s];
        v[18] = [hw, hh, mk.radius.max(0.0), n as f32];
        v[19][0] = 1.0 / short;
    }
    let ratio = (iw / (shown[0] * l.scale[0].abs().max(1e-6))).max(ih / (shown[1] * l.scale[1].abs().max(1e-6)));
    let lod = if kind == 2.0 { 0.0 } else { (ratio.max(1.0).log2() - 0.5).max(0.0) };
    v[19][1] = lod;
    v[19][2] = (lod - 1.0).max(0.0);
    if let Some((clip, k)) = l.clip {
        v[20][0] = clip as u32 as f32;
        v[20][1] = k;
    }
    v[20][2] = l.rotate_y.to_radians();
    let (im, io) = content_inverse(l);
    v[21] = im;
    v[22] = [io[0], io[1], 0.0, 0.0];
    if let Some(k) = &l.chroma_key {
        let c = k.color.map(|x| x.clamp(0.0, 1.0));
        let main = if c[1] >= c[0] && c[1] >= c[2] { 1.0 } else if c[2] >= c[0] { 2.0 } else { 0.0 };
        v[23] = [c[0], c[1], c[2], 0.8 * k.tolerance.clamp(0.0, 1.0)];
        v[24] = [0.01 + 0.3 * k.softness.clamp(0.0, 1.0), k.spill.clamp(0.0, 1.0), main, 1.0];
    }
    let (sn, cs) = a.hue.to_radians().sin_cos();
    v[26] = [cs, sn, a.grayscale.clamp(0.0, 1.0), a.invert.clamp(0.0, 1.0)];
    if let (Some(b), true) = (&l.beauty, kind != 2.0) {
        let smooth = b.smooth.clamp(0.0, 1.0);
        let step = (1.5 + 4.0 * smooth) * iw.min(ih) / 1080.0;
        v[25] = [smooth, b.whiten.clamp(0.0, 1.0), step / iw, step / ih];
    }
    v[20][3] = if l.look.backdrop_blur > 0.3 { 1.0 } else { 0.0 };
    (img, LayerU { v, ink: l.look.ink, pts, radii })
}

fn content_inverse(l: &Layer) -> ([f32; 4], [f32; 2]) {
    let Some((off, rot, scale)) = l.content else { return ([1.0, 0.0, 0.0, 1.0], [0.0, 0.0]) };
    let (sn, cs) = rot.to_radians().sin_cos();
    let k = 1.0 / scale.max(1e-6);
    let m = [cs * k, sn * k, -sn * k, cs * k];
    (m, [-(m[0] * off[0] + m[1] * off[1]), -(m[2] * off[0] + m[3] * off[1])])
}

fn then(a: ([f32; 4], [f32; 2]), b: ([f32; 4], [f32; 2])) -> ([f32; 4], [f32; 2]) {
    let (am, ao) = a;
    let (bm, bo) = b;
    let m = [bm[0] * am[0] + bm[1] * am[2], bm[0] * am[1] + bm[1] * am[3], bm[2] * am[0] + bm[3] * am[2], bm[2] * am[1] + bm[3] * am[3]];
    (m, [bm[0] * ao[0] + bm[1] * ao[1] + bo[0], bm[2] * ao[0] + bm[3] * ao[1] + bo[1]])
}

fn invert((m, o): ([f32; 4], [f32; 2])) -> ([f32; 4], [f32; 2]) {
    let det = m[0] * m[3] - m[1] * m[2];
    let f = [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det];
    (f, [-(f[0] * o[0] + f[1] * o[1]), -(f[2] * o[0] + f[3] * o[1])])
}

fn region_uniform(l: &Layer, r: &crate::Region, w: u32, h: u32) -> PassU {
    let (m, o) = then(l.inverse(), content_inverse(l));
    let (f, fo) = invert((m, o));
    let [bw, bh] = l.size;
    let px = l.scale[0].abs().min(l.scale[1].abs()).max(1e-6) * l.content.map_or(1.0, |c| c.2);
    let [x, y, rw, rh] = r.rect;
    let (kind, cell) = match r.kind {
        RegionKind::Mosaic(c) => (0.0, c.max(1.0)),
        RegionKind::Blur(_) => (1.0, 1.0),
    };
    PassU {
        v: [
            m,
            [o[0], o[1], w as f32, h as f32],
            f,
            [fo[0], fo[1], px, r.feather.max(0.0) * bw.min(bh)],
            [(x + rw / 2.0 - 0.5) * bw, (y + rh / 2.0 - 0.5) * bh, rw * bw / 2.0, rh * bh / 2.0],
            [if r.ellipse { 1.0 } else { 0.0 }, kind, cell, 0.0],
        ],
    }
}

pub struct FrameBuilder<'c> {
    c: &'c mut Compositor,
    enc: wgpu::CommandEncoder,
    size: (u32, u32),
    seed: u32,
    cur: usize,
    canvases: [wgpu::TextureView; 2],
}

impl FrameBuilder<'_> {
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn layer(&mut self, l: &Layer) {
        let pair = self.canvases.clone();
        self.c.draw_layer(&mut self.enc, l, self.seed, &pair, &mut self.cur, self.size);
    }

    pub fn apply(&mut self, f: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::TextureView, &wgpu::TextureView)) {
        let (a, b) = (self.canvases[self.cur].clone(), self.canvases[1 - self.cur].clone());
        f(&mut self.enc, &a, &b);
        self.cur = 1 - self.cur;
    }

    pub fn isolated(&mut self, slot: usize, layers: &[Layer]) -> (wgpu::Texture, wgpu::TextureView) {
        const KEYS: [[&str; 2]; 4] = [["iso0a", "iso0b"], ["iso1a", "iso1b"], ["iso2a", "iso2b"], ["iso3a", "iso3b"]];
        let (w, h) = self.size;
        let k = KEYS[slot.min(3)];
        let ta = self.c.tex(k[0], w, h, CANVAS);
        let tb = self.c.tex(k[1], w, h, CANVAS);
        let pair = [ta.1.clone(), tb.1.clone()];
        Compositor::clear(&mut self.enc, &pair[0], [0.0; 4]);
        let mut cur = 0;
        for l in layers {
            let mut front;
            let l = if slot != 2 && layers.len() == 1 && l.look.fill.is_none() && l.look.backdrop_blur > 0.3 {
                self.c.draw_backdrop(&mut self.enc, l, &self.canvases[self.cur], &pair[0], &pair[1], self.size);
                cur = 1;
                front = l.clone();
                front.look.backdrop_blur = 0.0;
                &front
            } else {
                l
            };
            self.c.draw_layer(&mut self.enc, l, self.seed, &pair, &mut cur, self.size);
        }
        if cur == 0 { ta } else { tb }
    }

    pub fn scratch(&mut self, slot: usize) -> (wgpu::Texture, wgpu::TextureView) {
        const KEYS: [&str; 4] = ["scr0", "scr1", "scr2", "scr3"];
        let (w, h) = self.size;
        self.c.tex(KEYS[slot.min(3)], w, h, CANVAS)
    }

    pub fn encoder(&mut self) -> &mut wgpu::CommandEncoder {
        &mut self.enc
    }

    pub fn overlay(&mut self, t: &wgpu::Texture, v: &wgpu::TextureView, opacity: f32, blend: BlendMode) {
        let pair = self.canvases.clone();
        self.c.overlay(&mut self.enc, t, v, opacity, blend, &pair, &mut self.cur, self.size);
    }

    pub fn finish(self) {
        let (w, h) = self.size;
        let FrameBuilder { c, mut enc, cur, canvases, .. } = self;
        let out = c.view("out", w, h, OUT);
        c.pass(&mut enc, &c.out, &canvases[cur], None, PassU::default(), &out);
        c.gpu.queue.submit([enc.finish()]);
        c.last = Some((canvases[cur].clone(), w, h));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_fit_uniform_slots() {
        assert!(heart_points().len() <= 64 && star_points().len() <= 64);
        let h = heart_points();
        assert!((h.last().unwrap()[1] - 1.0).abs() < 1e-6, "心形回到尖上");
        assert_eq!(std::mem::size_of::<LayerU>() % 16, 0);
    }
}
