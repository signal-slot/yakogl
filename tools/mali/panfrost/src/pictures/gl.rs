// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GL and EGL entry points the pictures are drawn with, as a table of
//! pointers: pf_app fills it with YakoGL's functions, mesa_app with those
//! of the system's libEGL and libGLESv2.

use std::ffi::{c_char, c_void};

/// Hands `$cb!` the list of functions, in C's types.
#[macro_export]
macro_rules! pictures_gl_api {
    ($cb:ident) => {
        $cb! {
            fn eglGetDisplay(d: *mut c_void) -> *mut c_void;
            fn eglInitialize(d: *mut c_void, major: *mut i32, minor: *mut i32) -> u32;
            fn eglBindAPI(api: u32) -> u32;
            fn eglChooseConfig(d: *mut c_void, a: *const i32, c: *mut *mut c_void, n: i32, got: *mut i32) -> u32;
            fn eglCreatePbufferSurface(d: *mut c_void, c: *mut c_void, a: *const i32) -> *mut c_void;
            fn eglCreateContext(d: *mut c_void, c: *mut c_void, s: *mut c_void, a: *const i32) -> *mut c_void;
            fn eglMakeCurrent(d: *mut c_void, w: *mut c_void, r: *mut c_void, c: *mut c_void) -> u32;
            fn eglGetError() -> i32;
            fn glActiveTexture(unit: u32) -> ();
            fn glAttachShader(p: u32, s: u32) -> ();
            fn glBindBuffer(t: u32, b: u32) -> ();
            fn glBindFramebuffer(t: u32, f: u32) -> ();
            fn glBindRenderbuffer(t: u32, r: u32) -> ();
            fn glBindTexture(t: u32, x: u32) -> ();
            fn glBindVertexArray(v: u32) -> ();
            fn glBlendFuncSeparate(s: u32, d: u32, sa: u32, da: u32) -> ();
            fn glBufferData(t: u32, n: isize, p: *const c_void, u: u32) -> ();
            fn glCheckFramebufferStatus(t: u32) -> u32;
            fn glClear(m: u32) -> ();
            fn glClearBufferfv(b: u32, i: i32, v: *const f32) -> ();
            fn glClearBufferuiv(b: u32, i: i32, v: *const u32) -> ();
            fn glClearColor(r: f32, g: f32, b: f32, a: f32) -> ();
            fn glColorMask(r: u8, g: u8, b: u8, a: u8) -> ();
            fn glCompileShader(s: u32) -> ();
            fn glCreateProgram() -> u32;
            fn glCreateShader(t: u32) -> u32;
            fn glDepthFunc(f: u32) -> ();
            fn glDisable(c: u32) -> ();
            fn glDrawArrays(m: u32, first: i32, n: i32) -> ();
            fn glDrawBuffers(n: i32, b: *const u32) -> ();
            fn glDrawElements(m: u32, n: i32, t: u32, p: *const c_void) -> ();
            fn glDrawElementsInstanced(m: u32, n: i32, t: u32, p: *const c_void, i: i32) -> ();
            fn glEnable(c: u32) -> ();
            fn glEnableVertexAttribArray(i: u32) -> ();
            fn glFinish() -> ();
            fn glFramebufferRenderbuffer(t: u32, a: u32, rt: u32, r: u32) -> ();
            fn glFramebufferTexture2D(t: u32, a: u32, tt: u32, x: u32, l: i32) -> ();
            fn glFramebufferTextureLayer(t: u32, a: u32, x: u32, l: i32, z: i32) -> ();
            fn glGenBuffers(n: i32, o: *mut u32) -> ();
            fn glGenFramebuffers(n: i32, o: *mut u32) -> ();
            fn glGenRenderbuffers(n: i32, o: *mut u32) -> ();
            fn glGenTextures(n: i32, o: *mut u32) -> ();
            fn glGenVertexArrays(n: i32, o: *mut u32) -> ();
            fn glGetAttribLocation(p: u32, n: *const c_char) -> i32;
            fn glGetError() -> u32;
            fn glGetProgramInfoLog(p: u32, n: i32, got: *mut i32, s: *mut c_char) -> ();
            fn glGetProgramiv(p: u32, w: u32, o: *mut i32) -> ();
            fn glGetShaderInfoLog(p: u32, n: i32, got: *mut i32, s: *mut c_char) -> ();
            fn glGetShaderiv(p: u32, w: u32, o: *mut i32) -> ();
            fn glGetString(w: u32) -> *const u8;
            fn glGetUniformLocation(p: u32, n: *const c_char) -> i32;
            fn glLinkProgram(p: u32) -> ();
            fn glPixelStorei(w: u32, v: i32) -> ();
            fn glReadPixels(x: i32, y: i32, w: i32, h: i32, f: u32, t: u32, p: *mut c_void) -> ();
            fn glRenderbufferStorage(t: u32, f: u32, w: i32, h: i32) -> ();
            fn glShaderSource(s: u32, n: i32, t: *const *const c_char, l: *const i32) -> ();
            fn glTexImage2D(t: u32, l: i32, i: i32, w: i32, h: i32, b: i32, f: u32, y: u32, p: *const c_void) -> ();
            fn glTexImage3D(
                t: u32, l: i32, i: i32, w: i32, h: i32, d: i32, b: i32, f: u32, y: u32, p: *const c_void
            ) -> ();
            fn glTexSubImage3D(
                t: u32, l: i32, x: i32, y: i32, z: i32, w: i32, h: i32, d: i32, f: u32, ty: u32, p: *const c_void
            ) -> ();
            fn glTexParameteri(t: u32, w: u32, v: i32) -> ();
            fn glUniform1i(l: i32, v: i32) -> ();
            fn glUniform1fv(l: i32, n: i32, v: *const f32) -> ();
            fn glUniform2fv(l: i32, n: i32, v: *const f32) -> ();
            fn glUniform3fv(l: i32, n: i32, v: *const f32) -> ();
            fn glUniform4fv(l: i32, n: i32, v: *const f32) -> ();
            fn glUniformMatrix3fv(l: i32, n: i32, t: u8, v: *const f32) -> ();
            fn glUniformMatrix4fv(l: i32, n: i32, t: u8, v: *const f32) -> ();
            fn glUseProgram(p: u32) -> ();
            fn glVertexAttribDivisor(i: u32, d: u32) -> ();
            fn glVertexAttribPointer(i: u32, n: i32, t: u32, z: u8, s: i32, p: *const c_void) -> ();
            fn glViewport(x: i32, y: i32, w: i32, h: i32) -> ();
        }
    };
}

