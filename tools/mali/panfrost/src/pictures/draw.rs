// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What a scene is set up and drawn with: programs, vertex arrays, uniforms,
//! textures and targets over the table of [`super::gl`]. Every byte a scene
//! hands to GL goes into one hash ([`Cx::inputs`]), so two runs can be shown
//! to have drawn the same inputs.

use super::gl::*;
use super::image::{sky_face, Image};
use super::math::M4;
use super::mesh::Mesh;
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_void, CString};
use std::time::Instant;

/// The pictures' side.
pub const SIZE: usize = 512;

pub struct Cx<'a> {
    pub gl: &'a Gl,
    /// The scene's own shaders.
    pub vs: &'static str,
    pub fs: &'static str,
    /// The picture's framebuffer.
    pub fbo: u32,
    /// FNV-1a over everything given to GL.
    pub inputs: Cell<u64>,
    pub compile_ms: Cell<f64>,
    /// What went wrong without stopping the scene.
    pub notes: RefCell<Vec<String>>,
}

/// A frame of a scene: called with everything set up, once per picture.
pub type Frame = Box<dyn Fn(&Cx)>;

#[derive(Clone, Copy)]
pub struct Vao {
    id: u32,
    n: i32,
    indexed: bool,
}

/// One vertex attribute: name, components (16: a mat4), values, divisor.
pub type Attr<'a> = (&'a str, usize, Vec<f32>, u32);

pub fn f3(v: &[super::math::V3]) -> Vec<f32> {
    v.iter().flatten().map(|&x| x as f32).collect()
}

fn bytes<T: Copy>(v: &[T]) -> &[u8] {
    // SAFETY: the values are plain numbers without padding (f32, u16).
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), std::mem::size_of_val(v)) }
}

