use glow::HasContext;
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained};
use objc2_io_surface::{
    kIOSurfaceBytesPerElement, kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth,
    IOSurfaceLockOptions, IOSurfaceRef,
};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

#[link(name = "OpenGL", kind = "framework")]
extern "C" {
    fn CGLChoosePixelFormat(attrs: *const u32, format: *mut *mut c_void, count: *mut i32) -> i32;
    fn CGLReleasePixelFormat(format: *mut c_void);
    fn CGLCreateContext(format: *mut c_void, share: *mut c_void, ctx: *mut *mut c_void) -> i32;
    fn CGLReleaseContext(ctx: *mut c_void);
    fn CGLSetCurrentContext(ctx: *mut c_void) -> i32;
    fn CGLTexImageIOSurface2D(
        ctx: *mut c_void,
        target: u32,
        internal_format: u32,
        width: i32,
        height: i32,
        format: u32,
        ty: u32,
        surface: *mut IOSurfaceRef,
        plane: u32,
    ) -> i32;
}

pub const LIBRARY: &str = "/System/Library/Frameworks/OpenGL.framework/OpenGL";

const MAX_SURFACES: usize = 4;
pub struct Context {
    handle: *mut c_void,
    slots: Vec<Slot>,
}

impl Context {
    pub fn new() -> Result<Self, String> {
        // kCGLPFAAccelerated, kCGLPFAOpenGLProfile, kCGLOGLPVersion_GL4_Core.
        let attributes = [73, 99, 0x4100, 0];
        let mut format = ptr::null_mut();
        let mut context = ptr::null_mut();
        unsafe {
            let rc = CGLChoosePixelFormat(attributes.as_ptr(), &mut format, &mut 0);
            if rc != 0 || format.is_null() {
                return Err(format!("CGLChoosePixelFormat: {rc}"));
            }
            let rc = CGLCreateContext(format, ptr::null_mut(), &mut context);
            CGLReleasePixelFormat(format);
            if rc != 0 || context.is_null() {
                return Err(format!("CGLCreateContext: {rc}"));
            }
            let current = Self {
                handle: context,
                slots: Vec::new(),
            };
            let rc = CGLSetCurrentContext(context);
            if rc != 0 {
                return Err(format!("CGLSetCurrentContext: {rc}"));
            }
            Ok(current)
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            CGLSetCurrentContext(ptr::null_mut());
            CGLReleaseContext(self.handle);
        }
    }
}

#[derive(Debug)]
struct Surface {
    raw: CFRetained<IOSurfaceRef>,
    size: [i32; 2],
}

// SAFETY: IOSurface supports cross-thread access and CFRelease. GL handles stay
// on the worker. After glFinish the surface is read-only until Arc::get_mut
// grants the worker exclusive access again.
unsafe impl Send for Surface {}
unsafe impl Sync for Surface {}

/// A top-down BGRA8 image with the same sRGB values as the RGBA readback.
/// Keep a clone alive until the last GPU command sampling this frame completes.
#[derive(Clone, Debug)]
pub struct SharedFrame {
    surface: Arc<Surface>,
    id: u64,
}

impl SharedFrame {
    /// Temporary backpressure. A subsequent frame can use IOSurface again.
    pub const POOL_BUSY: &'static str = "All IOSurfaces are in use";

    pub fn width(&self) -> u32 {
        self.surface.size[0] as u32
    }

    pub fn height(&self) -> u32 {
        self.surface.size[1] as u32
    }

    /// Borrowed IOSurfaceRef for read-only access. Retaining the IOSurface
    /// itself does not prevent reuse. Retain the SharedFrame instead.
    pub fn as_ptr(&self) -> *mut c_void {
        CFRetained::as_ptr(&self.surface.raw).as_ptr().cast()
    }

    /// Unique per rendered frame, including when a surface is reused.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// CPU fallback for consumers unable to import the surface directly.
    pub fn to_rgba(&self) -> Result<Vec<u8>, String> {
        let surface = &self.surface.raw;
        let row = self.width() as usize * 4;
        let height = self.height() as usize;
        let stride = surface.bytes_per_row();
        if stride < row || surface.alloc_size() / stride < height {
            return Err("Invalid IOSurface stride".into());
        }
        let mut pixels = Vec::with_capacity(row * height);
        let mode = IOSurfaceLockOptions::ReadOnly;
        // SAFETY: The lease excludes writes. Read only initialized pixels of
        // each row within the locked allocation, skipping row padding.
        unsafe {
            let rc = surface.lock(mode, ptr::null_mut());
            if rc != 0 {
                return Err(format!("IOSurfaceLock: {rc}"));
            }
            let base = surface.base_address().cast::<u8>().as_ptr();
            for y in 0..height {
                pixels.extend_from_slice(std::slice::from_raw_parts(base.add(y * stride), row));
            }
            let rc = surface.unlock(mode, ptr::null_mut());
            if rc != 0 {
                return Err(format!("IOSurfaceUnlock: {rc}"));
            }
        }
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        Ok(pixels)
    }
}

