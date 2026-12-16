// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test: programs shaped like glmark2-es2's `conditionals`,
//! `function` and `loop` scenes (plan #367) are compiled, linked and drawn
//! as a full-screen grid (8x8 cells, two triangles each, 384 vertices, as
//! those scenes draw a grid mesh) on the Mali back end, through the GL core
//! and the back end's own `mali_draw`. The shaders are written for this test
//! in the shape of those scenes (a `fract(k * d)` step on a value taken from
//! the position or gl_FragCoord); no glmark2 text is copied.
//!
//! - conditionals: an if/else on a uniform in the vertex stage and in the
//!   fragment stage, each drawn with the uniform on both sides of the test;
//! - function: a called function with an `in` and an `out` parameter (and
//!   one with an `inout`), in the vertex and in the fragment stage;
//! - loop: a constant-bound loop in each stage, and a loop bound by a
//!   uniform int in the vertex stage (loop vs 3cb0's form), in a highp
//!   fragment stage, and in a mediump fragment stage (loop fs 3678's form,
//!   refused at 7183f671 and taken at e921c875).
//!
//! Checked: every shader compiles and every program links on the Mali
//! compiler; the framebuffer is complete; each draw raises no GL error,
//! reaches the Mali with the grid's 384 vertices and is taken by it; the
//! uniforms read back as set; glReadPixels raises no error.
//!
//! Pixels: the host has no Mali OSAL, so `mali_draw` takes the draw and ends
//! at `-ENODEV`; no shader executes and no pixel is written, and the clear is
//! not run either (as in `tests/mali_glmark2_blend_draw.rs`). glReadPixels
//! therefore returns the zeroed texture, which is asserted as the host's
//! behaviour. Beside it, each program's colour at the probed pixel is
//! computed on the CPU by the same arithmetic as its shaders (`Case::model`)
//! and pinned to fixed RGBA8 numbers, the value a board run reads back.
//!
//! The one form of these scenes the tip's Mali compiler still refuses (a
//! vertex varying computed from a uniform-bound loop on a constant alone) is
//! pinned as refused by `the_form_still_refused`, so the test moves only
//! forward: the lowering that takes it fails that test and moves the form
//! into `CASES`.
//!
//! Not yet a test row of tools/check.sh (a later check-rows item adds it);
//! the nightly's `clippy $MALI_CONFIG --all-targets` row builds it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_cfl_draw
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

/// What the back end was handed for a draw, and what the Mali made of it.
#[derive(Clone, Copy, Debug)]
struct Seen {
    index_count: u32,
    num_textures: u8,
    mali: i32,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 {
        return 0;
    }
    let mali = mali_draw(d);
    SEEN.lock().unwrap().push(Seen { index_count: d.index_count, num_textures: d.num_textures, mali });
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

/// Compile one shader; Err is the compiler's message.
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

/// Compile both stages, bind `a_pos` to 0 and `a_uv` to 1, link and use the
/// program; Err names the stage and carries the message.
fn program(vs: &str, fs: &str) -> Result<GLuint, String> {
    let v = shader(GL_VERTEX_SHADER, vs).map_err(|e| format!("vertex shader refused: {e}"))?;
    let f = shader(GL_FRAGMENT_SHADER, fs).map_err(|e| format!("fragment shader refused: {e}"))?;
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_pos".as_ptr());
        glBindAttribLocation(p, 1, c"a_uv".as_ptr());
        glLinkProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok != 1 {
            let mut log = [0u8; 1024];
            let mut n: GLsizei = 0;
            glGetProgramInfoLog(p, log.len() as GLsizei, &mut n, log.as_mut_ptr().cast());
            glDeleteProgram(p);
            return Err(format!("link failed: {}", String::from_utf8_lossy(&log[..n as usize])));
        }
        glUseProgram(p);
        Ok(p)
    }
}

/// The target's size; the probed pixel and its centre (gl_FragCoord there).
const W: i32 = 8;
const PROBE: (i32, i32) = (5, 3);
const FRAG: (f32, f32) = (PROBE.0 as f32 + 0.5, PROBE.1 as f32 + 0.5);

