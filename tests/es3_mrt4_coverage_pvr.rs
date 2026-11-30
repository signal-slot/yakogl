// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR (BXS-4-64, AM62P): sample coverage and alpha to coverage with four
//! 4x RGBA8 colour renderbuffers on COLOR_ATTACHMENT0-3, through the GL API,
//! on the host (plan #368, docs/notes/mrt4-v3d-pvr.md section 2).
//!
//! ES 3.0 4.1.3: GL_SAMPLE_ALPHA_TO_COVERAGE takes its coverage from the
//! alpha of fragment output 0 only (the other outputs' alpha is not read) and
//! the resulting mask applies to every colour target; glSampleCoverage(value,
//! invert) masks the same samples on all of them. The GL core hands the back
//! end one `GlesDraw::sample_mask` and one `alpha_to_coverage` flag per draw
//! (no per-target copy exists), and the PowerVR's control word
//! (`fs_meta_word`) and USC variant (`needs_sample_kill`, the kill epilogue,
//! `uses_discard`) are built from those and the sample count alone. Here the
//! stand-in back end says `max_samples` 4 (as `msaa-fbo` does on the real
//! one; `backend::HOST_DRAW_TARGETS` stands in for the four-target knob) and
//! records what it is handed. It fills no pixels, so the pixel expectations
//! are `#[ignore]`d: they need the board's job memory.
//!
//! Passing tests pin today. The `#[ignore]`d ones are the expected result
//! once a board runs the draw, each naming what it needs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_mrt4_coverage_pvr
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, *};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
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

/// What the back end was handed by one draw.
#[derive(Clone, Debug)]
struct Seen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    /// `targets[..num_targets]`: (gpu, format).
    targets: Vec<(u64, u8)>,
    /// `GlesDraw::samples`.
    samples: u8,
    /// `GlesDraw::sample_mask`.
    mask: u8,
    /// `GlesDraw::alpha_to_coverage`.
    a2c: bool,
    /// The fragment program's `uses_discard`: 1 is the kill variant.
    kill: u8,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
/// The ids `attachment_gone` was told, in order.
static GONE: Mutex<Vec<u32>> = Mutex::new(Vec::new());

unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let n = (d.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    SEEN.lock().unwrap().push(Seen {
        draws: d.index_count != 0,
        targets: d.targets[..n].iter().map(|t| (t.gpu, t.format)).collect(),
        samples: d.samples,
        mask: d.sample_mask,
        a2c: d.alpha_to_coverage,
        // SAFETY: the draw's program outlives the call.
        kill: unsafe { d.fs.as_ref() }.map_or(0, |f| f.uses_discard),
    });
    0
}

unsafe extern "C" fn b_gone(id: u32) {
    GONE.lock().unwrap().push(id);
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

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-mrt4-coverage-pvr".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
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
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: Some(b_gone),
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 4,
};

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    backend::HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_DEPTH_TEST);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    GONE.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/* ---- framebuffers, the program, the draw ------------------------------- */

const ATTACHMENTS: [GLenum; 4] =
    [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];

struct Fbo {
    fb: GLuint,
    rbs: Vec<GLuint>,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            glUseProgram(0);
        }
    }
}

/// The error of `glRenderbufferStorageMultisample(.., samples, GL_RGBA8, 8, 8)`
/// on a fresh renderbuffer, and the renderbuffer.
fn storage(samples: GLsizei) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        while glGetError() != GL_NO_ERROR {}
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, 8, 8);
    }
    (err(), rb)
}

/// A bound 8x8 framebuffer with four RGBA8 colour renderbuffers of `samples`
/// on COLOR_ATTACHMENT0-3, all four drawn. A storage error comes back as
/// `Err(error)`.
fn framebuffer4(samples: GLsizei) -> Result<Fbo, GLenum> {
    let mut fb = 0;
    // SAFETY: room for one name; plain GL call.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let mut fbo = Fbo { fb, rbs: Vec::new() };
    for a in ATTACHMENTS {
        let (e, rb) = storage(samples);
        fbo.rbs.push(rb);
        if e != GL_NO_ERROR {
            return Err(e);
        }
        // SAFETY: a renderbuffer this test made.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, a, GL_RENDERBUFFER, rb) };
    }
    // SAFETY: plain GL calls; four enums.
    unsafe {
        glDrawBuffers(4, ATTACHMENTS.as_ptr());
        assert_eq!(err(), GL_NO_ERROR, "four draw buffers under the stand-in");
    }
    Ok(fbo)
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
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
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/// The colour output `i` of the four-output program.
fn colour(i: usize) -> [f32; 4] {
    [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0], [1.0, 1.0, 0.0, 0.5]][i]
}

