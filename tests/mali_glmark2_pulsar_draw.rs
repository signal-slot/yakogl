// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test: glmark2's pulsar scene draw on the Mali back end
//! (plan #367). Pulsar draws many translucent quads in one frame, each with
//! its own rotation and scale uniforms, a per-vertex colour attribute, blending
//! `GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA`, depth test off, and, in its textured
//! variant, one 2D texture modulated by the colour. The shaders are written for
//! this test (glmark2's text is GPL and is not copied); only the shape is the
//! same. The rotation is passed as a precomputed (cos, sin) pair.
//!
//! Checked: both variants compile and link on the Mali compiler (or the
//! refusal is pinned), every quad of the frame raises no GL error and reaches
//! the back end with the blend codes, depth off, and the per-quad uniform
//! values read back from the program. The host has no Mali OSAL, so
//! `mali_draw` ends at `-ENODEV` and no pixel is written (as
//! `tests/mali_glmark2_blend_draw.rs`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_pulsar_draw
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::mali::backend::{mali_draw, yakogl_backend_mali};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::{SHC_BF_INV_SRC_ALPHA, SHC_BF_SRC_ALPHA, SHC_BLEND_ADD};
use yakogl::util::ENODEV;

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = Box::leak(vec![0u8; size].into_boxed_slice()).as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}

/// What the back end was handed for the draw's texture, and what the Mali
/// made of the draw.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
struct Seen {
    blend: bool,
    src_rgb: u8,
    dst_rgb: u8,
    src_a: u8,
    dst_a: u8,
    eq_rgb: u8,
    eq_a: u8,
    depth_test: bool,
    depth_write: bool,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 {
        return 0;
    }
    let mali = mali_draw(d);
    SEEN.lock().unwrap().push(Seen {
        blend: d.blend,
        src_rgb: d.blend_src_rgb,
        dst_rgb: d.blend_dst_rgb,
        src_a: d.blend_src_alpha,
        dst_a: d.blend_dst_alpha,
        eq_rgb: d.blend_eq_rgb,
        eq_a: d.blend_eq_alpha,
        depth_test: d.depth_test,
        depth_write: d.depth_write,
        mali,
    });
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// The Mali's table with the stand-in's own entries (a draw that records, a
/// heap base, no hardware to start or wait for).
fn stand_in() -> &'static YakoglBackend {
    let m = &yakogl_backend_mali;
    Box::leak(Box::new(YakoglBackend {
        name: m.name,
        native_attrib_formats: m.native_attrib_formats,
        rt_rgba8888_is_bgra: m.rt_rgba8888_is_bgra,
        mip_level_align: m.mip_level_align,
        compressed_blocks_in_rows: m.compressed_blocks_in_rows,
        native_layered_textures: m.native_layered_textures,
        front_facing_shader_variant: m.front_facing_shader_variant,
        etc1_decoded_at_upload: m.etc1_decoded_at_upload,
        init: Some(b_init),
        shutdown: None,
        draw: Some(b_draw),
        flush: Some(b_ok),
        finish: Some(b_ok),
        finish_previous: None,
        kick_id: None,
        kick_pending: None,
        heap_base: Some(b_heap_base),
        counters: None,
        texture_released: None,
        surface_swapped: None,
        texture_uploaded: None,
        max_instance_divisor: m.max_instance_divisor,
        wait_kick: None,
        samples_texel_copies: m.samples_texel_copies,
        attachment_gone: None,
        depth_resolve: None,
        query_begin: None,
        query_end: None,
        query_result: None,
        generate_mipmap: m.generate_mipmap,
        return_mipmap_chain: m.return_mipmap_chain,
        linear_row_align: m.linear_row_align,
        uniforms_host_only: m.uniforms_host_only,
        ds_write: None,
        stencil_resolve: None,
        max_samples: m.max_samples,
        max_index_size: 0,
    }))
}

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics or leaked; the lock above serialises
        // the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = stand_in();
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

const DST: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

/// An RGBA8 texture and a 16-bit depth renderbuffer as a framebuffer's
/// attachments, cleared to `DST` and depth 1.0.
fn target(w: i32, h: i32) -> (GLuint, GLuint, GLuint) {
    let (mut fbo, mut tex, mut rb) = (0, 0, 0);
    // SAFETY: room for one name each; null texels allocate the image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, w, h);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, w, h);
        glClearColor(DST[0], DST[1], DST[2], DST[3]);
        glClearDepthf(1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    }
    assert_eq!(err(), GL_NO_ERROR, "target set-up");
    (fbo, tex, rb)
}

