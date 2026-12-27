
use crate::{err, Result};

#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    pub fn new() -> Result<Gpu> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
            ..Default::default()
        }))
        .or_else(|e| err(format!("找不到能用的显卡：{e}")))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("yunxin-render"),
            required_features: wgpu::Features::empty(),
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .or_else(|e| err(format!("打开显卡失败：{e}")))?;
        Ok(Gpu { device, queue })
    }

    pub fn from_device(device: wgpu::Device, queue: wgpu::Queue) -> Gpu {
        Gpu { device, queue }
    }

}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum YuvMatrix {
    #[default]
    Bt709,
    Bt601,
    Bt2020,
}
impl YuvMatrix {
    pub fn weights(self) -> (f32, f32) {
        match self {
            YuvMatrix::Bt709 => (0.2126, 0.0722),
            YuvMatrix::Bt601 => (0.299, 0.114),
            YuvMatrix::Bt2020 => (0.2627, 0.0593),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageKind {
    Rgba,
    Nv12 { matrix: YuvMatrix, full_range: bool },
}

pub(crate) struct Plane {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub levels: Vec<wgpu::TextureView>,
}

pub struct Image {
    pub width: u32,
    pub height: u32,
    pub kind: ImageKind,
    pub(crate) planes: Vec<Plane>,
    pub(crate) mips_dirty: std::sync::atomic::AtomicBool,
}

fn plane(gpu: &Gpu, w: u32, h: u32, format: wgpu::TextureFormat, label: &str) -> Plane {
    let count = 32 - w.max(h).max(1).leading_zeros();
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let levels = (0..count)
        .map(|i| texture.create_view(&wgpu::TextureViewDescriptor { base_mip_level: i, mip_level_count: Some(1), ..Default::default() }))
        .collect();
    Plane { view: texture.create_view(&Default::default()), texture, levels }
}

fn write(gpu: &Gpu, t: &wgpu::Texture, w: u32, h: u32, bpp: u32, data: &[u8]) {
    gpu.queue.write_texture(
        t.as_image_copy(),
        data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * bpp), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
}

impl Image {
    pub fn from_rgba8(gpu: &Gpu, width: u32, height: u32, data: &[u8], premultiplied: bool) -> Image {
        let p = plane(gpu, width, height, wgpu::TextureFormat::Rgba8Unorm, "rgba");
        let img = Image { width, height, kind: ImageKind::Rgba, planes: vec![p], mips_dirty: true.into() };
        img.write_rgba8(gpu, data, premultiplied);
        img
    }

    pub fn write_rgba8(&self, gpu: &Gpu, data: &[u8], premultiplied: bool) {
        assert_eq!(data.len(), (self.width * self.height * 4) as usize, "RGBA 数据长度不对");
        let t = &self.planes[0].texture;
        if premultiplied || data.chunks_exact(4).all(|p| p[3] == 255) {
            write(gpu, t, self.width, self.height, 4, data);
        } else {
            let mut v = data.to_vec();
            for p in v.chunks_exact_mut(4) {
                let a = p[3] as u32;
                for c in &mut p[..3] {
                    *c = ((*c as u32 * a + 127) / 255) as u8;
                }
            }
            write(gpu, t, self.width, self.height, 4, &v);
        }
        self.mips_dirty.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn from_nv12(gpu: &Gpu, width: u32, height: u32, data: &[u8], matrix: YuvMatrix, full_range: bool) -> Result<Image> {
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return err(format!("NV12 的宽高要是偶数，现在是 {width}×{height}"));
        }
        let y = plane(gpu, width, height, wgpu::TextureFormat::R8Unorm, "nv12-y");
        let uv = plane(gpu, width / 2, height / 2, wgpu::TextureFormat::Rg8Unorm, "nv12-uv");
        let img = Image { width, height, kind: ImageKind::Nv12 { matrix, full_range }, planes: vec![y, uv], mips_dirty: true.into() };
        img.write_nv12(gpu, data)?;
        Ok(img)
    }

    pub fn write_nv12(&self, gpu: &Gpu, data: &[u8]) -> Result<()> {
        let (w, h) = (self.width, self.height);
        let ylen = (w * h) as usize;
        if data.len() != ylen * 3 / 2 {
            return err(format!("NV12 数据长度 {} 不对，{w}×{h} 应该是 {}", data.len(), ylen * 3 / 2));
        }
        if self.planes.len() != 2 {
            return err("这张图不是 NV12");
        }
        write(gpu, &self.planes[0].texture, w, h, 1, &data[..ylen]);
        write(gpu, &self.planes[1].texture, w / 2, h / 2, 2, &data[ylen..]);
        self.mips_dirty.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    pub fn from_texture(texture: wgpu::Texture) -> Image {
        let renderable = texture.usage().contains(wgpu::TextureUsages::RENDER_ATTACHMENT);
        let levels = if renderable {
            (0..texture.mip_level_count())
                .map(|i| texture.create_view(&wgpu::TextureViewDescriptor { base_mip_level: i, mip_level_count: Some(1), ..Default::default() }))
                .collect()
        } else {
            Vec::new()
        };
        let (width, height) = (texture.width(), texture.height());
        let p = Plane { view: texture.create_view(&Default::default()), texture, levels };
        Image { width, height, kind: ImageKind::Rgba, planes: vec![p], mips_dirty: true.into() }
    }

    pub(crate) fn wrap(texture: wgpu::Texture, view: wgpu::TextureView) -> Image {
        let (width, height) = (texture.width(), texture.height());
        Image { width, height, kind: ImageKind::Rgba, planes: vec![Plane { texture, view, levels: Vec::new() }], mips_dirty: false.into() }
    }

    pub fn mark_changed(&self) {
        self.mips_dirty.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn texture(&self) -> &wgpu::Texture {
        &self.planes[0].texture
    }

    pub(crate) fn yuv_rows(matrix: YuvMatrix, full_range: bool) -> [[f32; 4]; 3] {
        let (kr, kb) = matrix.weights();
        let kg = 1.0 - kr - kb;
        let (ys, yo, cs, co) = if full_range {
            (1.0, 0.0, 1.0, -128.0 / 255.0)
        } else {
            (255.0 / 219.0, -16.0 / 219.0, 255.0 / 224.0, -128.0 / 224.0)
        };
        let rv = 2.0 * (1.0 - kr);
        let bu = 2.0 * (1.0 - kb);
        let gu = -kb * bu / kg;
        let gv = -kr * rv / kg;
        [
            [ys, 0.0, rv * cs, yo + rv * co],
            [ys, gu * cs, gv * cs, yo + (gu + gv) * co],
            [ys, bu * cs, 0.0, yo + bu * co],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuv_limited_black_white_grey() {
        let m = Image::yuv_rows(YuvMatrix::Bt709, false);
        let rgb = |y: f32, u: f32, v: f32| m.map(|r| r[0] * y / 255.0 + r[1] * u / 255.0 + r[2] * v / 255.0 + r[3]);
        for (y, want) in [(16.0, 0.0), (235.0, 1.0), (125.5, 0.5)] {
            for c in rgb(y, 128.0, 128.0) {
                assert!((c - want).abs() < 1e-5, "Y={y} → {c}");
            }
        }
        let r = rgb(63.0, 102.0, 240.0);
        assert!((r[0] - 1.0).abs() < 0.01 && r[1].abs() < 0.01 && r[2].abs() < 0.01, "{r:?}");
    }
}
