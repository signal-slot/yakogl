// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL-level host test: many draws per frame with one program and uniform
//! changes between them, on the Mali back end (plan #508).
//!
//! glmark2-es2's `ideas` scene draws the table (12 strips), the paper, the
//! text (13 letters, one `modelview` change each), the lamp (6) and the logo
//! with one program per group, setting a matrix and colours between draws;
//! `shadow` and `jellyfish` do the same. This test issues `DRAWS` (48, more
//! than the ideas scene's 35 or so) draws of one program in one frame, each
//! after a `glUniformMatrix4fv` and a `glUniform4f` of its own values, and
//! checks that the uniform blocks the back end is handed for draw `i` carry
//! draw `i`'s values (the vertex block the matrix, the fragment block the
//! colour): nothing reuses or overwrites the block of an earlier draw of the
//! frame (docs/notes/mali-fau-pages.md). A second case changes only the
//! fragment colour, a third only the matrix, and one switches between two
//! programs and back, as the scene does between its groups.
//!
//! The shaders are small ones of the lamp's form (a matrix times a position;
//! a uniform colour times a varying) that the Mali compiler takes today.
//! The host has no Mali OSAL: `mali_draw` ends at `-ENODEV` and nothing is
//! written.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_many_draws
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
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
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
#[derive(Clone, Debug)]
struct Seen {
    mali: i32,
    vs_u: Vec<u32>,
    fs_u: Vec<u32>,
}

/// The uniform block the back end is handed, copied at draw time.
unsafe fn dwords(p: *const c_void, n: u16) -> Vec<u32> {
    if p.is_null() {
        return Vec::new();
    }
    core::slice::from_raw_parts(p as *const u32, n as usize).to_vec()
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    if d.index_count == 0 {
        return 0;
    }
    let mali = mali_draw(d);
    SEEN.lock().unwrap().push(Seen {
        mali,
        vs_u: dwords(d.vs_uniform_cpu, d.vs_uniform_dwords),
        fs_u: dwords(d.fs_uniform_cpu, d.fs_uniform_dwords),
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

/// Compile both stages, bind `a_pos` to 0, link. Err names
/// the stage and carries the message. The program is not made current.
fn try_program(vs: &str, fs: &str) -> Result<GLuint, String> {
    let v = shader(GL_VERTEX_SHADER, vs).map_err(|e| format!("vertex shader refused: {e}"))?;
    let f = shader(GL_FRAGMENT_SHADER, fs).map_err(|e| format!("fragment shader refused: {e}"))?;
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_pos".as_ptr());
        glLinkProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        if ok != 1 {
            glDeleteProgram(p);
            return Err("link failed".into());
        }
        Ok(p)
    }
}

/* ---- the shaders: the lamp's form, small --------------------------------- */

const VS: &str = "attribute vec3 a_pos;
uniform mat4 u_mv;
varying mediump vec2 v_uv;
void main()
{
    v_uv = a_pos.xy;
    gl_Position = u_mv * vec4(a_pos, 1.0);
}
";
const FS: &str = "precision mediump float;
varying mediump vec2 v_uv;
uniform vec4 u_color;
void main()
{
    gl_FragColor = vec4(u_color.rgb * v_uv.x, u_color.a);
}
";
/// A second program, as the scene's other groups: the same matrix, no colour.
const FS2: &str = "precision mediump float;
varying mediump vec2 v_uv;
void main()
{
    gl_FragColor = vec4(v_uv, 0.5, 1.0);
}
";

const DRAWS: usize = 48;
static TRI: [f32; 9] = [-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 0.0, 1.0, 0.0];

/// Matrix `i`: all sixteen entries distinct across draws.
fn mat(i: usize) -> [f32; 16] {
    core::array::from_fn(|k| (i * 16 + k + 1) as f32 * 0.25)
}
fn color(i: usize) -> [f32; 4] {
    [i as f32 + 0.5, i as f32 * 2.0 + 0.25, i as f32 * 3.0 + 0.125, i as f32 + 100.0]
}

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|f| f.to_bits()).collect()
}

fn loc(p: GLuint, name: &core::ffi::CStr) -> GLint {
    // SAFETY: plain GL call.
    let l = unsafe { glGetUniformLocation(p, name.as_ptr()) };
    assert!(l >= 0, "uniform {name:?} is active");
    l
}

fn setup() {
    // SAFETY: TRI is static; the default target is the context's.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 3, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
    }
}

fn draw_one() {
    // SAFETY: plain GL call; the vertex array is static.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
}

fn finish() -> Vec<Seen> {
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    assert_eq!(err(), GL_NO_ERROR);
    core::mem::take(&mut *SEEN.lock().unwrap())
}

/// Find `want` as a run of dwords in `block`: the block's layout is the
/// compiler's, the values are the draw's.
fn contains(block: &[u32], want: &[u32]) -> bool {
    block.windows(want.len()).any(|w| w == want)
}