macro_rules! table {
    ($(fn $name:ident($($a:ident: $t:ty),*) -> $r:ty;)*) => {
        /// The functions, by their C names.
        #[allow(non_snake_case)]
        pub struct Gl { $(pub $name: unsafe extern "C" fn($($t),*) -> $r,)* }

        impl Gl {
            /// The table from `get`, which gives a function's address by its
            /// name (null when there is none).
            ///
            /// # Safety
            ///
            /// Each address is the function of that name of one GL ES 3.0
            /// (or EGL 1.4) implementation.
            pub unsafe fn load(get: impl Fn(&str) -> *const c_void) -> Result<Gl, String> {
                Ok(Gl { $($name: {
                    let p = get(stringify!($name));
                    if p.is_null() {
                        return Err(concat!("no function ", stringify!($name)).into());
                    }
                    // SAFETY: the caller's contract: the C function of this
                    // name, whose type the list gives.
                    unsafe { std::mem::transmute::<*const c_void, unsafe extern "C" fn($($t),*) -> $r>(p) }
                },)* })
            }
        }
    };
}
pictures_gl_api!(table);

pub const TRIANGLES: u32 = 4;
pub const POINTS: u32 = 0;
pub const COLOR_BIT: u32 = 0x4000;
pub const DEPTH_BIT: u32 = 0x100;
pub const DEPTH_TEST: u32 = 0x0b71;
pub const CULL_FACE: u32 = 0x0b44;
pub const BLEND: u32 = 0x0be2;
pub const LEQUAL: u32 = 0x0203;
pub const ONE: u32 = 1;
pub const SRC_ALPHA: u32 = 0x0302;
pub const ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
pub const TEXTURE_2D: u32 = 0x0de1;
pub const TEXTURE_3D: u32 = 0x806f;
pub const TEXTURE_CUBE: u32 = 0x8513;
pub const CUBE_FACE: u32 = 0x8515;
pub const TEXTURE0: u32 = 0x84c0;
pub const MAG_FILTER: u32 = 0x2800;
pub const MIN_FILTER: u32 = 0x2801;
pub const BASE_LEVEL: u32 = 0x813c;
pub const MAX_LEVEL: u32 = 0x813d;
pub const WRAP_S: u32 = 0x2802;
pub const WRAP_T: u32 = 0x2803;
pub const NEAREST: i32 = 0x2600;
pub const LINEAR: i32 = 0x2601;
pub const LINEAR_MIPMAP_LINEAR: i32 = 0x2703;
pub const REPEAT: i32 = 0x2901;
pub const CLAMP: i32 = 0x812f;
pub const RGBA: u32 = 0x1908;
pub const ALPHA: u32 = 0x1906;
pub const RED: u32 = 0x1903;
pub const R8: u32 = 0x8229;
pub const DEPTH_COMPONENT: u32 = 0x1902;
pub const DEPTH_COMPONENT24: u32 = 0x81a6;
pub const RGBA16F: u32 = 0x881a;
pub const RGBA32F: u32 = 0x8814;
pub const RGB10_A2: u32 = 0x8059;
pub const RGBA8: u32 = 0x8058;
pub const RGBA8UI: u32 = 0x8d7c;
pub const RGBA_INTEGER: u32 = 0x8d99;
pub const HALF_FLOAT: u32 = 0x140b;
pub const UNSIGNED_INT_2_10_10_10_REV: u32 = 0x8368;
pub const UNSIGNED_BYTE: u32 = 0x1401;
pub const UNSIGNED_SHORT: u32 = 0x1403;
pub const UNSIGNED_INT: u32 = 0x1405;
pub const FLOAT: u32 = 0x1406;
pub const ARRAY_BUFFER: u32 = 0x8892;
pub const ELEMENT_BUFFER: u32 = 0x8893;
pub const STATIC_DRAW: u32 = 0x88e4;
pub const FRAMEBUFFER: u32 = 0x8d40;
pub const RENDERBUFFER: u32 = 0x8d41;
pub const COLOR0: u32 = 0x8ce0;
pub const COLOR: u32 = 0x1800;
pub const DEPTH: u32 = 0x1801;
pub const DEPTH_ATTACHMENT: u32 = 0x8d00;
pub const COMPLETE: u32 = 0x8cd5;
pub const VERTEX_SHADER: u32 = 0x8b31;
pub const FRAGMENT_SHADER: u32 = 0x8b30;
pub const COMPILE_STATUS: u32 = 0x8b81;
pub const LINK_STATUS: u32 = 0x8b82;
pub const UNPACK_ALIGNMENT: u32 = 0x0cf5;
pub const RENDERER: u32 = 0x1f01;
pub const VERSION: u32 = 0x1f02;