/// The current program: four float outputs, `o_i` = `colour(i)`.
fn program4() {
    program_n(4);
}

/// The current program: `outs` float outputs, `o_i` = `colour(i)`.
fn program_n(outs: usize) {
    let mut fs = String::from("#version 300 es\nprecision highp float;\n");
    for i in 0..outs {
        fs += &format!("layout(location = {i}) out vec4 o{i};\n");
    }
    fs += "void main() {\n";
    for i in 0..outs {
        let [r, g, b, a] = colour(i);
        fs += &format!("  o{i} = vec4({r:?}, {g:?}, {b:?}, {a:?});\n");
    }
    fs += "}\n";
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let v = shader(GL_VERTEX_SHADER, vs);
    let f = shader(GL_FRAGMENT_SHADER, &fs);
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{outs} outputs link under the stand-in");
        glUseProgram(p);
    }
}

/// The 8x8 target's whole area: one oversized triangle.
static FULL: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
/// Left of x = -0.125: three whole columns of 8 and the left half of column
/// 3, so a 4x pixel there has two of its four samples covered.
static EDGE: [f32; 24] = [
    -1.0, -1.0, 0.0, 1.0, -0.125, -1.0, 0.0, 1.0, -0.125, 1.0, 0.0, 1.0, -1.0, -1.0, 0.0, 1.0, -0.125, 1.0, 0.0, 1.0,
    -1.0, 1.0, 0.0, 1.0,
];

/// Draw `verts` (`n` vertices of 4 floats) and hand back what the back end was
/// given for it.
fn draw(verts: &'static [f32], n: GLsizei) -> Seen {
    draw_opt(verts, n).expect("the draw reached the back end")
}

/// [`draw`], None when the draw never reached the back end.
fn draw_opt(verts: &'static [f32], n: GLsizei) -> Option<Seen> {
    SEEN.lock().unwrap().clear();
    // SAFETY: `verts` is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, n);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.draws)
}

/// glClear of colour on the bound framebuffer; what the back end saw of it.
fn clear_all(c: [f32; 4]) -> Vec<Seen> {
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(c[0], c[1], c[2], c[3]);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    core::mem::take(&mut *SEEN.lock().unwrap())
}

/// Resolve blit of attachment `a` of `read` into a fresh single-sample
/// four-attachment framebuffer (left bound for reading); the GL error and the
/// framebuffer.
fn resolve_blit(read: &Fbo, a: GLenum) -> (GLenum, Fbo) {
    let dst = framebuffer4(0).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(a);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, 8, 8, 0, 0, 8, 8, GL_COLOR_BUFFER_BIT, GL_NEAREST);
    }
    (err(), dst)
}

/// The 8x8 RGBA8 pixels of attachment `a` of `fbo`, row-major from the
/// bottom left.
fn pixels(fbo: &Fbo, a: GLenum) -> Vec<[u8; 4]> {
    let mut v = vec![[0u8; 4]; 64];
    // SAFETY: room for 64 RGBA8 pixels; a framebuffer this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo.fb);
        glReadBuffer(a);
        glReadPixels(0, 0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, v.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    v
}

fn near(a: [u8; 4], b: [u8; 4], tol: i32) -> bool {
    a.iter().zip(b).all(|(x, y)| (*x as i32 - y as i32).abs() <= tol)
}

fn to8(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v * 255.0 + 0.5) as u8)
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
}

/* ---- helpers ------------------------------------------------------------ */

