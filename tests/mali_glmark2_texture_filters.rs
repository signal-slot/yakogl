// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test of the three filters of glmark2-es2's texture scene
//! (texture-filter=nearest, linear and mipmap) through the Mali back end: a
//! power-of-two RGBA or RGB image, glGenerateMipmap, a min/mag filter pair,
//! then a quad smaller than the image (a 64x64 texture over the 8x8 window,
//! so the look-up minifies). The shaders are written for this test; no
//! glmark2 text is copied. NPOT chains are `tests/mali_npot_mip_gl.rs`'s;
//! this file stays with POT sizes.
//!
//! The stand-in back end (as in `tests/mali_glmark2_scene_draw.rs`) hands a
//! draw to `mali_draw`, which ends at `-ENODEV`; no shader executes on the
//! host, so a drawn pixel is not read. What is checked instead:
//!
//! - for each filter and each format the draw raises no GL error, the
//!   texture is complete and reaches the Mali with the filter words the
//!   look-up needs: nearest (min and mag nearest, no mip filter), linear
//!   (min and mag linear, no mip filter), mipmap (GL_LINEAR_MIPMAP_LINEAR:
//!   min and mag linear, trilinear), each with the 7 levels the texture
//!   holds (without a mip filter the Mali stays on level 0);
//! - the level a look-up would read: every level is uploaded as its own
//!   solid colour through glTexImage2D and read back through a framebuffer
//!   attached to that level, so a nearest or linear look-up (level 0 only)
//!   and a mipmap look-up (the level the minification selects, level 3 for
//!   64 texels over 8 pixels) have distinct, known colours;
//! - glGenerateMipmap replaces those hand-made levels with level 0's colour;
//! - a filter changed on a live texture takes effect at the next draw.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_texture_filters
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

/// What the back end was handed for the draw's texture, and what the Mali
/// made of the draw.
#[derive(Clone, Copy, Debug)]
struct Seen {
    type_: u8,
    width: u32,
    /// The mag filter is linear.
    mag_linear: u8,
    /// The min filter is linear within a level.
    min_linear: u8,
    /// 0 no mipmaps, 1 nearest level, 2 linear between levels.
    mip_filter: u8,
    mip_levels: u8,
    incomplete: u8,
    no_alpha: u8,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 {
        return 0;
    }
    let t = &d.textures[0];
    let mali = mali_draw(d);
    SEEN.lock().unwrap().push(Seen {
        type_: t.type_,
        width: t.width,
        mag_linear: t.linear_filter,
        min_linear: t.min_linear,
        mip_filter: t.mip_filter,
        mip_levels: t.mip_levels,
        incomplete: t.incomplete,
        no_alpha: t.no_alpha,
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

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        let mut log = [0u8; 512];
        let mut n: GLsizei = 0;
        glGetShaderInfoLog(s, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
        assert_eq!(ok, 1, "{text:?} did not compile: {}", String::from_utf8_lossy(&log[..n as usize]));
        s
    }
}

fn program(vs: &str, fs: &str, attribs: &[&core::ffi::CStr]) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        for (i, a) in attribs.iter().enumerate() {
            glBindAttribLocation(p, i as GLuint, a.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        p
    }
}

const TEX_VS: &str = "attribute vec3 a_pos;
attribute vec2 a_uv;
varying mediump vec2 v_uv;
void main()
{
    gl_Position = vec4(a_pos, 1.0);
    v_uv = a_uv;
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

static POS: [f32; 18] =
    [-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, -1.0, 1.0, 0.0, -1.0, 1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0];
static UV: [f32; 12] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0];

/// Draw the textured quad into the bound framebuffer; returns the draw's GL
/// error and what the Mali was handed for unit 0.
fn draw() -> (GLenum, Seen) {
    SEEN.lock().unwrap().clear();
    // SAFETY: the arrays are static.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 3, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, 2, GL_FLOAT, 0, 0, UV.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
    }
    let e = err();
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    (e, *s.last().expect("the draw reached the back end"))
}

/// The texture's side and its chain: 64, 32, 16, 8, 4, 2, 1.
const SIZE: i32 = 64;
const LEVELS: i32 = 7;

/// The solid colour of level `level`: every level differs from every other
/// in each of red, green and blue.
fn level_colour(level: i32) -> [u8; 4] {
    let l = level as u8;
    [10 + 40 * l, 250 - 30 * l, 5 + 17 * l, 255]
}

/// A `size` x `size` image of one colour with `n` bytes per texel (4 RGBA,
/// 3 RGB).
fn solid(size: i32, n: usize, colour: [u8; 4]) -> Vec<u8> {
    let mut v = Vec::with_capacity((size * size) as usize * n);
    for _ in 0..size * size {
        v.extend_from_slice(&colour[..n]);
    }
    v
}

/// The three filters of glmark2's texture scene, as (min, mag).
const NEAREST: (GLenum, GLenum) = (GL_NEAREST, GL_NEAREST);
const LINEAR: (GLenum, GLenum) = (GL_LINEAR, GL_LINEAR);
const MIPMAP: (GLenum, GLenum) = (GL_LINEAR_MIPMAP_LINEAR, GL_LINEAR);

fn set_filter((min, mag): (GLenum, GLenum)) {
    // SAFETY: plain GL calls on the bound texture.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, mag as GLint);
    }
    assert_eq!(err(), GL_NO_ERROR, "glTexParameteri");
}