/// EGL up to a current ES 3.0 context on `dpy`: on a pbuffer when `pbuffer`,
/// else on no surface. The pictures are drawn into a framebuffer object.
///
/// # Safety
///
/// `dpy` is a display of the table's EGL.
pub unsafe fn context(gl: &Gl, dpy: *mut c_void, pbuffer: bool) -> Result<(), String> {
    const NONE: i32 = 0x3038;
    const ES_API: u32 = 0x30a0;
    // SAFETY: EGL calls with live attribute lists, on one thread.
    unsafe {
        let err = |what: &str| format!("{what} failed (EGL error {:#x})", (gl.eglGetError)());
        if dpy.is_null() {
            return Err(err("eglGetDisplay"));
        }
        if (gl.eglInitialize)(dpy, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
            return Err(err("eglInitialize"));
        }
        (gl.eglBindAPI)(ES_API);
        /* EGL_SURFACE_TYPE a pbuffer (or any), EGL_RENDERABLE_TYPE ES 2, 8 bits a channel */
        let surface = if pbuffer { 1 } else { 0 };
        let want = [0x3033, surface, 0x3040, 4, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, NONE];
        let (mut cfg, mut n) = (std::ptr::null_mut(), 0);
        if (gl.eglChooseConfig)(dpy, want.as_ptr(), &mut cfg, 1, &mut n) == 0 || n < 1 {
            return Err(err("eglChooseConfig"));
        }
        let ctx = (gl.eglCreateContext)(dpy, cfg, std::ptr::null_mut(), [0x3098, 3, NONE].as_ptr());
        if ctx.is_null() {
            return Err(err("eglCreateContext (ES 3.0)"));
        }
        let surf = if pbuffer {
            (gl.eglCreatePbufferSurface)(dpy, cfg, [0x3057, 16, 0x3056, 16, NONE].as_ptr())
        } else {
            std::ptr::null_mut()
        };
        if (gl.eglMakeCurrent)(dpy, surf, surf, ctx) == 0 {
            return Err(err("eglMakeCurrent"));
        }
    }
    Ok(())
}
