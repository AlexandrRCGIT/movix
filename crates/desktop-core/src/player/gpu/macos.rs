use std::ffi::c_void;
use std::ptr;

#[link(name = "OpenGL", kind = "framework")]
extern "C" {
    fn CGLChoosePixelFormat(attrs: *const u32, format: *mut *mut c_void, count: *mut i32) -> i32;
    fn CGLReleasePixelFormat(format: *mut c_void);
    fn CGLCreateContext(format: *mut c_void, share: *mut c_void, ctx: *mut *mut c_void) -> i32;
    fn CGLReleaseContext(ctx: *mut c_void);
    fn CGLSetCurrentContext(ctx: *mut c_void) -> i32;
}

pub const LIBRARY: &str = "/System/Library/Frameworks/OpenGL.framework/OpenGL";

pub struct Context(*mut c_void);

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
            let current = Self(context);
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
            CGLReleaseContext(self.0);
        }
    }
}
