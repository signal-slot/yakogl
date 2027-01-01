// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! GC7000 (i.MX8MP): a draw into a framebuffer with no depth and no stencil
//! image programs the pixel engine with `DEPTH_MODE_NONE` and no depth
//! surface, as Mesa's etnaviv does, and the back end allocates none for it
//! (issue #24).
//!
//! The words follow Mesa 26.2.1, src/gallium/drivers/etnaviv:
//!
//! * etnaviv_state.c:214, `memset(cs, 0, sizeof(struct
//!   compiled_framebuffer_state))`, and :471-477, the arm of a framebuffer
//!   with no zsbuf: `cs->PE_DEPTH_CONFIG = VIVS_PE_DEPTH_CONFIG_DEPTH_MODE_NONE;
//!   cs->PE_DEPTH_STRIDE = 0;` and `cs->PE_PIPE_DEPTH_ADDR[i].bo = NULL` for
//!   every pipe. `PE_DEPTH_NORMALIZE` is set only in the zsbuf arm (:449), so
//!   it stays the memset's 0.
//! * etnaviv_state.c:1045-1051, the other half of `PE_DEPTH_CONFIG`:
//!   `DEPTH_FUNC(z_test_enabled ? depth_func : PIPE_FUNC_ALWAYS) |
//!   COND(z_write_enabled, WRITE_ENABLE) | COND(early_z_test, EARLY_Z) |
//!   COND(!late_zs && !late_z_test, DISABLE_ZS)`; etnaviv_emit.c:500-501 ORs
//!   the two halves. The state tracker enables neither test without the bits
//!   (src/mesa/state_tracker/st_atom_depth.c:86-91, :100: GL ES 3.0 4.1.5 and
//!   4.1.4), so the word is ALWAYS | DISABLE_ZS | MODE_NONE: 0x01000700.
//! * etnaviv_state.c:1055-1063, the rasteriser's half: `0x0000030 |
//!   COND(early_z_test, TEST_ENABLE)`, `FORWARD_W | FORWARD_Z`, and
//!   `WRITE_DISABLE` when `!early_zs`: 0x15000030, no early test.
//! * etnaviv_zsa.c:113-128, the stencil words of the zeroed state the state
//!   tracker binds with the stencil test off (func NEVER, every operation
//!   KEEP, masks and reference 0): `PE_STENCIL_OP`, `PE_STENCIL_CONFIG`
//!   (MODE_DISABLED), `PE_STENCIL_CONFIG_EXT` and `_EXT2` are all 0.
//!
//! Host-tested only: what the part does with these words is measured in a
//! later Armadillo-X2 session.
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps every submitted stream (as
//! tests/gc_pe_wire_stream.rs).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_no_depth_mode
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::framebuffer::{
    glBindFramebuffer, glBindRenderbuffer, glCheckFramebufferStatus, glFramebufferRenderbuffer, glFramebufferTexture2D,
    glGenFramebuffers, glGenRenderbuffers, glRenderbufferStorage,
};
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glClear, glDepthFunc, glDisable, glEnable, glFinish, glGetError, glScissor, glViewport};
use yakogl::gl::texture::{glBindTexture, glGenTextures, glTexImage2D};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_debug_rs_clear, gc_init, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and the streams the back end submits --------- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are
/// process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        /* leaked, not freed: a static of the library that still names the
         * block must find memory (tests/gc_npot_repeat.rs) */
        match p.allocs.remove(&m.gpu) {
            Some(a) => core::mem::forget(a.mem),
            None if !m.impl_.is_null() => {
                p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu))
            }
            None => {}
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// The stream is kept and its fence raised; every kick completes at once.
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            p.faults.push(format!("submit with magic 0x{:x}", k.magic));
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        let words = words.to_vec();
        p.kicks.push(words);
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_cache),
    cache_invd: Some(p_cache),
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
    reg_read: None,
    reg_write: None,
    query: Some(p_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/* ---- GL plumbing ------------------------------------------------------------------- */

/// Run `case` on the real Vivante back end over the stand-in OSAL and a
/// fresh 64x64 context.
fn with_backend<R>(case: impl FnOnce() -> R) -> R {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        *p = Platform::default();
    });
    // SAFETY: SERIAL is held; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        gc_debug_rs_clear(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        gc_shutdown();
    }
    let faults = with_platform(|p| core::mem::take(&mut p.faults));
    let r = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
    r
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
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