struct Slot {
    surface: Arc<Surface>,
    texture: glow::Texture,
    framebuffer: glow::Framebuffer,
}

impl Slot {
    fn delete_gl(&self, gl: &glow::Context) {
        unsafe {
            gl.delete_framebuffer(self.framebuffer);
            gl.delete_texture(self.texture);
        }
    }
}

impl Context {
    pub fn release_surfaces(&mut self, gl: &glow::Context) {
        // Only delete the GL views. Published frames own their IOSurface via
        // Arc and CFRetained, including during pending Metal reads after stop.
        for slot in self.slots.drain(..) {
            slot.delete_gl(gl);
        }
    }

    pub fn acquire(
        &mut self,
        gl: &glow::Context,
        size: [i32; 2],
    ) -> Result<(glow::Framebuffer, SharedFrame), String> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        // Keep leased slots across resizes so the limit also applies while
        // dragging a window. All GL objects belong to this unshared context.
        self.slots.retain_mut(|slot| {
            if slot.surface.size == size || Arc::get_mut(&mut slot.surface).is_none() {
                return true;
            }
            slot.delete_gl(gl);
            false
        });
        let index = self.slots.iter_mut().position(|slot| {
            slot.surface.size == size && Arc::get_mut(&mut slot.surface).is_some()
        });
        let slot = if let Some(i) = index {
            &self.slots[i]
        } else {
            if self.slots.len() >= MAX_SURFACES {
                return Err(SharedFrame::POOL_BUSY.into());
            }
            self.slots.push(self.create_slot(gl, size)?);
            self.slots.last().unwrap()
        };
        Ok((
            slot.framebuffer,
            SharedFrame {
                surface: Arc::clone(&slot.surface),
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            },
        ))
    }

    fn create_slot(&self, gl: &glow::Context, size: [i32; 2]) -> Result<Slot, String> {
        let [w, h] = size;
        // IOSurface chooses the hardware-aligned row stride. libmpv writes
        // display-encoded RGBA8, imported by Metal as BGRA8Unorm_sRGB.
        unsafe {
            let props = CFDictionary::from_slices(
                &[
                    kIOSurfaceWidth,
                    kIOSurfaceHeight,
                    kIOSurfaceBytesPerElement,
                    kIOSurfacePixelFormat,
                ],
                &[
                    &*CFNumber::new_i32(w),
                    &*CFNumber::new_i32(h),
                    &*CFNumber::new_i32(4),
                    &*CFNumber::new_i32(i32::from_be_bytes(*b"BGRA")),
                ],
            );
            let raw = IOSurfaceRef::new(props.as_opaque()).ok_or("IOSurfaceCreate failed")?;
            let texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_RECTANGLE, Some(texture));
            let rc = CGLTexImageIOSurface2D(
                self.handle,
                glow::TEXTURE_RECTANGLE,
                glow::RGBA8,
                w,
                h,
                glow::BGRA,
                glow::UNSIGNED_INT_8_8_8_8_REV,
                CFRetained::as_ptr(&raw).as_ptr(),
                0,
            );
            gl.bind_texture(glow::TEXTURE_RECTANGLE, None);
            let error = gl.get_error();
            if rc != 0 || error != glow::NO_ERROR {
                gl.delete_texture(texture);
                return Err(format!("CGLTexImageIOSurface2D: {rc}, GL: {error:#x}"));
            }
            let framebuffer = gl
                .create_framebuffer()
                .inspect_err(|_| gl.delete_texture(texture))?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_RECTANGLE,
                Some(texture),
                0,
            );
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            let error = gl.get_error();
            if status != glow::FRAMEBUFFER_COMPLETE || error != glow::NO_ERROR {
                gl.delete_framebuffer(framebuffer);
                gl.delete_texture(texture);
                return Err(format!(
                    "IOSurface framebuffer: {status:#x}, GL: {error:#x}"
                ));
            }
            Ok(Slot {
                surface: Arc::new(Surface { raw, size }),
                texture,
                framebuffer,
            })
        }
    }
}