fn check_draws(seen: &[Seen], matrix: bool, colour: bool) {
    assert_eq!(seen.len(), DRAWS, "every draw reaches the back end");
    for (i, s) in seen.iter().enumerate() {
        assert!(s.mali == -ENODEV, "draw {i}: mali_draw ends at -ENODEV on the host, got {}", s.mali);
        if matrix {
            assert!(contains(&s.vs_u, &bits(&mat(i))), "draw {i}: the vertex block carries matrix {i}: {:x?}", s.vs_u);
        }
        if colour {
            assert!(
                contains(&s.fs_u, &bits(&color(i))),
                "draw {i}: the fragment block carries colour {i}: {:x?}",
                s.fs_u
            );
        }
    }
}

#[test]
fn each_draw_sees_its_own_matrix_and_colour() {
    let _g = context();
    let p = try_program(VS, FS).expect("the lamp-form program compiles");
    // SAFETY: plain GL calls; the arrays outlive the calls.
    unsafe {
        glUseProgram(p);
        assert_eq!(err(), GL_NO_ERROR);
        let (lm, lc) = (loc(p, c"u_mv"), loc(p, c"u_color"));
        setup();
        for i in 0..DRAWS {
            glUniformMatrix4fv(lm, 1, 0, mat(i).as_ptr());
            glUniform4f(lc, color(i)[0], color(i)[1], color(i)[2], color(i)[3]);
            draw_one();
        }
    }
    check_draws(&finish(), true, true);
}

#[test]
fn only_the_colour_changes() {
    let _g = context();
    let p = try_program(VS, FS).expect("compiles");
    // SAFETY: as above.
    unsafe {
        glUseProgram(p);
        let (lm, lc) = (loc(p, c"u_mv"), loc(p, c"u_color"));
        setup();
        glUniformMatrix4fv(lm, 1, 0, mat(7).as_ptr());
        for i in 0..DRAWS {
            glUniform4f(lc, color(i)[0], color(i)[1], color(i)[2], color(i)[3]);
            draw_one();
        }
    }
    let seen = finish();
    check_draws(&seen, false, true);
    for (i, s) in seen.iter().enumerate() {
        assert!(contains(&s.vs_u, &bits(&mat(7))), "draw {i}: the unchanged matrix stays");
    }
}

#[test]
fn only_the_matrix_changes() {
    let _g = context();
    let p = try_program(VS, FS).expect("compiles");
    // SAFETY: as above.
    unsafe {
        glUseProgram(p);
        let (lm, lc) = (loc(p, c"u_mv"), loc(p, c"u_color"));
        setup();
        glUniform4f(lc, color(3)[0], color(3)[1], color(3)[2], color(3)[3]);
        for i in 0..DRAWS {
            glUniformMatrix4fv(lm, 1, 0, mat(i).as_ptr());
            draw_one();
        }
    }
    let seen = finish();
    check_draws(&seen, true, false);
    for (i, s) in seen.iter().enumerate() {
        assert!(contains(&s.fs_u, &bits(&color(3))), "draw {i}: the unchanged colour stays");
    }
}

#[test]
fn two_programs_alternate_and_keep_their_own_values() {
    let _g = context();
    let a = try_program(VS, FS).expect("compiles");
    let b = try_program(VS, FS2).expect("compiles");
    // SAFETY: as above.
    unsafe {
        setup();
        for i in 0..DRAWS {
            let p = if i % 2 == 0 { a } else { b };
            glUseProgram(p);
            glUniformMatrix4fv(loc(p, c"u_mv"), 1, 0, mat(i).as_ptr());
            if i % 2 == 0 {
                let c = color(i);
                glUniform4f(loc(p, c"u_color"), c[0], c[1], c[2], c[3]);
            }
            draw_one();
        }
    }
    let seen = finish();
    assert_eq!(seen.len(), DRAWS);
    for (i, s) in seen.iter().enumerate() {
        assert!(contains(&s.vs_u, &bits(&mat(i))), "draw {i}: matrix {i}");
        if i % 2 == 0 {
            assert!(contains(&s.fs_u, &bits(&color(i))), "draw {i}: colour {i}");
        }
    }
}

/// A mat4 and a vec4 set once, then not at all: a later program switch and
/// back keeps the values (the scene's `start()` after `stop()`).
#[test]
fn values_survive_a_program_switch() {
    let _g = context();
    let a = try_program(VS, FS).expect("compiles");
    let b = try_program(VS, FS2).expect("compiles");
    // SAFETY: as above.
    unsafe {
        setup();
        glUseProgram(a);
        glUniformMatrix4fv(loc(a, c"u_mv"), 1, 0, mat(5).as_ptr());
        let c = color(5);
        glUniform4f(loc(a, c"u_color"), c[0], c[1], c[2], c[3]);
        draw_one();
        glUseProgram(b);
        draw_one();
        glUseProgram(a);
        draw_one();
    }
    let seen = finish();
    assert_eq!(seen.len(), 3);
    for k in [0, 2] {
        assert!(contains(&seen[k].vs_u, &bits(&mat(5))), "draw {k}: matrix kept");
        assert!(contains(&seen[k].fs_u, &bits(&color(5))), "draw {k}: colour kept");
    }
}