impl Cx<'_> {
    fn hash(&self, what: &[u8]) {
        let mut h = self.inputs.get();
        for b in what {
            h = (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3);
        }
        self.inputs.set(h);
    }

    pub fn note(&self, s: String) {
        let mut n = self.notes.borrow_mut();
        if !n.contains(&s) {
            n.push(s);
        }
    }

    /// The scene's own program.
    pub fn program(&self) -> Result<u32, String> {
        self.program_of(self.vs, self.fs)
    }

    /// A program compiled, linked and made current.
    ///
    /// With `PICTURES_HIGHP_VARYINGS=1` in the environment the fragment
    /// shader declares its varyings highp, whatever the default precision:
    /// a run that tells differences of 16-bit varyings from others.
    pub fn program_of(&self, vs: &str, fs: &str) -> Result<u32, String> {
        let highp = std::env::var("PICTURES_HIGHP_VARYINGS").is_ok_and(|v| v == "1");
        let fs = &if highp { fs.replace("varying ", "varying highp ") } else { fs.to_string() };
        let t = Instant::now();
        let gl = self.gl;
        // SAFETY: GL calls with live, NUL-terminated or sized buffers.
        let r = unsafe {
            let p = (gl.glCreateProgram)();
            for (kind, name, text) in [(VERTEX_SHADER, "vertex", vs), (FRAGMENT_SHADER, "fragment", fs)] {
                self.hash(text.as_bytes());
                let s = (gl.glCreateShader)(kind);
                let c = CString::new(text).map_err(|e| e.to_string())?;
                (gl.glShaderSource)(s, 1, [c.as_ptr()].as_ptr(), std::ptr::null());
                (gl.glCompileShader)(s);
                let mut ok = 0;
                (gl.glGetShaderiv)(s, COMPILE_STATUS, &mut ok);
                if ok != 1 {
                    return Err(format!("{name} shader: {}", log(gl.glGetShaderInfoLog, s)));
                }
                (gl.glAttachShader)(p, s);
            }
            (gl.glLinkProgram)(p);
            let mut ok = 0;
            (gl.glGetProgramiv)(p, LINK_STATUS, &mut ok);
            if ok != 1 {
                return Err(format!("link: {}", log(gl.glGetProgramInfoLog, p)));
            }
            (gl.glUseProgram)(p);
            p
        };
        self.compile_ms.set(self.compile_ms.get() + t.elapsed().as_secs_f64() * 1e3);
        Ok(r)
    }

    pub fn using(&self, p: u32) {
        // SAFETY: a program of this context.
        unsafe { (self.gl.glUseProgram)(p) };
    }

    fn buffer(&self, target: u32, data: &[u8]) {
        self.hash(data);
        let mut b = 0;
        // SAFETY: the data lives across the call that copies it.
        unsafe {
            (self.gl.glGenBuffers)(1, &mut b);
            (self.gl.glBindBuffer)(target, b);
            (self.gl.glBufferData)(target, data.len() as isize, data.as_ptr().cast(), STATIC_DRAW);
        }
    }

    /// A vertex array for `p`: each attribute in a buffer of its own; with
    /// `idx` empty it is drawn by glDrawArrays over the first attribute's
    /// vertices.
    pub fn vao(&self, p: u32, attrs: &[Attr], idx: &[u16]) -> Vao {
        let gl = self.gl;
        let mut id = 0;
        // SAFETY: GL calls with live buffers; the pointers are offsets into
        // the bound buffer.
        unsafe {
            (gl.glGenVertexArrays)(1, &mut id);
            (gl.glBindVertexArray)(id);
            for (name, n, data, divisor) in attrs {
                let c = CString::new(*name).expect("a name without NUL");
                let loc = (gl.glGetAttribLocation)(p, c.as_ptr());
                self.buffer(ARRAY_BUFFER, bytes(data));
                if loc < 0 {
                    continue; /* an attribute the program does not read */
                }
                let (cols, per) = if *n == 16 { (4, 4) } else { (1, *n) };
                for k in 0..cols {
                    let at = loc as u32 + k;
                    let stride = if cols > 1 { 64 } else { 0 };
                    (gl.glEnableVertexAttribArray)(at);
                    (gl.glVertexAttribPointer)(at, per as i32, FLOAT, 0, stride, (k as usize * 16) as *const c_void);
                    if *divisor > 0 {
                        (gl.glVertexAttribDivisor)(at, *divisor);
                    }
                }
            }
            if !idx.is_empty() {
                self.buffer(ELEMENT_BUFFER, bytes(idx));
            }
            (gl.glBindVertexArray)(0);
        }
        let n = if idx.is_empty() { attrs[0].2.len() / attrs[0].1 } else { idx.len() };
        Vao { id, n: n as i32, indexed: !idx.is_empty() }
    }

    /// `m` as `p` takes it: the names of its position, normal and
    /// coordinates.
    pub fn mesh(&self, p: u32, m: &Mesh, names: [&str; 3]) -> Vao {
        let uv = m.uv.iter().flatten().map(|&v| v as f32).collect();
        self.vao(p, &[(names[0], 3, f3(&m.pos), 0), (names[1], 3, f3(&m.n), 0), (names[2], 2, uv, 0)], &m.idx)
    }

    pub fn draw(&self, v: Vao) {
        self.draw_as(TRIANGLES, v, 1);
    }

    pub fn draw_as(&self, mode: u32, v: Vao, instances: i32) {
        let gl = self.gl;
        // SAFETY: a vertex array of this context, drawn within its buffers.
        unsafe {
            (gl.glBindVertexArray)(v.id);
            if !v.indexed {
                (gl.glDrawArrays)(mode, 0, v.n);
            } else if instances > 1 {
                (gl.glDrawElementsInstanced)(mode, v.n, UNSIGNED_SHORT, std::ptr::null(), instances);
            } else {
                (gl.glDrawElements)(mode, v.n, UNSIGNED_SHORT, std::ptr::null());
            }
        }
    }

    fn at(&self, p: u32, name: &str) -> i32 {
        self.hash(name.as_bytes());
        let c = CString::new(name).expect("a name without NUL");
        // SAFETY: a NUL-terminated name.
        let l = unsafe { (self.gl.glGetUniformLocation)(p, c.as_ptr()) };
        if l < 0 {
            /* not used by the program, or a mistake here: in the scene's log */
            println!("no uniform {name}");
        }
        l
    }

    /// The uniform `name` (of the current program `p`), `n` components a
    /// value: a scalar, a vector, or an array of them.
    pub fn set(&self, p: u32, name: &str, n: usize, v: &[f32]) {
        let l = self.at(p, name);
        self.hash(bytes(v));
        let gl = self.gl;
        let f = [gl.glUniform1fv, gl.glUniform2fv, gl.glUniform3fv, gl.glUniform4fv][n - 1];
        // SAFETY: `v` holds the count given.
        unsafe { f(l, (v.len() / n) as i32, v.as_ptr()) };
    }

    pub fn set3(&self, p: u32, name: &str, v: super::math::V3) {
        self.set(p, name, 3, &f3(&[v]));
    }

    pub fn int(&self, p: u32, name: &str, v: i32) {
        let l = self.at(p, name);
        self.hash(&v.to_le_bytes());
        // SAFETY: a plain GL call.
        unsafe { (self.gl.glUniform1i)(l, v) };
    }

    pub fn m4(&self, p: u32, name: &str, m: &[M4]) {
        let l = self.at(p, name);
        let v: Vec<f32> = m.iter().flat_map(M4::flat).collect();
        self.hash(bytes(&v));
        // SAFETY: `v` holds the matrices counted.
        unsafe { (self.gl.glUniformMatrix4fv)(l, m.len() as i32, 0, v.as_ptr()) };
    }

    pub fn m3(&self, p: u32, name: &str, v: &[f32]) {
        let l = self.at(p, name);
        self.hash(bytes(v));
        assert_eq!(v.len(), 9);
        // SAFETY: nine floats.
        unsafe { (self.gl.glUniformMatrix3fv)(l, 1, 0, v.as_ptr()) };
    }

    /// The three matrices of the shaders that take `mvp`, `model`, `nmat`.
    pub fn place(&self, p: u32, names: [&str; 3], view_proj: M4, model: M4) {
        self.m4(p, names[0], &[view_proj]);
        self.m4(p, names[1], &[model]);
        self.m3(p, names[2], &model.flat3());
    }

    /// A new texture bound to `unit`, sampled by the uniform `name`.
    fn texture(&self, p: u32, name: &str, unit: u32, target: u32, min: i32, wrap: i32) -> u32 {
        let gl = self.gl;
        self.int(p, name, unit as i32);
        let mut t = 0;
        // SAFETY: plain GL calls.
        unsafe {
            (gl.glActiveTexture)(TEXTURE0 + unit);
            (gl.glGenTextures)(1, &mut t);
            (gl.glBindTexture)(target, t);
            (gl.glTexParameteri)(target, MIN_FILTER, min);
            (gl.glTexParameteri)(target, MAG_FILTER, if min == NEAREST { NEAREST } else { LINEAR });
            (gl.glTexParameteri)(target, WRAP_S, wrap);
            (gl.glTexParameteri)(target, WRAP_T, wrap);
        }
        t
    }

    #[allow(clippy::too_many_arguments)] /* glTexImage2D's own */
    fn level(&self, target: u32, level: usize, inner: u32, w: usize, h: usize, format: u32, ty: u32, data: &[u8]) {
        self.hash(data);
        let (l, i, w, h) = (level as i32, inner as i32, w as i32, h as i32);
        // SAFETY: `data` holds the texels of this size and format.
        unsafe { (self.gl.glTexImage2D)(target, l, i, w, h, 0, format, ty, data.as_ptr().cast()) };
    }

    /// An image with its levels, repeating or clamped, filtered.
    pub fn image(&self, p: u32, name: &str, unit: u32, i: &Image, wrap: i32) {
        let min = if i.levels.len() > 1 { LINEAR_MIPMAP_LINEAR } else { LINEAR };
        self.texture(p, name, unit, TEXTURE_2D, min, wrap);
        for (k, l) in i.levels.iter().enumerate() {
            self.level(TEXTURE_2D, k, RGBA, i.w >> k, i.w >> k, RGBA, UNSIGNED_BYTE, l);
        }
    }

    /// One level of bytes: RGBA or ALPHA.
    pub fn plain(&self, p: u32, name: &str, unit: u32, size: [usize; 2], format: u32, data: &[u8]) {
        self.texture(p, name, unit, TEXTURE_2D, LINEAR, CLAMP);
        self.level(TEXTURE_2D, 0, format, size[0], size[1], format, UNSIGNED_BYTE, data);
    }

    /// One level of RGBA floats, kept as `inner`.
    pub fn floats(&self, p: u32, name: &str, unit: u32, w: usize, inner: u32, data: &[f32]) {
        let min = if inner == RGBA32F { NEAREST } else { LINEAR };
        self.texture(p, name, unit, TEXTURE_2D, min, CLAMP);
        self.level(TEXTURE_2D, 0, inner, w, w, RGBA, FLOAT, bytes(data));
    }

    /// The sky's cube map, with its levels.
    pub fn sky(&self, p: u32, name: &str, unit: u32) {
        self.texture(p, name, unit, TEXTURE_CUBE, LINEAR_MIPMAP_LINEAR, CLAMP);
        for k in 0..9 {
            let w = 256 >> k;
            for f in 0..6 {
                self.level(CUBE_FACE + f, k, RGBA, w, w, RGBA, UNSIGNED_BYTE, &sky_face(f as usize, w));
            }
        }
    }

    /// A framebuffer of `w` a side drawn into and then sampled as `name`:
    /// a depth texture alone (`colour` false, not filtered), or a colour
    /// texture with a depth buffer. The unit is bound again by
    /// [`Cx::bind`] in a frame whose passes share it.
    pub fn target(&self, p: u32, name: &str, unit: u32, w: usize, colour: bool, min: i32) -> (u32, u32) {
        let gl = self.gl;
        let t = self.texture(p, name, unit, TEXTURE_2D, min, CLAMP);
        let (mut f, mut r) = (0, 0);
        let s = w as i32;
        // SAFETY: plain GL calls; no texel data is given.
        unsafe {
            (gl.glGenFramebuffers)(1, &mut f);
            (gl.glBindFramebuffer)(FRAMEBUFFER, f);
            if colour {
                (gl.glTexImage2D)(TEXTURE_2D, 0, RGBA as i32, s, s, 0, RGBA, UNSIGNED_BYTE, std::ptr::null());
                (gl.glFramebufferTexture2D)(FRAMEBUFFER, COLOR0, TEXTURE_2D, t, 0);
                (gl.glGenRenderbuffers)(1, &mut r);
                (gl.glBindRenderbuffer)(RENDERBUFFER, r);
                (gl.glRenderbufferStorage)(RENDERBUFFER, DEPTH_COMPONENT24, s, s);
                (gl.glFramebufferRenderbuffer)(FRAMEBUFFER, DEPTH_ATTACHMENT, RENDERBUFFER, r);
            } else {
                let inner = DEPTH_COMPONENT24 as i32;
                (gl.glTexImage2D)(TEXTURE_2D, 0, inner, s, s, 0, DEPTH_COMPONENT, UNSIGNED_INT, std::ptr::null());
                (gl.glFramebufferTexture2D)(FRAMEBUFFER, DEPTH_ATTACHMENT, TEXTURE_2D, t, 0);
            }
            let st = (gl.glCheckFramebufferStatus)(FRAMEBUFFER);
            if st != COMPLETE {
                self.note(format!("framebuffer for {name}: status {st:#x}"));
            }
        }
        (f, t)
    }

    /// A framebuffer of `w` a side with a depth buffer and a texture a
    /// colour target, of each (internal format, format, type) given, drawn
    /// into together. The textures are not filtered. With `level`, every
    /// second target is level 1 of a texture of `2 * w` a side, sampled at
    /// that level alone.
    pub fn targets(&self, w: usize, of: &[(u32, u32, u32)], level: bool) -> (u32, Vec<u32>) {
        let gl = self.gl;
        let s = w as i32;
        let (mut f, mut r) = (0, 0);
        // SAFETY: plain GL calls; no texel data is given, and the draw
        // buffers' list lives across its call.
        unsafe {
            (gl.glGenFramebuffers)(1, &mut f);
            (gl.glBindFramebuffer)(FRAMEBUFFER, f);
            (gl.glActiveTexture)(TEXTURE0);
            let all: Vec<u32> = (0..of.len() as u32).map(|k| COLOR0 + k).collect();
            let textures = of.iter().zip(&all).map(|(&(inner, format, ty), &at)| {
                let level = i32::from(level && (at - COLOR0) % 2 == 1);
                let mut t = 0;
                (gl.glGenTextures)(1, &mut t);
                (gl.glBindTexture)(TEXTURE_2D, t);
                for l in 0..=level {
                    let s = s << level >> l;
                    (gl.glTexImage2D)(TEXTURE_2D, l, inner as i32, s, s, 0, format, ty, std::ptr::null());
                }
                (gl.glTexParameteri)(TEXTURE_2D, BASE_LEVEL, level);
                (gl.glTexParameteri)(TEXTURE_2D, MAX_LEVEL, level);
                for (what, v) in [(MIN_FILTER, NEAREST), (MAG_FILTER, NEAREST), (WRAP_S, CLAMP), (WRAP_T, CLAMP)] {
                    (gl.glTexParameteri)(TEXTURE_2D, what, v);
                }
                (gl.glFramebufferTexture2D)(FRAMEBUFFER, at, TEXTURE_2D, t, level);
                t
            });
            let textures = textures.collect();
            (gl.glDrawBuffers)(all.len() as i32, all.as_ptr());
            (gl.glGenRenderbuffers)(1, &mut r);
            (gl.glBindRenderbuffer)(RENDERBUFFER, r);
            (gl.glRenderbufferStorage)(RENDERBUFFER, DEPTH_COMPONENT24, s, s);
            (gl.glFramebufferRenderbuffer)(FRAMEBUFFER, DEPTH_ATTACHMENT, RENDERBUFFER, r);
            let st = (gl.glCheckFramebufferStatus)(FRAMEBUFFER);
            if st != COMPLETE {
                self.note(format!("framebuffer of {} targets: status {st:#x}", of.len()));
            }
            (f, textures)
        }
    }

    /// Start drawing into `fbo` as [`Cx::pass`] does, with each colour target
    /// cleared by itself: to floats, or an integer one to an integer.
    pub fn pass_targets(&self, fbo: u32, w: usize, clear: &[Result<[f32; 4], [u32; 4]>]) {
        let gl = self.gl;
        // SAFETY: plain GL calls; each value lives across its call.
        unsafe {
            (gl.glBindFramebuffer)(FRAMEBUFFER, fbo);
            (gl.glViewport)(0, 0, w as i32, w as i32);
            (gl.glEnable)(DEPTH_TEST);
            (gl.glDepthFunc)(LEQUAL);
            (gl.glDisable)(BLEND);
            for (k, c) in clear.iter().enumerate() {
                match c {
                    Ok(v) => (gl.glClearBufferfv)(COLOR, k as i32, v.as_ptr()),
                    Err(v) => (gl.glClearBufferuiv)(COLOR, k as i32, v.as_ptr()),
                }
            }
            (gl.glClearBufferfv)(DEPTH, 0, [1.0f32].as_ptr());
        }
    }

    /// Bind texture `t` (0: none, for a pass that draws into it) to `unit`.
    pub fn bind(&self, unit: u32, t: u32) {
        // SAFETY: plain GL calls.
        unsafe {
            (self.gl.glActiveTexture)(TEXTURE0 + unit);
            (self.gl.glBindTexture)(TEXTURE_2D, t);
        }
    }

    /// Start drawing into `fbo`, `w` a side, cleared to `colour`, with the
    /// depth test on and blending off.
    pub fn pass(&self, fbo: u32, w: usize, colour: [f32; 4]) {
        let gl = self.gl;
        // SAFETY: plain GL calls.
        unsafe {
            (gl.glBindFramebuffer)(FRAMEBUFFER, fbo);
            (gl.glViewport)(0, 0, w as i32, w as i32);
            (gl.glClearColor)(colour[0], colour[1], colour[2], colour[3]);
            (gl.glEnable)(DEPTH_TEST);
            (gl.glDepthFunc)(LEQUAL);
            (gl.glDisable)(BLEND);
            (gl.glClear)(COLOR_BIT | DEPTH_BIT);
        }
    }

    /// The picture itself: [`Cx::pass`] on its framebuffer.
    pub fn picture(&self, colour: [f32; 3]) {
        self.pass(self.fbo, SIZE, [colour[0], colour[1], colour[2], 1.0]);
    }

    /// Blend colour by (`s`, `d`) without the depth test; the alpha channel
    /// is always "over".
    pub fn blend(&self, s: u32, d: u32) {
        // SAFETY: plain GL calls.
        unsafe {
            (self.gl.glDisable)(DEPTH_TEST);
            (self.gl.glEnable)(BLEND);
            (self.gl.glBlendFuncSeparate)(s, d, ONE, ONE_MINUS_SRC_ALPHA);
        }
    }
}

/// A shader's or program's whole log, on one line.
///
/// # Safety
///
/// `get` is the matching function of a current context.
unsafe fn log(get: unsafe extern "C" fn(u32, i32, *mut i32, *mut c_char), o: u32) -> String {
    let mut b = vec![0u8; 8192];
    let mut n = 0;
    // SAFETY: a buffer of the size given.
    unsafe { get(o, b.len() as i32, &mut n, b.as_mut_ptr().cast()) };
    let s = String::from_utf8_lossy(&b[..(n.max(0) as usize).min(b.len())]).into_owned();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
