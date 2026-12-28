use std::mem::size_of;
use std::ptr;
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_CLASS_ALREADY_EXISTS, HWND},
    Graphics::{
        Gdi::{GetDC, ReleaseDC, HDC},
        OpenGL::*,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

pub const LIBRARY: &str = "opengl32.dll";

// WGL requires a drawable DC even when all rendering targets an FBO.
// This window is never shown. It lives entirely on the OpenGL thread.
pub struct Context {
    window: HWND,
    dc: HDC,
    gl: HGLRC,
}

impl Context {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let class = WNDCLASSW {
                style: CS_OWNDC,
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: GetModuleHandleW(ptr::null()),
                lpszClassName: windows_sys::w!("MoveXOffscreenGL"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let window = CreateWindowExW(
                0,
                class.lpszClassName,
                ptr::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                ptr::null_mut(),
                ptr::null_mut(),
                class.hInstance,
                ptr::null(),
            );
            if window.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let mut context = Self {
                window,
                dc: GetDC(window),
                gl: ptr::null_mut(),
            };
            if context.dc.is_null() {
                return Err("GetDC failed".into());
            }
            let mut format = PIXELFORMATDESCRIPTOR {
                nSize: size_of::<PIXELFORMATDESCRIPTOR>() as u16,
                nVersion: 1,
                dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER,
                iPixelType: PFD_TYPE_RGBA,
                cColorBits: 24,
                cAlphaBits: 8,
                ..Default::default()
            };
            let index = ChoosePixelFormat(context.dc, &format);
            if index == 0
                || DescribePixelFormat(context.dc, index, format.nSize as u32, &mut format) == 0
                || format.dwFlags & PFD_GENERIC_FORMAT != 0
                || SetPixelFormat(context.dc, index, &format) == 0
            {
                return Err("No accelerated WGL pixel format".into());
            }
            context.gl = wglCreateContext(context.dc);
            if context.gl.is_null() || wglMakeCurrent(context.dc, context.gl) == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            Ok(context)
        }
    }
}

pub fn poll_events() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&msg);
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            if !self.gl.is_null() {
                wglMakeCurrent(ptr::null_mut(), ptr::null_mut());
                wglDeleteContext(self.gl);
            }
            if !self.dc.is_null() {
                ReleaseDC(self.window, self.dc);
            }
            DestroyWindow(self.window);
        }
    }
}