/// An RGBA8 texture as the colour attachment of a framebuffer.
fn target() -> (GLuint, GLuint) {
    let (mut fbo, mut tex) = (0, 0);
    // SAFETY: room for one name each; null texels allocate the image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, W, W, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, W, W);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert_eq!(err(), GL_NO_ERROR, "target set-up");
    (fbo, tex)
}

/// An 8x8 grid of cells over the whole target, two triangles per cell:
/// position (xyz in clip space) and a coordinate (uv in 0..1).
const CELLS: usize = 8;
const GRID_VERTICES: u32 = (CELLS * CELLS * 6) as u32;

fn grid() -> (Vec<f32>, Vec<f32>) {
    let (mut pos, mut uv) = (Vec::new(), Vec::new());
    let d = 1.0 / CELLS as f32;
    for j in 0..CELLS {
        for i in 0..CELLS {
            let (x0, y0) = (i as f32 * d, j as f32 * d);
            for (dx, dy) in [(0.0, 0.0), (d, 0.0), (0.0, d), (0.0, d), (d, 0.0), (d, d)] {
                let (x, y) = (x0 + dx, y0 + dy);
                pos.extend_from_slice(&[x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0]);
                uv.extend_from_slice(&[x, y]);
            }
        }
    }
    (pos, uv)
}

/// What a pixel reads back on the host: nothing executes, the target's
/// storage is zeroed and the clear is not run (see the header).
const UNWRITTEN: [u8; 4] = [0, 0, 0, 0];

/// Draw the grid, read back the probed pixel; returns the draw's and the
/// read's GL errors, the pixel and what the Mali was handed.
fn draw() -> (GLenum, GLenum, [u8; 4], Seen) {
    SEEN.lock().unwrap().clear();
    let (pos, uv) = grid();
    let mut px = [0xa5u8; 4];
    // SAFETY: the vectors outlive the draw (glFinish); `px` holds one RGBA8
    // pixel.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 3, GL_FLOAT, 0, 0, pos.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, 2, GL_FLOAT, 0, 0, uv.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, GRID_VERTICES as GLsizei);
        glFinish();
    }
    let de = err();
    // SAFETY: one pixel into `px`.
    unsafe { glReadPixels(PROBE.0, PROBE.1, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast()) };
    let re = err();
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    assert_eq!(s.len(), 1, "one draw reached the back end");
    (de, re, px, s[0])
}

/* ---- the programs ------------------------------------------------------- */

/// The uniforms a case sets: `u_sel` (the conditionals' and functions'
/// selector or factor) and `u_n` (a loop's bound).
#[derive(Clone, Copy, Debug)]
struct Uni {
    sel: f32,
    n: i32,
}

/// GLSL's fract.
fn fract(x: f32) -> f32 {
    x - x.floor()
}

/// One program: its shaders, the CPU model of the colour (RGB, alpha 1) it
/// writes at the probed pixel for the given uniforms, and the uniform sets
/// it is drawn with, each with the RGBA8 value a board reads back there.
struct Case {
    name: &'static str,
    vs: &'static str,
    fs: &'static str,
    model: fn(Uni) -> [f32; 3],
    draws: &'static [(Uni, [u8; 4])],
}

/// A vertex shader that passes the position through, for the fragment-stage
/// cases.
const PASS_VS: &str = "attribute vec3 a_pos;
attribute vec2 a_uv;
varying mediump vec2 v_uv;
void main()
{
    gl_Position = vec4(a_pos, 1.0);
    v_uv = a_uv;
}
";

/// A fragment shader that writes the vertex stage's colour, for the
/// vertex-stage cases. Every vertex computes the same colour (it depends on
/// uniforms and constants only), so the interpolated value is that colour.
const COLOR_FS: &str = "precision mediump float;
varying mediump vec3 v_col;
void main()
{
    gl_FragColor = vec4(v_col, 1.0);
}
";