/// A new texture on unit 0 with the filter set first (as glmark2 does), and
/// every level of the chain uploaded as its own solid colour.
fn upload_levels(fmt: GLenum, n: usize, filter: (GLenum, GLenum)) -> GLuint {
    let mut tex = 0;
    // SAFETY: room for one name; each image covers its level in `fmt`.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut tex);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, tex);
        set_filter(filter);
        for level in 0..LEVELS {
            let size = SIZE >> level;
            let texels = solid(size, n, level_colour(level));
            glTexImage2D(
                GL_TEXTURE_2D,
                level,
                fmt as GLint,
                size,
                size,
                0,
                fmt,
                GL_UNSIGNED_BYTE,
                texels.as_ptr().cast(),
            );
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "upload");
    tex
}

fn generate() {
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(err(), GL_NO_ERROR, "glGenerateMipmap");
}

/// Read the first texel of `level` of `tex` through a framebuffer; the
/// default framebuffer is bound again afterwards.
fn level_texel(tex: GLuint, level: i32) -> [u8; 4] {
    let (mut fbo, mut px) = (0, [0u8; 4]);
    // SAFETY: room for one name and one RGBA8 pixel.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, level);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "level {level}");
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
    }
    assert_eq!(err(), GL_NO_ERROR, "reading level {level}");
    px
}

/// The program in use, sampling unit 0.
fn setup() {
    let p = program(TEX_VS, TEX_FS, &[c"a_pos", c"a_uv"]);
    // SAFETY: the program in use has u_tex; the window is 8x8.
    unsafe {
        glUniform1i(glGetUniformLocation(p, c"u_tex".as_ptr()), 0);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, 8, 8);
    }
    assert_eq!(err(), GL_NO_ERROR, "set-up");
}

/// What the Mali must be handed for a filter: (mag linear, min linear, mip
/// filter). A mip filter of 0 is the Mali's `MipmapMode::NONE`: the look-up
/// stays on level 0 however many levels the texture holds.
fn words(filter: (GLenum, GLenum)) -> (u8, u8, u8) {
    match filter {
        NEAREST => (0, 0, 0),
        LINEAR => (1, 1, 0),
        _ => (1, 1, 2),
    }
}