const VS: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
const FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0, 0.5, 0.25, 0.5); }\n";

/// One triangle's positions.
static TRI: [f32; 12] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0];

/// A program and a buffer of [`TRI`] at attribute 0, bound and enabled.
fn setup() {
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glViewport(0, 0, 64, 64);
        let mut vbo: GLuint = 0;
        glGenBuffers(1, &mut vbo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        glBufferData(
            GL_ARRAY_BUFFER,
            core::mem::size_of_val(&TRI) as GLsizeiptr,
            TRI.as_ptr() as *const c_void,
            GL_STATIC_DRAW,
        );
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, core::ptr::null());
    }
    no_error("the setup");
}

/// A complete 64x64 framebuffer object with an RGBA texture at colour 0
/// and, with `depth`, a DEPTH_COMPONENT16 renderbuffer; no stencil. Bound;
/// its name.
fn fbo(depth: bool) -> GLuint {
    let mut fb: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        let mut tex: GLuint = 0;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 64, 64, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        if depth {
            let mut rb: GLuint = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, 64, 64);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, 64, 64);
    }
    no_error("the framebuffer object");
    fb
}

fn bind(fb: GLuint) {
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
}

fn draw() {
    // SAFETY: a plain GL call; setup() bound the program and the array.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
}

/* ---- the words --------------------------------------------------------------------- */

/// The registers that describe depth and stencil to the pixel engine and
/// the rasteriser, in [`Words`]' order.
const REGS: [u32; 10] = [
    GC_PE_DEPTH_CONFIG,
    GC_PE_DEPTH_NORMALIZE,
    GC_PE_DEPTH_STRIDE,
    pe_pipe_depth_addr(0),
    pe_pipe_depth_addr(1),
    GC_PE_STENCIL_OP,
    GC_PE_STENCIL_CONFIG,
    GC_PE_STENCIL_CONFIG_EXT,
    GC_PE_STENCIL_CONFIG_EXT2,
    GC_RA_EARLY_DEPTH,
];

/// What [`REGS`] hold at one DRAW_INSTANCED.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Words {
    depth_config: u32,
    depth_normalize: u32,
    depth_stride: u32,
    depth_addr: [u32; 2],
    stencil_op: u32,
    stencil_config: u32,
    stencil_config_ext: u32,
    stencil_config_ext2: u32,
    ra_early_depth: u32,
}

/// Mesa's words for a framebuffer with no zsbuf (the module comment).
const NO_DEPTH: Words = Words {
    depth_config: GC_PE_DEPTH_MODE_NONE | pe_depth_func(yakogl::backend::GLES_CMP_ALWAYS) | GC_PE_DEPTH_DISABLE_ZS,
    depth_normalize: 0,
    depth_stride: 0,
    depth_addr: [0, 0],
    stencil_op: 0,
    stencil_config: GC_PE_STENCIL_MODE_DISABLED,
    stencil_config_ext: 0,
    stencil_config_ext2: 0,
    ra_early_depth: GC_RA_EARLY_DEPTH_BASE
        | GC_RA_EARLY_DEPTH_FORWARD_Z
        | GC_RA_EARLY_DEPTH_FORWARD_W
        | GC_RA_EARLY_DEPTH_WRITE_DISABLE,
};

