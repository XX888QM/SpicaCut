
use crate::gpu::Blit;
use crate::{Frame, FrameSink, GpuContext, Us};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSView, NSWindowOcclusionState, NSWindowOrderingMode};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_graphics::CGColor;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_io_surface::{kIOSurfaceBytesPerElement, kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth, IOSurfaceLockOptions, IOSurfaceRef};
use objc2_quartz_core::{kCAGravityResizeAspect, CAAutoresizingMask, CALayer, CAMetalLayer, CATransaction};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub struct NativeSurface {
    view: ManuallyDrop<Retained<NSView>>,
    webview: Retained<NSView>,
    layer: Retained<CALayer>,
    pool: Mutex<Pool>,
    gpu: Option<Mutex<GpuOut>>,
    view_visible: AtomicBool,
    window_visible: AtomicBool,
    want: AtomicU64,
}

struct GpuOut {
    ctx: GpuContext,
    metal: Retained<CAMetalLayer>,
    surface: wgpu::Surface<'static>,
    format: wgpu::TextureFormat,
    blit: Blit,
    size: (u32, u32),
    want: (u32, u32),
    active: bool,
}

#[derive(Default)]
struct Pool {
    size: (u32, u32),
    surfaces: Vec<CFRetained<IOSurfaceRef>>,
    next: usize,
}

unsafe impl Send for NativeSurface {}
unsafe impl Sync for NativeSurface {}

fn main_thread() -> Result<MainThreadMarker, String> {
    MainThreadMarker::new().ok_or_else(|| "要在主线程调用（Tauri 用 run_on_main_thread）".to_string())
}

fn pack_size(s: (u32, u32)) -> u64 {
    ((s.0 as u64) << 32) | (s.1 as u64)
}

fn unpack_size(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}

fn window_is_visible(webview: &NSView) -> bool {
    webview.window().is_some_and(|w| {
        w.isVisible()
            && !w.isMiniaturized()
            && w.occlusionState().contains(NSWindowOcclusionState::Visible)
    })
}