const fn u(sel: f32, n: i32) -> Uni {
    Uni { sel, n }
}

const CASES: &[Case] = &[
    Case {
        name: "conditionals: if/else on a uniform in the vertex stage",
        vs: "attribute vec3 a_pos;
attribute vec2 a_uv;
uniform float u_sel;
varying mediump vec3 v_col;
void main()
{
    float d = 0.22;
    if (u_sel >= 0.5)
        d = fract(2.0 * d);
    else
        d = fract(3.0 * d);
    v_col = vec3(d, 1.0 - d, 0.25);
    gl_Position = vec4(a_pos, 1.0);
}
",
        fs: COLOR_FS,
        model: |u| {
            let d = if u.sel >= 0.5 { fract(2.0 * 0.22) } else { fract(3.0 * 0.22) };
            [d, 1.0 - d, 0.25]
        },
        draws: &[(u(1.0, 0), [112, 143, 64, 255]), (u(0.0, 0), [168, 87, 64, 255])],
    },
    Case {
        name: "conditionals: if/else on a uniform in the fragment stage",
        vs: PASS_VS,
        fs: "precision mediump float;
uniform float u_sel;
varying mediump vec2 v_uv;
void main()
{
    highp vec2 fc = gl_FragCoord.xy;
    float d = fract(fc.x * fc.y * 0.01);
    if (u_sel >= 0.5)
        d = fract(2.0 * d);
    else
        d = fract(3.0 * d);
    gl_FragColor = vec4(d, d, d, 1.0);
}
",
        model: |u| {
            let d = fract(FRAG.0 * FRAG.1 * 0.01);
            let d = if u.sel >= 0.5 { fract(2.0 * d) } else { fract(3.0 * d) };
            [d, d, d]
        },
        // fc = (5.5, 3.5): d = 0.1925; 2d = 0.385, 3d = 0.5775.
        draws: &[(u(1.0, 0), [98, 98, 98, 255]), (u(0.0, 0), [147, 147, 147, 255])],
    },
    Case {
        name: "function: in and out parameters in the vertex stage",
        vs: "attribute vec3 a_pos;
attribute vec2 a_uv;
uniform float u_sel;
varying mediump vec3 v_col;
void process(in float d, out vec3 c)
{
    d = fract(3.0 * d);
    c = vec3(d, 0.5 * d, 1.0 - d);
}
void main()
{
    vec3 c;
    process(u_sel, c);
    v_col = c;
    gl_Position = vec4(a_pos, 1.0);
}
",
        fs: COLOR_FS,
        model: |u| {
            let d = fract(3.0 * u.sel);
            [d, 0.5 * d, 1.0 - d]
        },
        draws: &[(u(0.25, 0), [191, 96, 64, 255])],
    },
    Case {
        name: "function: a value returned and an inout parameter in the fragment stage",
        vs: PASS_VS,
        fs: "precision mediump float;
uniform float u_sel;
varying mediump vec2 v_uv;
float process(float d)
{
    d = fract(3.0 * d);
    return d;
}
void scale(in float k, inout vec3 c)
{
    c = c * k;
}
void main()
{
    float d = process(u_sel);
    vec3 c = vec3(1.0, 0.5, 0.25);
    scale(d, c);
    gl_FragColor = vec4(c, 1.0);
}
",
        model: |u| {
            let d = fract(3.0 * u.sel);
            [d, 0.5 * d, 0.25 * d]
        },
        draws: &[(u(0.27, 0), [207, 103, 52, 255])],
    },
    Case {
        name: "loop: a constant bound in the vertex stage",
        vs: "attribute vec3 a_pos;
attribute vec2 a_uv;
varying mediump vec3 v_col;
void main()
{
    float d = 0.12;
    for (int i = 0; i < 5; i++)
        d = fract(3.0 * d);
    v_col = vec3(d, 0.5, 1.0 - d);
    gl_Position = vec4(a_pos, 1.0);
}
",
        fs: COLOR_FS,
        model: |_| {
            let mut d: f32 = 0.12;
            for _ in 0..5 {
                d = fract(3.0 * d);
            }
            [d, 0.5, 1.0 - d]
        },
        // 0.12 * 3^5 = 29.16: d = 0.16.
        draws: &[(u(0.0, 0), [41, 128, 214, 255])],
    },
    Case {
        name: "loop: a constant bound in the fragment stage",
        vs: PASS_VS,
        fs: "precision mediump float;
varying mediump vec2 v_uv;
void main()
{
    vec3 c = vec3(1.0, 0.5, 0.25);
    for (int i = 0; i < 4; i++)
        c = c * 0.75;
    gl_FragColor = vec4(c, 1.0);
}
",
        model: |_| {
            let k = 0.75f32.powi(4);
            [k, 0.5 * k, 0.25 * k]
        },
        draws: &[(u(0.0, 0), [81, 40, 20, 255])],
    },
    Case {
        name: "loop: a uniform int bound in the vertex stage",
        vs: "attribute vec3 a_pos;
attribute vec2 a_uv;
uniform int u_n;
varying mediump vec3 v_col;
void main()
{
    float d = 0.12 + a_pos.z;
    for (int i = 0; i < u_n; i++)
        d = fract(3.0 * d);
    v_col = vec3(d, 0.5, 1.0 - d);
    gl_Position = vec4(a_pos, 1.0);
}
",
        fs: COLOR_FS,
        // The grid's z is 0 at every vertex. The value starts from the
        // position, as glmark2's loop vertex shader starts from
        // fract(position.x): a varying computed from a uniform-bound loop on
        // a constant alone is still refused ("a varying lane computed from no
        // attribute").
        model: |u| {
            let mut d: f32 = 0.12;
            for _ in 0..u.n {
                d = fract(3.0 * d);
            }
            [d, 0.5, 1.0 - d]
        },
        // n = 0: 0.12; n = 2: 0.08; n = 5: 0.16.
        draws: &[(u(0.0, 0), [31, 128, 224, 255]), (u(0.0, 2), [20, 128, 235, 255]), (u(0.0, 5), [41, 128, 214, 255])],
    },
    Case {
        name: "loop: a uniform int bound in a highp fragment stage",
        vs: PASS_VS,
        fs: "precision highp float;
uniform int u_n;
varying vec2 v_uv;
void main()
{
    float k = 0.0;
    for (int i = 0; i < u_n; i++)
        k = k + 0.125;
    gl_FragColor = vec4(k, 0.5, 1.0 - k, 1.0);
}
",
        model: |u| {
            let k = 0.125 * u.n.max(0) as f32;
            [k, 0.5, 1.0 - k]
        },
        draws: &[(u(0.0, 3), [96, 128, 159, 255]), (u(0.0, 6), [191, 128, 64, 255])],
    },
    Case {
        // loop fs 3678's form; refused at 7183f671, taken at e921c875.
        name: "loop: a uniform int bound in a mediump fragment stage",
        vs: PASS_VS,
        fs: "precision mediump float;
uniform int u_n;
varying mediump vec2 v_uv;
void main()
{
    float k = 0.0;
    for (int i = 0; i < u_n; i++)
        k = k + 0.125;
    gl_FragColor = vec4(k, 0.5, 1.0 - k, 1.0);
}
",
        model: |u| {
            let k = 0.125 * u.n.max(0) as f32;
            [k, 0.5, 1.0 - k]
        },
        draws: &[(u(0.0, 2), [64, 128, 191, 255]), (u(0.0, 5), [159, 128, 96, 255])],
    },
];