fn release(t: (GLuint, GLuint, GLuint)) {
    // SAFETY: names this test made.
    unsafe {
        glDisable(GL_BLEND);
        glDisable(GL_DEPTH_TEST);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &t.0);
        glDeleteTextures(1, &t.1);
        glDeleteRenderbuffers(1, &t.2);
    }
}

const VS: &str = "attribute vec2 a_pos;
attribute vec4 a_color;
attribute vec2 a_uv;
uniform vec2 u_rot;
uniform vec2 u_scale;
uniform vec2 u_offset;
varying vec4 v_color;
varying vec2 v_uv;
void main()
{
    vec2 p = a_pos * u_scale;
    vec2 r = vec2(p.x * u_rot.x - p.y * u_rot.y, p.x * u_rot.y + p.y * u_rot.x);
    gl_Position = vec4(r + u_offset, 0.0, 1.0);
    v_color = a_color;
    v_uv = a_uv;
}
";
const FS_PLAIN: &str = "precision mediump float;
varying vec4 v_color;
void main()
{
    gl_FragColor = v_color;
}
";
const FS_TEX: &str = "precision mediump float;
uniform sampler2D u_tex;
varying vec4 v_color;
varying vec2 v_uv;
void main()
{
    gl_FragColor = v_color * texture2D(u_tex, v_uv);
}
";

/// A unit quad (two triangles): x, y, r, g, b, a, u, v.
static QUAD: [f32; 48] = [
    -0.5, -0.5, 1.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.5, -0.5, 0.0, 1.0, 0.0, 0.5, 1.0, 0.0, -0.5, 0.5, 0.0, 0.0, 1.0, 0.5,
    0.0, 1.0, -0.5, 0.5, 0.0, 0.0, 1.0, 0.5, 0.0, 1.0, 0.5, -0.5, 0.0, 1.0, 0.0, 0.5, 1.0, 0.0, 0.5, 0.5, 1.0, 1.0,
    1.0, 0.5, 1.0, 1.0,
];

const QUADS: usize = 24;

/// The per-quad uniforms the scene sets: (cos, sin), scale and offset.
fn quad_uniforms(i: usize) -> ([f32; 2], [f32; 2], [f32; 2]) {
    let a = i as f32 * 0.25;
    (
        [a.cos(), a.sin()],
        [0.25 + i as f32 * 0.03, 0.25 + i as f32 * 0.02],
        [i as f32 * 0.05 - 0.6, 0.5 - i as f32 * 0.04],
    )
}

/// Compile and link without asserting: `Err` carries the compile or link log.
fn try_program(vs: &str, fs: &str) -> Result<GLuint, String> {
    let mut sh = [0; 2];
    for (k, (ty, text)) in [(GL_VERTEX_SHADER, vs), (GL_FRAGMENT_SHADER, fs)].into_iter().enumerate() {
        let text = CString::new(text).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            if ok != 1 {
                let mut log = [0u8; 512];
                let mut n: GLsizei = 0;
                glGetShaderInfoLog(s, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
                return Err(String::from_utf8_lossy(&log[..n as usize]).into_owned());
            }
            sh[k] = s;
        }
    }
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, sh[0]);
        glAttachShader(p, sh[1]);
        for (i, a) in [c"a_pos", c"a_color", c"a_uv"].iter().enumerate() {
            glBindAttribLocation(p, i as GLuint, a.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok != 1 {
            return Err("link failed".into());
        }
        glUseProgram(p);
        Ok(p)
    }
}

fn loc(p: GLuint, name: &core::ffi::CStr) -> GLint {
    // SAFETY: plain GL call.
    unsafe { glGetUniformLocation(p, name.as_ptr()) }
}

fn get2(p: GLuint, l: GLint) -> [f32; 2] {
    let mut v = [0f32; 2];
    // SAFETY: room for a vec2.
    unsafe { glGetUniformfv(p, l, v.as_mut_ptr()) };
    v
}