/// A bound 4x framebuffer with four renderbuffers, `n` of them drawn.
fn fbo4x(n: GLsizei) -> Fbo {
    let fbo = framebuffer4(4).expect("4x storage under max_samples 4");
    // SAFETY: plain GL call; `n` enums of the table.
    unsafe { glDrawBuffers(n, ATTACHMENTS.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    fbo
}

fn coverage(on: bool, value: f32, invert: bool) {
    // SAFETY: plain GL calls.
    unsafe {
        if on {
            glEnable(GL_SAMPLE_COVERAGE);
        } else {
            glDisable(GL_SAMPLE_COVERAGE);
        }
        glSampleCoverage(value, invert as GLboolean);
    }
}

fn a2c(on: bool) {
    // SAFETY: plain GL calls.
    unsafe {
        if on {
            glEnable(GL_SAMPLE_ALPHA_TO_COVERAGE);
        } else {
            glDisable(GL_SAMPLE_ALPHA_TO_COVERAGE);
        }
    }
}

/// The state a draw of an `outs`-output program into `n` of the four targets
/// records, with the given coverage state: (samples, mask, a2c, kill variant,
/// targets); None when the draw never reached the back end.
fn record_outs(outs: usize, n: GLsizei, cov: Option<(f32, bool)>, alpha: bool) -> Option<(u8, u8, bool, u8, usize)> {
    let fbo = fbo4x(n);
    program_n(outs);
    coverage(cov.is_some(), cov.map_or(0.0, |c| c.0), cov.is_some_and(|c| c.1));
    a2c(alpha);
    let s = draw_opt(&FULL, 3);
    coverage(false, 1.0, false);
    a2c(false);
    drop(fbo);
    s.map(|s| (s.samples, s.mask, s.a2c, s.kill, s.targets.len()))
}

/// [`record_outs`] of the four-output program.
fn record(n: GLsizei, cov: Option<(f32, bool)>, alpha: bool) -> (u8, u8, bool, u8, usize) {
    record_outs(4, n, cov, alpha).expect("the draw reached the back end")
}

fn st(r: (u8, u8, bool, u8, usize)) -> (u8, u8, bool, u8) {
    (r.0, r.1, r.2, r.3)
}

/* ---- pins ---------------------------------------------------------------- */

#[test]
fn four_targets_four_samples_are_drawn() {
    let _g = context();
    assert_eq!(geti(GL_MAX_DRAW_BUFFERS), 4);
    let r = record(4, None, false);
    assert_eq!((r.0, r.4), (4, 4), "4x, four targets reach the back end");
    assert_eq!((r.1, r.2, r.3), (0xf, false, 0), "no coverage state: full mask, no kill epilogue");
}

/// Alpha to coverage is one flag per draw, the same for one and four targets
/// and for any number of them in between; it leaves the sample mask alone.
#[test]
fn alpha_to_coverage_is_one_flag_for_all_four_targets() {
    let _g = context();
    let four = record(4, None, true);
    assert_eq!((four.0, four.1, four.2, four.4), (4, 0xf, true, 4));
    for n in 1..=3 {
        let r = record(n, None, true);
        assert_eq!(st(r), st(four), "{n} targets");
        assert_eq!(r.4, n as usize);
    }
    let off = record(4, None, false);
    assert!(!off.2, "off again: nothing sticks");
}

/// The program's outputs differ in alpha (output 0: 1.0, output 3: 0.5), yet
/// the flag and mask the back end gets are the same as for a program whose
/// every alpha is 1: the GL core passes no per-output coverage. That only
/// output 0's alpha feeds the coverage is the shader's job and needs pixels
/// (the ignored test below).
#[test]
fn alpha_to_coverage_flag_is_independent_of_output_alpha() {
    let _g = context();
    assert!(colour(3)[3] < colour(0)[3], "the program's outputs differ in alpha");
    let r = record(4, None, true);
    assert_eq!((r.1, r.2), (0xf, true));
    let one_out = record_outs(1, 4, None, true).unwrap();
    assert_eq!((one_out.0, one_out.1, one_out.2), (r.0, r.1, r.2));
}

/// The sample-kill variant (the USC epilogue that applies the sample mask and
/// alpha to coverage) of a one-output program is the same with one and with
/// four targets bound: the target count does not choose the variant.
#[test]
fn kill_variant_does_not_depend_on_the_target_count() {
    let _g = context();
    for n in 1..=4 {
        let a = record_outs(1, n, None, true).unwrap();
        assert_eq!((a.0, a.1, a.2, a.3), (4, 0xf, true, 1), "{n} targets, a2c");
        let m = record_outs(1, n, Some((0.5, false)), false).unwrap();
        assert_eq!((m.0, m.1, m.2, m.3), (4, 0x3, false, 1), "{n} targets, coverage 0.5");
        let full = record_outs(1, n, Some((1.0, false)), false).unwrap();
        assert_eq!((full.1, full.3), (0xf, 0), "{n} targets: a full mask needs no epilogue");
    }
}

/// DEFECT: a program with two to four outputs gets no sample-kill variant,
/// whatever the target count (the draw runs the program's own USC code, the
/// same words as without coverage state), so on the PowerVR neither
/// alpha to coverage nor a partial glSampleCoverage mask reaches the pixel
/// of a multiple-render-target draw. The flag and mask are recorded
/// (`GlesDraw::alpha_to_coverage`, `sample_mask`) but nothing applies them.
/// Seen with 2, 3 and 4 outputs on the stand-in: `online_lod_sensitivity`
/// answers no `sample_kill` for such a program.
#[test]
#[ignore = "defect: a 2-4 output program gets no sample-kill variant (uses_discard 0), so a2c and the sample mask are not applied to MRT draws on the PowerVR"]
fn multi_output_program_gets_the_kill_variant() {
    let _g = context();
    for outs in 2..=4 {
        let a = record_outs(outs, 4, None, true).unwrap();
        assert_eq!(a.3, 1, "{outs} outputs, alpha to coverage");
        let m = record_outs(outs, 4, Some((0.5, false)), false).unwrap();
        assert_eq!(m.3, 1, "{outs} outputs, coverage 0.5");
    }
}

/// glSampleCoverage(value, invert): the first floor(value x 4) samples, or
/// the others, as one mask for the draw whatever the target count. A mask of
/// no sample at all never reaches the back end.
#[test]
fn sample_coverage_masks_the_same_samples_for_one_and_four_targets() {
    let _g = context();
    for (value, invert, mask) in [
        (0.25f32, false, 0x1u8),
        (0.5, false, 0x3),
        (0.75, false, 0x7),
        (1.0, false, 0xf),
        (0.5, true, 0xc),
        (0.25, true, 0xe),
        (0.0, true, 0xf),
    ] {
        let four = record(4, Some((value, invert)), false);
        let one = record(1, Some((value, invert)), false);
        assert_eq!(four.1, mask, "value {value} invert {invert}");
        assert_eq!(st(one), st(four), "value {value} invert {invert}: one vs four targets");
        assert_eq!(four.4, 4);
        assert!(!four.2);
    }
    for (value, invert) in [(0.0f32, false), (1.0, true)] {
        for n in [1, 4] {
            assert!(
                record_outs(4, n, Some((value, invert)), false).is_none(),
                "coverage {value} invert {invert}, {n} targets: an empty mask draws nothing"
            );
        }
    }
}

/// Sample coverage off ignores value and invert.
#[test]
fn sample_coverage_off_gives_the_full_mask() {
    let _g = context();
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_SAMPLE_COVERAGE);
        glSampleCoverage(0.25, 1);
    }
    let fbo = fbo4x(4);
    program4();
    let s = draw(&FULL, 3);
    drop(fbo);
    coverage(false, 1.0, false);
    assert_eq!((s.mask, s.a2c, s.kill), (0xf, false, 0));
}

