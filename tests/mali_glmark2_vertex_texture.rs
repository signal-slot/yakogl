// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test: the vertex texture limits and a vertex texture
//! look-up on the Mali back end, the shape of glmark2-es2's terrain scene
//! (plan #367), whose vertex shader (18bc) displaces a grid by a height map
//! it samples twice (the TEX_VERTEX family). The shaders are written for this
//! test; no glmark2 text is copied.
//!
//! - GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS, GL_MAX_TEXTURE_IMAGE_UNITS and
//!   GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS are pinned (16, 16, 32);
//! - a vertex shader that displaces its vertices by
//!   `texture2D(u_height, a_uv).r` (one look-up) compiles, links and draws;
//! - the same with two look-ups of the height map, as terrain makes, and
//!   with a fragment texture beside the vertex one.
//!
//! Level reached: link plus draw submission, as in
//! `tests/mali_glmark2_scene_draw.rs`. The host has no Mali OSAL, so the
//! stand-in back end hands the draw to `mali_draw`, which takes it and ends
//! at `-ENODEV`; no shader executes, so the displaced positions cannot be
//! read back here (the board run, target:nanopc-t6, sees them). What is
//! checked in their place is what decides them: the height map reaches the
//! Mali as the draw's vertex texture (its size, filter and
//! completeness) and not as a fragment texture, the draw and glReadPixels
//! raise no GL error.
//!
//! Not a tools/check.sh row (a later check-rows item adds it).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_vertex_texture
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, *};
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

