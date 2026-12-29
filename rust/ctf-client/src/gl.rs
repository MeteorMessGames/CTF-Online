//! Draws the picture with the graphics card: an OpenGL context on the game's own window, running the shaders of `ctf_crt::shaders`.
//! `Gl::new` gives None when there is no usable OpenGL 3 (or only a software one, which is slower than our own filter).
use ctf_crt::{shaders, Crt, Style};
use std::ffi::{c_char, c_void, CStr, CString};

type E = u32; type I = i32; type F = f32;

#[cfg(not(windows))]
macro_rules! glfn { ($($a:ty),* => $r:ty) => { unsafe extern "C" fn($($a),*) -> $r } }
#[cfg(windows)]
macro_rules! glfn { ($($a:ty),* => $r:ty) => { unsafe extern "system" fn($($a),*) -> $r } }

macro_rules! table { ($($name:ident: ($($a:ty),*) => $r:ty;)*) => {
    #[allow(non_snake_case)]
    struct Fns { $($name: glfn!($($a),* => $r),)* }
    impl Fns {
        unsafe fn load(get: impl Fn(&CStr) -> *const c_void) -> Option<Fns> {
            Some(Fns { $($name: { let n = CString::new(concat!("gl", stringify!($name))).unwrap(); let p = get(&n); if p.is_null() { return None; } std::mem::transmute::<*const c_void, glfn!($($a),* => $r)>(p) },)* })
        }
    }
} }
table! {
    GetString: (E) => *const c_char; GetError: () => E; Disable: (E) => (); Viewport: (I, I, I, I) => (); ClearColor: (F, F, F, F) => (); Clear: (E) => ();
    PixelStorei: (E, I) => (); ReadPixels: (I, I, I, I, E, E, *mut c_void) => (); Finish: () => (); GenTextures: (I, *mut u32) => (); BindTexture: (E, u32) => (); TexParameteri: (E, E, I) => ();
    TexImage2D: (E, I, I, I, I, I, E, E, *const c_void) => (); TexSubImage2D: (E, I, I, I, I, I, E, E, *const c_void) => (); DrawArrays: (E, I, I) => ();
    ActiveTexture: (E) => (); CreateShader: (E) => u32; ShaderSource: (u32, I, *const *const c_char, *const I) => (); CompileShader: (u32) => (); GetShaderiv: (u32, E, *mut I) => ();
    DeleteShader: (u32) => (); CreateProgram: () => u32; AttachShader: (u32, u32) => (); LinkProgram: (u32) => (); GetProgramiv: (u32, E, *mut I) => (); UseProgram: (u32) => ();
    GetUniformLocation: (u32, *const c_char) => I; Uniform1i: (I, I) => (); Uniform1f: (I, F) => (); Uniform2i: (I, I, I) => ();
    GenVertexArrays: (I, *mut u32) => (); BindVertexArray: (u32) => (); GenFramebuffers: (I, *mut u32) => (); BindFramebuffer: (E, u32) => ();
    FramebufferTexture2D: (E, E, E, u32, I) => (); CheckFramebufferStatus: (E) => E;
}

const TEX2D: E = 0x0DE1; const FBO: E = 0x8D40; const BGRA: E = 0x80E1; const UBYTE: E = 0x1401; const TEX0: E = 0x84C0;

pub struct Gl { f: Fns, ctx: os::Ctx, prog: [u32; 4], tex: [u32; 2], fbo: u32, vao: u32, src: (usize, usize), pub name: String }