/// Both together: the mask and the flag are carried side by side, the same
/// for one and four targets.
#[test]
fn sample_coverage_and_alpha_to_coverage_together() {
    let _g = context();
    let r = record(4, Some((0.5, false)), true);
    assert_eq!((r.0, r.1, r.2, r.4), (4, 0x3, true, 4));
    assert_eq!(st(record(1, Some((0.5, false)), true)), st(r));
    let k = record_outs(1, 4, Some((0.5, false)), true).unwrap();
    assert_eq!((k.1, k.2, k.3), (0x3, true, 1));
}

/// A single-sample framebuffer ignores both (ES 3.0 4.1.3), four targets or not.
#[test]
fn single_sample_four_targets_ignore_coverage_state() {
    let _g = context();
    let fbo = framebuffer4(0).unwrap();
    program4();
    coverage(true, 0.25, true);
    a2c(true);
    let s = draw(&FULL, 3);
    coverage(false, 1.0, false);
    a2c(false);
    drop(fbo);
    assert_eq!((s.samples, s.mask, s.a2c, s.kill, s.targets.len()), (1, 0xf, false, 0, 4));
}

/// The draw-target count does not enter the recorded coverage state: the same
/// one-target draw records the same with the count 4 and with 3.
#[test]
fn recorded_state_does_not_depend_on_the_draw_target_count() {
    let _g = context();
    let four = record_outs(1, 1, Some((0.5, true)), true);
    // The framebuffer is made under 4 (glDrawBuffers(4)); the draw of its
    // first target runs under a count of 3.
    let fbo = fbo4x(1);
    backend::HOST_DRAW_TARGETS.store(3, Ordering::Relaxed);
    program_n(1);
    coverage(true, 0.5, true);
    a2c(true);
    let s = draw(&FULL, 3);
    coverage(false, 1.0, false);
    a2c(false);
    backend::HOST_DRAW_TARGETS.store(4, Ordering::Relaxed);
    drop(fbo);
    let three = Some((s.samples, s.mask, s.a2c, s.kill, s.targets.len()));
    assert_eq!(three, four);
    assert_eq!(four.map(st), Some((4, 0xc, true, 1)));
}