/// Draw the frame: `QUADS` quads, each with its own uniforms; returns the
/// uniforms read back after each draw.
fn frame(p: GLuint, textured: bool) -> Vec<([f32; 2], [f32; 2], [f32; 2])> {
    let (lr, ls, lo) = (loc(p, c"u_rot"), loc(p, c"u_scale"), loc(p, c"u_offset"));
    assert!(lr >= 0 && ls >= 0 && lo >= 0);
    let stride = 8 * 4;
    let base = QUAD.as_ptr() as *const u8;
    let mut back = Vec::new();
    // SAFETY: QUAD is static; the strides and offsets stay inside it.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        glDisable(GL_DEPTH_TEST);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, stride, base as *const c_void);
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, stride, base.add(8) as *const c_void);
        glVertexAttribPointer(2, 2, GL_FLOAT, 0, stride, base.add(24) as *const c_void);
        for a in 0..3 {
            glEnableVertexAttribArray(a);
        }
        if textured {
            glUniform1i(loc(p, c"u_tex"), 0);
        }
        for i in 0..QUADS {
            let (r, s, o) = quad_uniforms(i);
            glUniform2f(lr, r[0], r[1]);
            glUniform2f(ls, s[0], s[1]);
            glUniform2f(lo, o[0], o[1]);
            glDrawArrays(GL_TRIANGLES, 0, 6);
            back.push((get2(p, lr), get2(p, ls), get2(p, lo)));
        }
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "the frame");
    back
}

fn texture() -> GLuint {
    let mut t = 0;
    let texels = [255u8; 4 * 4 * 4];
    // SAFETY: room for one name; 4x4 RGBA texels.
    unsafe {
        glGenTextures(1, &mut t);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
    }
    assert_eq!(err(), GL_NO_ERROR, "texture");
    t
}

fn check_frame(seen: &[Seen], back: &[([f32; 2], [f32; 2], [f32; 2])]) {
    assert_eq!(seen.len(), QUADS, "one back-end draw per quad");
    for s in seen {
        assert!(s.blend && !s.depth_test, "{s:?}");
        let c = |v: u8| u32::from(v);
        assert_eq!((c(s.src_rgb), c(s.dst_rgb)), (SHC_BF_SRC_ALPHA, SHC_BF_INV_SRC_ALPHA), "{s:?}");
        assert_eq!((c(s.src_a), c(s.dst_a)), (SHC_BF_SRC_ALPHA, SHC_BF_INV_SRC_ALPHA), "{s:?}");
        assert_eq!((c(s.eq_rgb), c(s.eq_a)), (SHC_BLEND_ADD, SHC_BLEND_ADD), "{s:?}");
        assert_eq!(s.mali, -ENODEV, "the Mali takes the draw");
    }
    assert_eq!(back.len(), QUADS);
    for (i, b) in back.iter().enumerate() {
        assert_eq!(*b, quad_uniforms(i), "quad {i}'s own uniforms");
    }
    assert_ne!(back[0].0, back[1].0, "the rotation differs per quad");
}

fn run(fs: &str, textured: bool) -> Result<(), String> {
    let _g = context();
    let t = target(8, 8);
    let tex = if textured { Some(texture()) } else { None };
    let p = match try_program(VS, fs) {
        Ok(p) => p,
        Err(e) => {
            release(t);
            return Err(e);
        }
    };
    SEEN.lock().unwrap().clear();
    let back = frame(p, textured);
    let seen = core::mem::take(&mut *SEEN.lock().unwrap());
    check_frame(&seen, &back);
    // SAFETY: names this test made.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(p);
        if let Some(t) = tex {
            glDeleteTextures(1, &t);
        }
    }
    release(t);
    assert_eq!(err(), GL_NO_ERROR, "release");
    Ok(())
}

#[test]
fn plain_pulsar_frame() {
    match run(FS_PLAIN, false) {
        Ok(()) => {}
        Err(e) => panic!("the plain variant is refused: {e}"),
    }
}

#[test]
fn textured_pulsar_frame() {
    match run(FS_TEX, true) {
        Ok(()) => {}
        Err(e) => panic!("the textured variant is refused: {e}"),
    }
}

#[test]
fn per_quad_uniforms_differ() {
    let all: Vec<_> = (0..QUADS).map(quad_uniforms).collect();
    for i in 1..QUADS {
        assert_ne!(all[i], all[i - 1]);
    }
}