impl Gl {
    pub fn new(win: &minifb::Window) -> Option<Gl> {
        let want = std::env::var("CTF_GL").unwrap_or_default();
        if want == "0" { return None; }
        unsafe {
            let ctx = os::Ctx::new(win)?;
            let f = Fns::load(|n| ctx.address(n))?;
            let text = |e: E| { let p = (f.GetString)(e); if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().to_string() } };
            let (ver, name) = (text(0x1F02), text(0x1F01));
            let major: u32 = ver.split('.').next().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
            let soft = ["llvmpipe", "softpipe", "Software Rasterizer", "GDI Generic", "SwiftShader"].iter().any(|s| name.contains(s));
            if major < 3 || (soft && want != "force") { return None; }
            let mut g = Gl { f, ctx, prog: [0; 4], tex: [0; 2], fbo: 0, vao: 0, src: (0, 0), name };
            for (i, s) in [shaders::GLOW, shaders::OUT, shaders::SHARP, shaders::PLAIN].into_iter().enumerate() { g.prog[i] = g.program(s)?; }
            (g.f.GenTextures)(2, g.tex.as_mut_ptr()); (g.f.GenFramebuffers)(1, &mut g.fbo); (g.f.GenVertexArrays)(1, &mut g.vao);
            for cap in [0x0C11, 0x0BE2, 0x0B71, 0x0B44, 0x8DB9, 0x0BD0] { (g.f.Disable)(cap); } // scissor, blend, depth, cull, srgb, dither
            while (g.f.GetError)() != 0 {}
            Some(g)
        }
    }
    unsafe fn shader(&self, kind: E, parts: &[&str]) -> Option<u32> {
        let sh = (self.f.CreateShader)(kind);
        let p: Vec<*const c_char> = parts.iter().map(|s| s.as_ptr() as *const c_char).collect();
        let l: Vec<I> = parts.iter().map(|s| s.len() as I).collect();
        (self.f.ShaderSource)(sh, p.len() as I, p.as_ptr(), l.as_ptr()); (self.f.CompileShader)(sh);
        let mut ok = 0; (self.f.GetShaderiv)(sh, 0x8B81, &mut ok);
        if ok == 0 { (self.f.DeleteShader)(sh); return None; }
        Some(sh)
    }
    unsafe fn program(&self, frag: &str) -> Option<u32> {
        let (v, s) = (self.shader(0x8B31, &[shaders::VERTEX])?, self.shader(0x8B30, &[shaders::COMMON, frag])?);
        let p = (self.f.CreateProgram)();
        (self.f.AttachShader)(p, v); (self.f.AttachShader)(p, s); (self.f.LinkProgram)(p); (self.f.DeleteShader)(v); (self.f.DeleteShader)(s);
        let mut ok = 0; (self.f.GetProgramiv)(p, 0x8B82, &mut ok);
        if ok == 0 { None } else { Some(p) }
    }
    unsafe fn at(&self, p: usize, n: &CStr) -> I { (self.f.GetUniformLocation)(self.prog[p], n.as_ptr()) }
    unsafe fn begin(&self, p: usize, src: (usize, usize), r: ctf_crt::Rect, flip: usize) {
        (self.f.UseProgram)(self.prog[p]);
        (self.f.Uniform1i)(self.at(p, c"src"), 0); (self.f.Uniform1i)(self.at(p, c"flip"), flip as I);
        (self.f.Uniform2i)(self.at(p, c"src_size"), src.0 as I, src.1 as I);
        (self.f.Uniform2i)(self.at(p, c"origin"), r.x0, r.y0); (self.f.Uniform2i)(self.at(p, c"content"), r.w, r.h);
    }
    unsafe fn size_textures(&mut self, w: usize, h: usize) -> bool {
        if self.src == (w, h) { return true; }
        for (i, (inner, fmt, ty)) in [(0x8058, BGRA, UBYTE), (0x881A, 0x1908, 0x140B)].into_iter().enumerate() { // RGBA8, RGBA16F
            (self.f.BindTexture)(TEX2D, self.tex[i]);
            for (k, v) in [(0x2801, 0x2600), (0x2800, 0x2600), (0x2802, 0x812F), (0x2803, 0x812F)] { (self.f.TexParameteri)(TEX2D, k, v); }
            (self.f.TexImage2D)(TEX2D, 0, inner, w as I, h as I, 0, fmt, ty, std::ptr::null());
        }
        (self.f.BindFramebuffer)(FBO, self.fbo); (self.f.FramebufferTexture2D)(FBO, 0x8CE0, TEX2D, self.tex[1], 0);
        let ok = (self.f.CheckFramebufferStatus)(FBO) == 0x8CD5;
        if ok { self.src = (w, h); }
        ok
    }
    /// Draw `src` into the part (left, top, width, height) of the `dw` x `dh` window's back buffer; the rest is black. False when something went wrong: use the CPU filter from then on.
    pub fn draw(&mut self, crt: &Crt, dw: usize, dh: usize, part: (usize, usize, usize, usize), src: &[u32], sw: usize, sh: usize) -> bool {
        assert_eq!(src.len(), sw * sh);
        let mut r = crt.fit_rect(part.2 as i32, part.3 as i32, sw as i32, sh as i32); r.x0 += part.0 as i32; r.y0 += part.1 as i32;
        unsafe {
            if !self.ctx.current() { return false; }
            (self.f.ActiveTexture)(TEX0);
            if !self.size_textures(sw, sh) { return false; }
            (self.f.BindTexture)(TEX2D, self.tex[0]); (self.f.PixelStorei)(0x0CF5, 4);
            (self.f.TexSubImage2D)(TEX2D, 0, 0, 0, sw as I, sh as I, BGRA, UBYTE, src.as_ptr() as *const c_void);
            (self.f.BindVertexArray)(self.vao);
            let p = match crt.style { Style::Crt => 1, Style::Sharp => 2, Style::Plain => 3 };
            if p == 1 {
                self.begin(0, (sw, sh), r, 0);
                (self.f.BindFramebuffer)(FBO, self.fbo); (self.f.Viewport)(0, 0, sw as I, sh as I); (self.f.DrawArrays)(4, 0, 3);
            }
            (self.f.BindFramebuffer)(FBO, 0);
            (self.f.Viewport)(0, 0, dw as I, dh as I); (self.f.ClearColor)(0.0, 0.0, 0.0, 1.0); (self.f.Clear)(0x4000);
            if r.w >= 2 && r.h >= 2 {
                self.begin(p, (sw, sh), r, dh);
                if p == 1 {
                    (self.f.ActiveTexture)(TEX0 + 1); (self.f.BindTexture)(TEX2D, self.tex[1]); (self.f.ActiveTexture)(TEX0);
                    (self.f.Uniform1i)(self.at(p, c"glowt"), 1);
                    for (n, v) in [(c"BMIN", crt.look.beam_min), (c"BMAX", crt.look.beam_max), (c"GAIN", crt.look.gain), (c"GLOW", crt.look.glow)] { (self.f.Uniform1f)(self.at(p, n), v); }
                }
                (self.f.Viewport)(r.x0, dh as I - r.y0 - r.h, r.w, r.h); (self.f.DrawArrays)(4, 0, 3);
            }
            (self.f.GetError)() == 0
        }
    }
    pub fn swap(&self) { unsafe { self.ctx.swap() } }
    pub fn finish(&self) { unsafe { (self.f.Finish)() } }
    /// The back buffer as 0xAARRGGBB, top row first.
    pub fn read(&self, w: usize, h: usize) -> Vec<u32> {
        let mut v = vec![0u32; w * h];
        unsafe { (self.f.ReadPixels)(0, 0, w as I, h as I, BGRA, UBYTE, v.as_mut_ptr() as *mut c_void); }
        v.chunks(w).rev().flatten().map(|p| p | 0xFF00_0000).collect()
    }
}