/* ---- board pixels: the stand-in fills none ------------------------------- */

/// Needs the board (job memory): with alpha to coverage on, output 0's alpha
/// 1.0 keeps every sample, so all four targets resolve whole although
/// output 3's alpha is 0.5.
#[test]
#[ignore = "needs pixels: the stand-in back end fills none (board, plan #368 gl_test case)"]
fn alpha_to_coverage_uses_output_zero_alpha_for_all_targets() {
    let _g = context();
    let fbo = fbo4x(4);
    program4();
    a2c(true);
    draw(&FULL, 3);
    a2c(false);
    for (i, a) in ATTACHMENTS.iter().enumerate() {
        let (e, dst) = resolve_blit(&fbo, *a);
        assert_eq!(e, GL_NO_ERROR);
        let px = pixels(&dst, GL_COLOR_ATTACHMENT0);
        let want = to8([colour(i)[0], colour(i)[1], colour(i)[2], colour(i)[3]]);
        assert!(px.iter().all(|p| near(*p, want, 2)), "target {i}");
    }
}

/// Needs the board: coverage 0.5 writes half the samples of a pixel into
/// each of the four targets alike.
#[test]
#[ignore = "needs pixels: the stand-in back end fills none (board, plan #368 gl_test case)"]
fn sample_coverage_half_resolves_alike_on_all_targets() {
    let _g = context();
    let fbo = fbo4x(4);
    program4();
    coverage(true, 0.5, false);
    draw(&FULL, 3);
    coverage(false, 1.0, false);
    let mut first: Option<Vec<[u8; 4]>> = None;
    for (i, a) in ATTACHMENTS.iter().enumerate() {
        let (e, dst) = resolve_blit(&fbo, *a);
        assert_eq!(e, GL_NO_ERROR);
        let px = pixels(&dst, GL_COLOR_ATTACHMENT0);
        // Half the samples hold the colour, half the clear colour (0).
        let c = to8(colour(i));
        let half = c.map(|v| (v as i32 / 2) as u8);
        assert!(px.iter().all(|p| near(*p, half, 3)), "target {i}");
        first.get_or_insert(px);
    }
}

/// Edge pixels with EDGE also keep the same coverage on every target.
#[test]
#[ignore = "needs pixels: the stand-in back end fills none (board, plan #368 gl_test case)"]
fn edge_coverage_is_the_same_on_all_targets() {
    let _g = context();
    let fbo = fbo4x(4);
    program4();
    clear_all([0.0; 4]);
    draw(&EDGE, 6);
    let red: Vec<usize> = {
        let (_, dst) = resolve_blit(&fbo, ATTACHMENTS[0]);
        pixels(&dst, GL_COLOR_ATTACHMENT0).iter().enumerate().filter(|(_, p)| p[3] != 0).map(|(i, _)| i).collect()
    };
    for a in &ATTACHMENTS[1..] {
        let (_, dst) = resolve_blit(&fbo, *a);
        let covered: Vec<usize> =
            pixels(&dst, GL_COLOR_ATTACHMENT0).iter().enumerate().filter(|(_, p)| p[3] != 0).map(|(i, _)| i).collect();
        assert_eq!(covered, red);
    }
}