impl NativeSurface {
    pub unsafe fn attach(webview: *mut c_void, above: bool, gpu: Option<&GpuContext>) -> Result<Arc<NativeSurface>, String> {
        let mtm = main_thread()?;
        let webview: Retained<NSView> = Retained::retain(webview.cast()).ok_or("webview 指针是空的")?;
        let parent = webview.superview().ok_or("webview 还没放进窗口")?;
        let layer = CALayer::new();
        layer.setContentsGravity(kCAGravityResizeAspect);
        layer.setBackgroundColor(Some(&CGColor::new_generic_rgb(0.0, 0.0, 0.0, 1.0)));
        let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0)));
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        view.setHidden(true);
        let order = if above { NSWindowOrderingMode::Above } else { NSWindowOrderingMode::Below };
        parent.addSubview_positioned_relativeTo(&view, order, Some(&webview));
        let win_vis = window_is_visible(&webview);
        let gpu = match gpu {
            Some(ctx) => Some(Mutex::new(GpuOut::new(ctx, &layer)?)),
            None => None,
        };
        Ok(Arc::new(NativeSurface {
            view: ManuallyDrop::new(view),
            webview,
            layer,
            pool: Mutex::new(Pool::default()),
            gpu,
            view_visible: AtomicBool::new(false),
            window_visible: AtomicBool::new(win_vis),
            want: AtomicU64::new(0),
        }))
    }

    pub fn set_rect(&self, x: f64, y: f64, w: f64, h: f64, viewport_h: f64) -> Result<bool, String> {
        main_thread()?;
        let visible = w > 0.0 && h > 0.0;
        let win_vis = window_is_visible(&self.webview);
        let b = self.webview.bounds();
        let y = if self.webview.isFlipped() { b.size.height - viewport_h + y } else { viewport_h - y - h };
        let local = NSRect::new(NSPoint::new(x, y), NSSize::new(w.max(0.0), h.max(0.0)));
        let parent = unsafe { self.webview.superview() };
        let r = self.webview.convertRect_toView(local, parent.as_deref());
        let (want, scale) = if visible {
            let px = self.view.convertSizeToBacking(NSSize::new(w, h));
            let ww = (px.width.round() as u32).max(1);
            let hh = (px.height.round() as u32).max(1);
            ((ww, hh), (px.width / w).max(1.0))
        } else {
            ((0, 0), 1.0)
        };
        if !visible {
            self.view_visible.store(false, Ordering::Release);
            self.want.store(0, Ordering::Release);
            self.window_visible.store(win_vis, Ordering::Release);
        }
        if let Some(g) = &self.gpu {
            let mut g = g.lock().unwrap();
            g.want = want;
            if visible {
                g.metal.setContentsScale(scale);
            }
        }
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.view.setFrame(r);
        self.view.setHidden(!visible);
        if let Some(g) = &self.gpu {
            let g = g.lock().unwrap();
            g.metal.setFrame(self.layer.bounds());
        }
        CATransaction::commit();
        if !visible {
            return Ok(false);
        }
        let packed = pack_size(want);
        let prev_want = self.want.swap(packed, Ordering::AcqRel);
        let prev_view = self.view_visible.swap(true, Ordering::AcqRel);
        let prev_win = self.window_visible.swap(win_vis, Ordering::AcqRel);
        Ok(!prev_view || (!prev_win && win_vis) || prev_want != packed)
    }

    pub fn set_visible(&self, on: bool) -> Result<bool, String> {
        main_thread()?;
        let win_vis = window_is_visible(&self.webview);
        let has_size = unpack_size(self.want.load(Ordering::Acquire)) != (0, 0);
        let visible = on && has_size;
        if !visible {
            self.view_visible.store(false, Ordering::Release);
            self.window_visible.store(win_vis, Ordering::Release);
            self.view.setHidden(true);
            return Ok(false);
        }
        self.view.setHidden(false);
        let prev_view = self.view_visible.swap(true, Ordering::AcqRel);
        let prev_win = self.window_visible.swap(win_vis, Ordering::AcqRel);
        Ok(!prev_view || (!prev_win && win_vis))
    }

    fn present_cpu(&self, w: u32, h: u32, bytes: &[u8], is_bgra: bool, opaque: bool) -> bool {
        if w == 0 || h == 0 || bytes.len() < w as usize * h as usize * 4 {
            return false;
        }
        let Some(s) = Self::surface(&mut self.pool.lock().unwrap(), w, h) else {
            return false;
        };
        unsafe {
            s.lock(IOSurfaceLockOptions::empty(), std::ptr::null_mut());
            let stride = s.bytes_per_row();
            let base = s.base_address().as_ptr() as *mut u8;
            for (y, row) in bytes.chunks_exact(w as usize * 4).enumerate().take(h as usize) {
                let dst = std::slice::from_raw_parts_mut(base.add(y * stride), w as usize * 4);
                if is_bgra {
                    if opaque {
                        for (d, p) in dst.chunks_exact_mut(4).zip(row.chunks_exact(4)) {
                            d.copy_from_slice(&[p[0], p[1], p[2], 255]);
                        }
                    } else {
                        dst.copy_from_slice(row);
                    }
                } else if opaque {
                    for (d, p) in dst.chunks_exact_mut(4).zip(row.chunks_exact(4)) {
                        d.copy_from_slice(&[p[2], p[1], p[0], 255]);
                    }
                } else {
                    for (d, p) in dst.chunks_exact_mut(4).zip(row.chunks_exact(4)) {
                        d.copy_from_slice(&[p[2], p[1], p[0], p[3]]);
                    }
                }
            }
            s.unlock(IOSurfaceLockOptions::empty(), std::ptr::null_mut());
            let mut gpu = self.gpu.as_ref().map(|g| g.lock().unwrap());
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            self.layer.setContents(Some(&*(CFRetained::as_ptr(&s).as_ptr() as *const AnyObject)));
            if let Some(g) = gpu.as_deref_mut() {
                g.metal.setHidden(true);
                g.active = false;
            }
            CATransaction::commit();
            CATransaction::flush();
        }
        true
    }

    fn surface(pool: &mut Pool, w: u32, h: u32) -> Option<CFRetained<IOSurfaceRef>> {
        if pool.size != (w, h) {
            pool.surfaces.clear();
            pool.size = (w, h);
        }
        if pool.surfaces.len() < 3 {
            let num = |v: i32| CFNumber::new_i32(v);
            let (kw, kh, kb, kp) = unsafe { (kIOSurfaceWidth, kIOSurfaceHeight, kIOSurfaceBytesPerElement, kIOSurfacePixelFormat) };
            let keys: [&CFString; 4] = [kw, kh, kb, kp];
            let vals = [num(w as i32), num(h as i32), num(4), num(i32::from_be_bytes(*b"BGRA"))];
            let vals: Vec<&CFType> = vals.iter().map(|v| v.as_ref()).collect();
            let keys: Vec<&CFType> = keys.iter().map(|k| k.as_ref()).collect();
            let dict = CFDictionary::<CFType, CFType>::from_slices(&keys, &vals);
            let s = unsafe { IOSurfaceRef::new(dict.as_opaque()) }?;
            pool.surfaces.push(s);
        }
        let k = pool.next % pool.surfaces.len();
        pool.next = pool.next.wrapping_add(1);
        Some(pool.surfaces[k].clone())
    }
}