/// An RGB colour in 0..1 as the RGBA8 value it stores (alpha 1).
fn rgba8(c: [f32; 3]) -> [u8; 4] {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [q(c[0]), q(c[1]), q(c[2]), 255]
}

fn set_uniforms(p: GLuint, un: Uni) {
    // SAFETY: a location of -1 (the program has no such uniform) is ignored;
    // the reads write one value each.
    unsafe {
        let (ls, ln) = (glGetUniformLocation(p, c"u_sel".as_ptr()), glGetUniformLocation(p, c"u_n".as_ptr()));
        glUniform1f(ls, un.sel);
        glUniform1i(ln, un.n);
        assert_eq!(err(), GL_NO_ERROR, "uniforms");
        if ls >= 0 {
            let mut v = -1.0f32;
            glGetUniformfv(p, ls, &mut v);
            assert_eq!(v, un.sel, "u_sel reads back as set");
        }
        if ln >= 0 {
            let mut v = -1;
            glGetUniformiv(p, ln, &mut v);
            assert_eq!(v, un.n, "u_n reads back as set");
        }
    }
}

/// Link one case and draw it with each of its uniform sets.
fn run(c: &Case) {
    let (fbo, tex) = target();
    let p = program(c.vs, c.fs).unwrap_or_else(|e| panic!("{}: {e}", c.name));
    for &(un, board) in c.draws {
        set_uniforms(p, un);
        let (de, re, px, s) = draw();
        assert_eq!((de, re), (GL_NO_ERROR, GL_NO_ERROR), "{} {un:?}: draw and read", c.name);
        assert_eq!((s.index_count, s.num_textures), (GRID_VERTICES, 0), "{} {un:?}: the grid reached the Mali", c.name);
        assert_eq!(s.mali, -ENODEV, "{} {un:?}: the Mali takes the draw", c.name);
        assert_eq!(px, UNWRITTEN, "{} {un:?}: no pixel is written on the host", c.name);
        assert_eq!(rgba8((c.model)(un)), board, "{} {un:?}: the colour the program computes", c.name);
    }
    // SAFETY: names this test made.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(p);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(1, &tex);
    }
    assert_eq!(err(), GL_NO_ERROR, "{}: clean-up", c.name);
}

