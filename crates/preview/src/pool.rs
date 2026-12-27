
use crate::Frame;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

const KEEP: usize = 16;

type Free = Mutex<Vec<wgpu::Texture>>;

#[derive(Clone, Default)]
pub struct TexturePool {
    free: Arc<Free>,
    made: Arc<AtomicUsize>,
}

#[derive(Debug)]
pub(crate) struct Lease {
    tex: wgpu::Texture,
    home: Weak<Free>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(free) = self.home.upgrade() {
            let mut f = free.lock().unwrap_or_else(|e| e.into_inner());
            if f.len() < KEEP {
                f.push(self.tex.clone());
            }
        }
    }
}

impl TexturePool {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn frame(&self, device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat) -> Frame {
        let reuse = {
            let mut f = self.free.lock().unwrap_or_else(|e| e.into_inner());
            f.retain(|t| t.width() == w && t.height() == h && t.format() == format);
            f.pop()
        };
        let tex = reuse.unwrap_or_else(|| {
            self.made.fetch_add(1, Ordering::Relaxed);
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("preview-frame"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        });
        let lease = Arc::new(Lease { tex: tex.clone(), home: Arc::downgrade(&self.free) });
        Frame { lease: Some(lease), ..Frame::from_texture(tex) }
    }

    pub fn created(&self) -> usize {
        self.made.load(Ordering::Relaxed)
    }

    pub fn idle(&self) -> usize {
        self.free.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GpuContext;

    #[test]
    fn reuses_after_drop_and_drops_old_sizes() {
        let Ok(g) = GpuContext::new() else { return };
        let pool = TexturePool::new();
        let fmt = wgpu::TextureFormat::Rgba8Unorm;
        let a = pool.frame(&g.device, 64, 32, fmt);
        let a2 = a.clone();
        drop(a);
        assert_eq!(pool.idle(), 0, "还有 clone 在用，不能还");
        drop(a2);
        assert_eq!(pool.idle(), 1);
        for _ in 0..100 {
            let f = pool.frame(&g.device, 64, 32, fmt);
            assert_eq!((f.width, f.height), (64, 32));
        }
        assert_eq!(pool.created(), 1, "一直在用同一张");
        let _b = pool.frame(&g.device, 32, 32, fmt);
        assert_eq!((pool.created(), pool.idle()), (2, 0), "换尺寸：旧的释放、新建一张");
    }
}