/// [`Words`] at every DRAW_INSTANCED of what `f` submits, in order. A
/// register a kick never wrote before its draw reads u32::MAX there: every
/// kick programs its own depth state, nothing is taken from the one before.
fn at_the_draws(f: impl FnOnce()) -> Vec<Words> {
    with_platform(|p| p.kicks.clear());
    f();
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    no_error("the draws");
    let kicks = with_platform(|p| core::mem::take(&mut p.kicks));
    let mut found = Vec::new();
    for words in &kicks {
        let mut cur = [u32::MAX; REGS.len()];
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => {
                    let count = ((w >> 16) & 0x3ff) as usize;
                    let base = (w & 0xffff) * 4;
                    for k in 0..count {
                        let r = base + 4 * k as u32;
                        if let Some(j) = REGS.iter().position(|&x| x == r) {
                            cur[j] = words[i + 1 + k];
                        }
                    }
                    i += 1 + count;
                }
                GC_OP_DRAW_INSTANCED => {
                    found.push(Words {
                        depth_config: cur[0],
                        depth_normalize: cur[1],
                        depth_stride: cur[2],
                        depth_addr: [cur[3], cur[4]],
                        stencil_op: cur[5],
                        stencil_config: cur[6],
                        stencil_config_ext: cur[7],
                        stencil_config_ext2: cur[8],
                        ra_early_depth: cur[9],
                    });
                    i += 4;
                }
                GC_OP_STALL => i += 2,
                _ => i += 1,
            }
        }
    }
    found
}

/// The words of a draw that tests and writes a D24S8 surface: the mode, the
/// format, the stage on, a surface on both pipes, and a rasteriser that
/// agrees with the pixel engine about the early test.
fn assert_depth_draw(w: &Words, what: &str) {
    assert_eq!(w.depth_config & 0xf, GC_PE_DEPTH_MODE_Z, "{what}: DEPTH_MODE_Z in {:#010x}", w.depth_config);
    assert_ne!(w.depth_config & GC_PE_DEPTH_FORMAT_D24S8, 0, "{what}: D24S8 in {:#010x}", w.depth_config);
    /* DISABLE_ZS only where the test and the write moved to the rasteriser */
    assert!(
        w.depth_config & GC_PE_DEPTH_DISABLE_ZS == 0 || w.depth_config & GC_PE_DEPTH_EARLY_Z != 0,
        "{what}: the stage is on, late or early, in {:#010x}",
        w.depth_config
    );
    assert_ne!(w.depth_config & GC_PE_DEPTH_WRITE_ENABLE, 0, "{what}: depth is written");
    assert_eq!(
        w.depth_config & pe_depth_func(7),
        pe_depth_func(yakogl::backend::GLES_CMP_LESS),
        "{what}: GL_LESS in {:#010x}",
        w.depth_config
    );
    assert_eq!(w.depth_normalize, 16777215.0f32.to_bits(), "{what}: 2^24 - 1");
    assert!(w.depth_stride != 0 && w.depth_stride != u32::MAX, "{what}: a stride, {:#x}", w.depth_stride);
    assert!(w.depth_addr[0] != 0 && w.depth_addr[0] != u32::MAX, "{what}: a surface, {:#x}", w.depth_addr[0]);
    assert_eq!(w.depth_addr[0], w.depth_addr[1], "{what}: both pipes name the surface");
    assert_eq!(
        w.ra_early_depth & GC_RA_EARLY_DEPTH_TEST_ENABLE != 0,
        w.depth_config & GC_PE_DEPTH_EARLY_Z != 0,
        "{what}: the rasteriser and the pixel engine agree about the early test"
    );
}

/// The bytes the stand-in OSAL has handed out so far.
fn allocated() -> u64 {
    with_platform(|p| p.bump.values().sum())
}

/// The addresses of the stand-in OSAL's allocations now.
fn live() -> Vec<u64> {
    with_platform(|p| p.allocs.keys().copied().collect())
}

/// No allocation made since `before` ([`live`]) can hold the depth and
/// stencil of the 64x64 targets here: a D24S8 word a pixel.
fn assert_no_depth_surface_since(before: &[u64], what: &str) {
    let made: Vec<usize> =
        with_platform(|p| p.allocs.iter().filter(|(g, _)| !before.contains(g)).map(|(_, a)| a.mem.len() * 8).collect());
    assert!(made.iter().all(|&n| n < 64 * 64 * 4), "{what}: allocations of {made:?} bytes");
}