/// One draw of the minified quad with the bound texture; checks the draw and
/// the words the Mali was handed for `filter`. `held` is the number of
/// levels the texture holds, which is handed over under every filter.
fn draw_checked(filter: (GLenum, GLenum), held: i32, no_alpha: u8, what: &str) {
    let (e, s) = draw();
    assert_eq!(e, GL_NO_ERROR, "{what}: the draw raises nothing");
    assert_eq!((s.type_, s.width, s.incomplete), (GLES_TEXTYPE_2D, SIZE as u32, 0), "{what}: complete");
    assert_eq!((s.mag_linear, s.min_linear, s.mip_filter), words(filter), "{what}: filter words");
    assert_eq!(i32::from(s.mip_levels), held, "{what}: levels held");
    assert_eq!(s.no_alpha, no_alpha, "{what}: alpha of the base format");
    assert_eq!(s.mali, -ENODEV, "{what}: the Mali takes the draw");
}

/// glmark2's order: filter, level 0, glGenerateMipmap, then the draw.
fn scene(fmt: GLenum, n: usize, filter: (GLenum, GLenum)) {
    let _g = context();
    setup();
    let tex = upload_levels(fmt, n, filter);
    // Before glGenerateMipmap each level holds its own colour, so the level
    // a look-up reads is known by its colour: level 0 for nearest and
    // linear, level 3 (64 texels over 8 pixels) for the mipmap filter.
    let mut seen = Vec::new();
    for level in 0..LEVELS {
        let px = level_texel(tex, level);
        assert_eq!(px, level_colour(level), "level {level} holds its own colour");
        assert!(!seen.contains(&px), "level {level} is distinct");
        seen.push(px);
    }
    draw_checked(filter, LEVELS, (n == 3) as u8, "hand-made chain");
    generate();
    for level in 0..LEVELS {
        assert_eq!(level_texel(tex, level), level_colour(0), "level {level} after glGenerateMipmap");
    }
    draw_checked(filter, LEVELS, (n == 3) as u8, "generated chain");
    // SAFETY: a name this test made.
    unsafe { glDeleteTextures(1, &tex) };
}

#[test]
fn nearest_rgba() {
    scene(GL_RGBA, 4, NEAREST);
}

#[test]
fn nearest_rgb() {
    scene(GL_RGB, 3, NEAREST);
}

#[test]
fn linear_rgba() {
    scene(GL_RGBA, 4, LINEAR);
}

#[test]
fn linear_rgb() {
    scene(GL_RGB, 3, LINEAR);
}

#[test]
fn mipmap_rgba() {
    scene(GL_RGBA, 4, MIPMAP);
}

#[test]
fn mipmap_rgb() {
    scene(GL_RGB, 3, MIPMAP);
}

/// A filter changed on a live texture is in force at the next draw, in every
/// order between the three.
#[test]
fn a_filter_change_takes_effect_at_the_next_draw() {
    let _g = context();
    setup();
    let tex = upload_levels(GL_RGBA, 4, NEAREST);
    generate();
    for filter in [NEAREST, MIPMAP, LINEAR, NEAREST, LINEAR, MIPMAP, NEAREST] {
        set_filter(filter);
        draw_checked(filter, LEVELS, 0, "after a change");
    }
    // SAFETY: a name this test made.
    unsafe { glDeleteTextures(1, &tex) };
}

/// Level 0 alone (no glGenerateMipmap, no further level) is complete under
/// nearest and linear, and incomplete under the mipmap filter (ES 2.0
/// 3.7.10), so the Mali is told to read black there.
#[test]
fn level_0_alone_is_complete_only_without_a_mipmap_filter() {
    let _g = context();
    setup();
    let mut tex = 0;
    let texels = solid(SIZE, 4, level_colour(0));
    // SAFETY: room for one name; the texels cover SIZE x SIZE RGBA.
    unsafe {
        glGenTextures(1, &mut tex);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            SIZE,
            SIZE,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            texels.as_ptr().cast(),
        );
    }
    for filter in [NEAREST, LINEAR] {
        set_filter(filter);
        draw_checked(filter, 1, 0, "level 0 alone");
    }
    set_filter(MIPMAP);
    let (e, s) = draw();
    assert_eq!((e, s.incomplete), (GL_NO_ERROR, 1), "a mipmap filter without a chain");
    // SAFETY: a name this test made.
    unsafe { glDeleteTextures(1, &tex) };
}