#[cfg(target_os = "linux")]
mod os {
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    use std::ffi::{c_int, c_void, CStr};
    use x11_dl::{glx, xlib};
    pub struct Ctx { glx: glx::Glx, dpy: *mut xlib::Display, win: std::ffi::c_ulong, ctx: glx::GLXContext }
    impl Ctx {
        /// X11 only (on Wayland there is no such handle, and the CPU filter is used).
        pub unsafe fn new(w: &minifb::Window) -> Option<Ctx> {
            let RawWindowHandle::Xlib(h) = w.window_handle().ok()?.as_raw() else { return None };
            let RawDisplayHandle::Xlib(d) = w.display_handle().ok()?.as_raw() else { return None };
            let dpy = d.display?.as_ptr() as *mut xlib::Display;
            let (x, glx) = (xlib::Xlib::open().ok()?, glx::Glx::open().ok()?);
            if (glx.glXQueryExtension)(dpy, &mut 0, &mut 0) == 0 { return None; }
            // the window has the screen's default visual: a context must be of the same
            let mut want: xlib::XVisualInfo = std::mem::zeroed();
            want.visualid = (x.XVisualIDFromVisual)((x.XDefaultVisual)(dpy, d.screen));
            let mut n = 0;
            let vi = (x.XGetVisualInfo)(dpy, xlib::VisualIDMask, &mut want, &mut n);
            if vi.is_null() || n == 0 { return None; }
            let has = |k: c_int| { let mut v = 0; (glx.glXGetConfig)(dpy, vi, k, &mut v) == 0 && v != 0 };
            let ctx = if has(glx::GLX_USE_GL) && has(glx::GLX_RGBA) && has(glx::GLX_DOUBLEBUFFER) { (glx.glXCreateContext)(dpy, vi, std::ptr::null_mut(), 1) } else { std::ptr::null_mut() };
            (x.XFree)(vi as *mut c_void);
            if ctx.is_null() { return None; }
            let c = Ctx { glx, dpy, win: h.window, ctx };
            if c.current() { Some(c) } else { None }
        }
        pub unsafe fn address(&self, n: &CStr) -> *const c_void { (self.glx.glXGetProcAddress)(n.as_ptr() as *const u8).map_or(std::ptr::null(), |f| f as *const c_void) }
        pub unsafe fn current(&self) -> bool { (self.glx.glXGetCurrentContext)() == self.ctx || (self.glx.glXMakeCurrent)(self.dpy, self.win, self.ctx) != 0 }
        pub unsafe fn swap(&self) { (self.glx.glXSwapBuffers)(self.dpy, self.win) }
    }
    impl Drop for Ctx { fn drop(&mut self) { unsafe { (self.glx.glXMakeCurrent)(self.dpy, 0, std::ptr::null_mut()); (self.glx.glXDestroyContext)(self.dpy, self.ctx); } } }
}