fn tests_on() {
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
        glEnable(GL_STENCIL_TEST);
    }
}

/* ---- a colour-only draw ------------------------------------------------------------- */

#[test]
fn a_colour_only_draw_has_mesas_no_depth_words() {
    with_backend(|| {
        setup();
        fbo(false);
        let w = at_the_draws(draw);
        assert_eq!(w, [NO_DEPTH]);
        assert_eq!(w[0].depth_config, 0x0100_0700, "Mesa's word");
        assert_eq!(w[0].ra_early_depth, 0x1500_0030, "Mesa's word");
    });
}

/// GL ES 3.0 4.1.5 and 4.1.4: with no depth or stencil buffer the tests
/// count as disabled, whatever glEnable said.
#[test]
fn the_tests_count_as_disabled_without_an_attachment() {
    with_backend(|| {
        setup();
        fbo(false);
        let w = at_the_draws(|| {
            tests_on();
            draw();
        });
        assert_eq!(w, [NO_DEPTH]);
    });
}

/// A clear the pixel engine draws (scissored) is a draw like any other.
#[test]
fn a_clear_quad_has_them_too() {
    with_backend(|| {
        setup();
        fbo(false);
        let w = at_the_draws(|| {
            // SAFETY: plain GL calls.
            unsafe {
                glEnable(GL_SCISSOR_TEST);
                glScissor(0, 0, 16, 16);
                glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
                glDisable(GL_SCISSOR_TEST);
            }
        });
        assert_eq!(w, [NO_DEPTH]);
    });
}

/* ---- no depth surface --------------------------------------------------------------- */

#[test]
fn a_colour_only_draw_takes_no_depth_surface() {
    with_backend(|| {
        setup();
        fbo(false);
        /* the first draw into the target asks for its vertices' and its
         * programs' memory, and for nothing a depth surface would fit in */
        let before = live();
        assert_eq!(at_the_draws(draw), [NO_DEPTH]);
        assert_no_depth_surface_since(&before, "a draw with no depth or stencil image");
        /* and nothing at all is allocated for a second one, tests on */
        let before = allocated();
        let w = at_the_draws(|| {
            tests_on();
            draw();
        });
        assert_eq!(w, [NO_DEPTH]);
        assert_eq!(allocated(), before, "an allocation for a draw into a target already drawn into");
    });
}

/* ---- the switches in one frame ------------------------------------------------------ */

#[test]
fn a_depth_draw_after_a_colour_only_draw_programs_depth_again() {
    with_backend(|| {
        setup();
        let with_depth = fbo(true);
        let colour_only = fbo(false);
        let w = at_the_draws(|| {
            tests_on();
            draw();
            bind(with_depth);
            draw();
        });
        assert_eq!(w.len(), 2, "two DRAW_INSTANCED");
        assert_eq!(w[0], NO_DEPTH);
        assert_depth_draw(&w[1], "the draw with depth");
        let _ = colour_only;
    });
}

#[test]
fn a_colour_only_draw_after_a_depth_draw_programs_no_depth_again() {
    with_backend(|| {
        setup();
        let colour_only = fbo(false);
        let with_depth = fbo(true);
        let before = live();
        let w = at_the_draws(|| {
            tests_on();
            draw();
            bind(colour_only);
            draw();
            bind(with_depth);
            draw();
            bind(colour_only);
            draw();
        });
        assert_eq!(w.len(), 4, "four DRAW_INSTANCED");
        assert_depth_draw(&w[0], "the first draw with depth");
        assert_eq!(w[1], NO_DEPTH);
        assert_depth_draw(&w[2], "the second draw with depth");
        assert_eq!(w[2], w[0], "the same words as before the colour-only draw");
        assert_eq!(w[3], NO_DEPTH);
        assert_no_depth_surface_since(&before, "each draw has its image's depth or none");
    });
}