impl GpuOut {
    fn new(ctx: &GpuContext, root: &CALayer) -> Result<GpuOut, String> {
        let metal = CAMetalLayer::new();
        metal.setAutoresizingMask(CAAutoresizingMask::LayerWidthSizable | CAAutoresizingMask::LayerHeightSizable);
        metal.setFrame(root.bounds());
        metal.setHidden(true);
        root.addSublayer(&metal);
        let surface = unsafe { ctx.instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(Retained::as_ptr(&metal) as *mut c_void)) }.map_err(|e| format!("建 GPU 画面失败：{e}"))?;
        let caps = surface.get_capabilities(&ctx.adapter);
        let format = [wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgba8Unorm].into_iter().find(|f| caps.formats.contains(f)).or(caps.formats.first().copied()).ok_or("这个窗口不支持 GPU 画面")?;
        Ok(GpuOut { blit: Blit::new(&ctx.device, format), ctx: ctx.clone(), metal, surface, format, size: (0, 0), want: (0, 0), active: false })
    }

    fn configure(&mut self) {
        let (w, h) = self.want;
        let cfg = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: self.format,
            width: w,
            height: h,
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 1,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        self.surface.configure(&self.ctx.device, &cfg);
        self.size = self.want;
    }

    fn present(&mut self, tex: &wgpu::Texture) -> bool {
        let (w, h) = self.want;
        if w == 0 || h == 0 {
            return false;
        }
        if self.size != self.want {
            self.configure();
        }
        let st = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Some(t),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.size = (0, 0);
                self.configure();
                match self.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Some(t),
                    _ => {
                        self.size = (0, 0);
                        None
                    }
                }
            }
            _ => None,
        };
        let Some(st) = st else {
            return false;
        };
        self.blit.draw(&self.ctx.device, &self.ctx.queue, tex, &st.texture);
        self.ctx.queue.present(st);
        true
    }
}

impl FrameSink for NativeSurface {
    fn present(&self, frame: &Arc<Frame>, _t: Us, _full: bool) -> bool {
        if !self.view_visible.load(Ordering::Acquire) {
            return false;
        }
        let want = unpack_size(self.want.load(Ordering::Acquire));
        if want.0 == 0 || want.1 == 0 {
            return false;
        }
        if let Some(tex) = &frame.texture {
            let Some(gpu) = &self.gpu else {
                return false;
            };
            let ctx = if self.window_visible.load(Ordering::Acquire) {
                let mut g = gpu.lock().unwrap();
                if g.want.0 == 0 || g.want.1 == 0 {
                    return false;
                }
                if g.present(tex) {
                    if !g.active {
                        g.active = true;
                        CATransaction::begin();
                        CATransaction::setDisableActions(true);
                        g.metal.setHidden(false);
                        unsafe { self.layer.setContents(None) };
                        CATransaction::commit();
                        CATransaction::flush();
                    }
                    return true;
                }
                g.ctx.clone()
            } else {
                gpu.lock().unwrap().ctx.clone()
            };
            if !tex.usage().contains(wgpu::TextureUsages::COPY_SRC) {
                return false;
            }
            let rgba = crate::read_rgba(&ctx, tex);
            if !self.view_visible.load(Ordering::Acquire) {
                return false;
            }
            let is_bgra = matches!(tex.format(), wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
            return self.present_cpu(tex.width(), tex.height(), &rgba, is_bgra, true);
        }
        self.present_cpu(frame.width, frame.height, &frame.rgba, false, false)
    }
}

impl Drop for NativeSurface {
    fn drop(&mut self) {
        if MainThreadMarker::new().is_some() {
            self.view.removeFromSuperview();
            unsafe { ManuallyDrop::drop(&mut self.view) };
        }
    }
}