#[cfg(windows)]
mod os {
    use std::ffi::{c_char, c_int, c_void, CStr};
    type H = *mut c_void;
    #[repr(C)]
    struct Pfd { size: u16, version: u16, flags: u32, kind: u8, color: u8, rgb: [u8; 6], alpha: [u8; 2], accum: [u8; 5], depth: u8, stencil: u8, aux: u8, layer: u8, reserved: u8, masks: [u32; 3] }
    #[link(name = "user32")] extern "system" { fn GetDC(w: H) -> H; }
    #[link(name = "gdi32")] extern "system" { fn ChoosePixelFormat(dc: H, p: *const Pfd) -> c_int; fn SetPixelFormat(dc: H, n: c_int, p: *const Pfd) -> c_int; fn SwapBuffers(dc: H) -> c_int; }
    #[link(name = "kernel32")] extern "system" { fn LoadLibraryA(n: *const c_char) -> H; fn GetProcAddress(m: H, n: *const c_char) -> *const c_void; }
    type Get = unsafe extern "system" fn(*const c_char) -> *const c_void;
    pub struct Ctx { lib: H, dc: H, ctx: H, get: Get, make: unsafe extern "system" fn(H, H) -> c_int, del: unsafe extern "system" fn(H) -> c_int, cur: unsafe extern "system" fn() -> H }
    impl Ctx {
        pub unsafe fn new(w: &minifb::Window) -> Option<Ctx> {
            let hwnd = w.get_window_handle(); // the window class keeps one DC of its own
            let lib = LoadLibraryA(c"opengl32.dll".as_ptr()); if lib.is_null() { return None; }
            let sym = |n: &CStr| { let p = GetProcAddress(lib, n.as_ptr()); if p.is_null() { None } else { Some(p) } };
            let create: unsafe extern "system" fn(H) -> H = std::mem::transmute(sym(c"wglCreateContext")?);
            let (get, make, del, cur) = (std::mem::transmute(sym(c"wglGetProcAddress")?), std::mem::transmute(sym(c"wglMakeCurrent")?), std::mem::transmute(sym(c"wglDeleteContext")?), std::mem::transmute(sym(c"wglGetCurrentContext")?));
            let dc = GetDC(hwnd); if dc.is_null() { return None; }
            let mut p: Pfd = std::mem::zeroed();
            p.size = std::mem::size_of::<Pfd>() as u16; p.version = 1; p.flags = 0x4 | 0x20 | 0x1; p.color = 32; // draw to window, OpenGL, double buffer
            let n = ChoosePixelFormat(dc, &p); if n == 0 || SetPixelFormat(dc, n, &p) == 0 { return None; }
            let ctx = create(dc); if ctx.is_null() { return None; }
            let c = Ctx { lib, dc, ctx, get, make, del, cur };
            if c.current() { Some(c) } else { None }
        }
        /// Newer functions come from the driver, the oldest from the library itself.
        pub unsafe fn address(&self, n: &CStr) -> *const c_void { let p = (self.get)(n.as_ptr()); if (p as isize) > 3 || (p as isize) < -1 { p } else { GetProcAddress(self.lib, n.as_ptr()) } }
        pub unsafe fn current(&self) -> bool { (self.cur)() == self.ctx || (self.make)(self.dc, self.ctx) != 0 }
        pub unsafe fn swap(&self) { SwapBuffers(self.dc); }
    }
    impl Drop for Ctx { fn drop(&mut self) { unsafe { (self.make)(std::ptr::null_mut(), std::ptr::null_mut()); (self.del)(self.ctx); } } }
}