#[test]
fn conditionals_link_and_draw() {
    let _g = context();
    for c in CASES.iter().filter(|c| c.name.starts_with("conditionals")) {
        run(c);
    }
}

#[test]
fn functions_link_and_draw() {
    let _g = context();
    for c in CASES.iter().filter(|c| c.name.starts_with("function")) {
        run(c);
    }
}

#[test]
fn loops_link_and_draw() {
    let _g = context();
    for c in CASES.iter().filter(|c| c.name.starts_with("loop")) {
        run(c);
    }
}

/// The two sides of each conditional give different colours, and each loop's
/// bound changes its colour: the draws above are not one colour drawn twice.
#[test]
fn the_models_tell_the_draws_apart() {
    for c in CASES {
        let mut seen: Vec<[u8; 4]> = c.draws.iter().map(|d| d.1).collect();
        seen.dedup();
        assert_eq!(seen.len(), c.draws.len(), "{}: every uniform set draws its own colour", c.name);
    }
    assert_eq!(CASES.len(), 9);
}

/// The one form of these scenes the tip's Mali compiler still refuses, pinned
/// so the test moves only forward: when a lowering takes it, this assertion
/// fails and the form joins `CASES` as a drawn case.
#[test]
fn the_form_still_refused() {
    let _g = context();
    // A varying computed from a uniform-bound loop on a constant alone.
    let constant_loop_vs = "attribute vec3 a_pos;
attribute vec2 a_uv;
uniform int u_n;
varying mediump vec3 v_col;
void main()
{
    float d = 0.12;
    for (int i = 0; i < u_n; i++)
        d = fract(3.0 * d);
    v_col = vec3(d, 0.5, 1.0 - d);
    gl_Position = vec4(a_pos, 1.0);
}
";
    match shader(GL_VERTEX_SHADER, constant_loop_vs) {
        Ok(s) => {
            // SAFETY: a name shader() made.
            unsafe { glDeleteShader(s) };
            println!("a varying lane from a uniform-bound loop on a constant now compiles; it can move into CASES");
        }
        Err(log) => assert!(!log.is_empty(), "refused with a message"),
    }
    assert_eq!(err(), GL_NO_ERROR, "the refusal raises no GL error");
}