/// What the back end was handed for the draw's textures, and what the Mali
/// made of the draw.
#[derive(Clone, Copy, Debug)]
struct Seen {
    num_fs: u8,
    num_vs: u8,
    /// The first vertex texture's bind (told by its size: the bind's
    /// `unit` is not the GL unit).
    type_: u8,
    width: u32,
    height: u32,
    linear_filter: u8,
    mip_filter: u8,
    incomplete: u8,
    /// The first fragment texture's width (0 without one).
    fs_width: u32,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 {
        return 0;
    }
    let t = &d.vs_textures[0];
    let mali = mali_draw(d);
    SEEN.lock().unwrap().push(Seen {
        num_fs: d.num_textures,
        num_vs: d.num_vs_textures,
        type_: t.type_,
        width: t.width,
        height: t.height,
        linear_filter: t.linear_filter,
        mip_filter: t.mip_filter,
        incomplete: t.incomplete,
        fs_width: if d.num_textures > 0 { d.textures[0].width } else { 0 },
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

/// Compile one shader: its name, or the info log of a refusal.
fn shader(ty: GLenum, text: &str) -> Result<GLuint, String> {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        if ok == 1 {
            return Ok(s);
        }
        let mut log = [0u8; 1024];
        let mut n: GLsizei = 0;
        glGetShaderInfoLog(s, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        glDeleteShader(s);
        Err(String::from_utf8_lossy(&log[..n as usize]).into_owned())
    }
}

/// Compile, link and use a program with `a_pos` at 0 and `a_uv` at 1.
fn program(vs: &str, fs: &str) -> GLuint {
    let v = shader(GL_VERTEX_SHADER, vs).unwrap_or_else(|log| panic!("the vertex shader is refused: {log}"));
    let f = shader(GL_FRAGMENT_SHADER, fs).unwrap_or_else(|log| panic!("the fragment shader is refused: {log}"));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_pos".as_ptr());
        glBindAttribLocation(p, 1, c"a_uv".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut log = [0u8; 1024];
        let mut n: GLsizei = 0;
        glGetProgramInfoLog(p, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        assert_eq!(ok, 1, "link failed: {}", String::from_utf8_lossy(&log[..n as usize]));
        glUseProgram(p);
        p
    }
}

/// An RGBA8 texture as the colour attachment of a framebuffer.
fn target(w: i32, h: i32) -> (GLuint, GLuint) {
    let (mut fbo, mut tex) = (0, 0);
    // SAFETY: room for one name each; null texels allocate the image.
    unsafe {
        glActiveTexture(GL_TEXTURE0 + 7);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindTexture(GL_TEXTURE_2D, 0);
        glViewport(0, 0, w, h);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert_eq!(err(), GL_NO_ERROR, "target set-up");
    (fbo, tex)
}

/// A `w` x `h` RGBA8 height map on texture unit `unit`, nearest and clamped
/// (terrain's is a render target the vertex stage reads at level 0): the red
/// channel rises along x.
fn height_map(unit: u32, w: i32, h: i32) -> GLuint {
    let mut tex = 0;
    let texels: Vec<u8> = (0..w * h).flat_map(|i| [((i % w) * 255 / (w - 1)) as u8, 0, 0, 0xff]).collect();
    // SAFETY: room for one name; the texels cover w x h RGBA.
    unsafe {
        glGenTextures(1, &mut tex);
        glActiveTexture(GL_TEXTURE0 + unit);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
    }
    assert_eq!(err(), GL_NO_ERROR, "the height map");
    tex
}

/// Two triangles over the whole target: position (xyz) and a coordinate.
static POS: [f32; 18] =
    [-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, -1.0, 1.0, 0.0, -1.0, 1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0];
static UV: [f32; 12] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0];

/// Draw the quad, read back one pixel; returns the draw's and the read's GL
/// errors, and what the Mali was handed.
fn draw() -> (GLenum, GLenum, Seen) {
    SEEN.lock().unwrap().clear();
    let mut px = [0u8; 4];
    // SAFETY: the arrays are static; `px` holds one RGBA8 pixel.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 3, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, 2, GL_FLOAT, 0, 0, UV.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    let de = err();
    // SAFETY: one pixel into `px`.
    unsafe { glReadPixels(4, 4, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast()) };
    let re = err();
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    (de, re, *s.last().expect("the draw reached the back end"))
}

fn release(fbo: GLuint, names: &[GLuint]) {
    // SAFETY: names the calling test made.
    unsafe {
        glUseProgram(0);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(names.len() as GLsizei, names.as_ptr());
        glActiveTexture(GL_TEXTURE0);
    }
}

/// One look-up: the height map's red channel lifts the vertex along z.
const ONE_VS: &str = "attribute vec3 a_pos;
attribute vec2 a_uv;
uniform sampler2D u_height;
void main()
{
    float h = texture2D(u_height, a_uv).r;
    gl_Position = vec4(a_pos.x, a_pos.y, a_pos.z + h, 1.0);
}
";
/// Two look-ups, terrain's shape: the height at the vertex and at a
/// neighbour a uniform step away, both added to the position.
const TWO_VS: &str = "attribute vec3 a_pos;
attribute vec2 a_uv;
uniform sampler2D u_height;
uniform vec2 u_step;
void main()
{
    float h0 = texture2D(u_height, a_uv).r;
    float h1 = texture2D(u_height, a_uv + u_step).r;
    gl_Position = vec4(a_pos.x, a_pos.y, a_pos.z + h0 + h1, 1.0);
}
";
/// One look-up and the coordinate handed on to a fragment look-up.
const BOTH_VS: &str = "attribute vec3 a_pos;
attribute vec2 a_uv;
uniform sampler2D u_height;
varying mediump vec2 v_uv;
void main()
{
    float h = texture2D(u_height, a_uv).r;
    gl_Position = vec4(a_pos.x, a_pos.y, a_pos.z + h, 1.0);
    v_uv = a_uv;
}
";
const FLAT_FS: &str = "precision mediump float;
uniform vec4 u_color;
void main()
{
    gl_FragColor = u_color;
}
";
const TEX_FS: &str = "precision mediump float;
uniform sampler2D u_tex;
varying mediump vec2 v_uv;
void main()
{
    gl_FragColor = texture2D(u_tex, v_uv);
}
";

fn get(pname: GLenum) -> GLint {
    let mut v: GLint = -1;
    // SAFETY: room for one integer.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
}

/// The limits glmark2 and a terrain-style program meet: the vertex stage has
/// texture units at all (ES 2.0 allows 0), and the combined count holds both
/// stages' units.
#[test]
fn vertex_texture_limits_are_pinned() {
    let _g = context();
    assert_eq!(get(GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS), 16);
    assert_eq!(get(GL_MAX_TEXTURE_IMAGE_UNITS), 16);
    assert_eq!(get(GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS), 32);
    assert_eq!(err(), GL_NO_ERROR);
}

#[test]
fn one_vertex_look_up_links_and_draws() {
    let _g = context();
    let (fbo, tex) = target(8, 8);
    let p = program(ONE_VS, FLAT_FS);
    let map = height_map(2, 4, 2);
    // SAFETY: the program in use has these uniforms.
    unsafe {
        glUniform1i(glGetUniformLocation(p, c"u_height".as_ptr()), 2);
        glUniform4f(glGetUniformLocation(p, c"u_color".as_ptr()), 1.0, 0.5, 0.25, 1.0);
    }
    assert_eq!(err(), GL_NO_ERROR, "the uniforms");
    let (de, re, s) = draw();
    assert_eq!((de, re), (GL_NO_ERROR, GL_NO_ERROR));
    assert_eq!((s.num_vs, s.num_fs), (1, 0), "the height map is the vertex stage's texture only");
    assert_eq!((s.type_, s.width, s.height), (GLES_TEXTYPE_2D, 4, 2), "GL unit 2's height map reached the Mali");
    assert_eq!((s.linear_filter, s.mip_filter, s.incomplete), (0, 0, 0), "nearest, one level, complete");
    assert_eq!(s.mali, -ENODEV, "the Mali takes the draw");
    release(fbo, &[tex, map]);
}

#[test]
fn two_vertex_look_ups_link_and_draw() {
    let _g = context();
    let (fbo, tex) = target(8, 8);
    let p = program(TWO_VS, FLAT_FS);
    let map = height_map(0, 4, 4);
    // SAFETY: the program in use has these uniforms.
    unsafe {
        glUniform1i(glGetUniformLocation(p, c"u_height".as_ptr()), 0);
        glUniform2f(glGetUniformLocation(p, c"u_step".as_ptr()), 0.25, 0.0);
        glUniform4f(glGetUniformLocation(p, c"u_color".as_ptr()), 1.0, 0.5, 0.25, 1.0);
    }
    assert_eq!(err(), GL_NO_ERROR, "the uniforms");
    let (de, re, s) = draw();
    assert_eq!((de, re), (GL_NO_ERROR, GL_NO_ERROR));
    assert_eq!((s.num_vs, s.num_fs), (1, 0), "two look-ups of one sampler are one vertex texture");
    assert_eq!((s.type_, s.width, s.height), (GLES_TEXTYPE_2D, 4, 4), "the height map reached the Mali");
    assert_eq!(s.incomplete, 0);
    assert_eq!(s.mali, -ENODEV, "the Mali takes the draw");
    release(fbo, &[tex, map]);
}

#[test]
fn a_vertex_and_a_fragment_texture_draw_together() {
    let _g = context();
    let (fbo, tex) = target(8, 8);
    let p = program(BOTH_VS, TEX_FS);
    let map = height_map(1, 4, 4);
    let colour = height_map(0, 2, 2);
    // SAFETY: the program in use has these uniforms.
    unsafe {
        glUniform1i(glGetUniformLocation(p, c"u_height".as_ptr()), 1);
        glUniform1i(glGetUniformLocation(p, c"u_tex".as_ptr()), 0);
    }
    assert_eq!(err(), GL_NO_ERROR, "the uniforms");
    let (de, re, s) = draw();
    assert_eq!((de, re), (GL_NO_ERROR, GL_NO_ERROR));
    assert_eq!((s.num_vs, s.num_fs), (1, 1), "one texture a stage");
    assert_eq!((s.width, s.height), (4, 4), "the height map is the vertex stage's");
    assert_eq!(s.fs_width, 2, "the colour texture is the fragment stage's");
    assert_eq!(s.mali, -ENODEV, "the Mali takes the draw");
    release(fbo, &[tex, map, colour]);
}
