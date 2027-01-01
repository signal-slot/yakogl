// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the raster state group's key holds what
//! `emit_raster_state` reads of the depth image (issue #24, item
//! raster-key-ds-size).
//!
//! A depth image smaller than the colour target limits the SE scissor and
//! clip (registers 0x00c08, 0x00c0c, 0x00c20, 0x00c24) to its size, and only
//! when the draw has owned depth. Draws of one stream by one program into one
//! colour target, which differ only in the depth attachment, each have their
//! own window. Before, the later draws kept the first one's words.
//!
//! The dedup's verify mode is off here: it panics inside `gc_draw`, which
//! aborts the process. The registers in effect at each DRAW_INSTANCED are
//! read from the submitted stream instead.
//!
//! What it cannot see: the GPU.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_raster_key_depth_size
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::dedup;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/gc_mrt_sizes.rs) ------------------------ */

struct Alloc {
    mem: Box<[u64]>,
}

/// One DRAW of a submitted stream: the window the SE registers held, `[x0,
/// y0, x1, y1]` in pixels, and the stream it was in.
#[derive(Clone, Copy, Debug)]
struct Drawn {
    window: [u32; 4],
    stream: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    streams: usize,
    draws: Vec<Drawn>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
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
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// The window the SE registers of `regs` name. The scissor's and the clip's
/// right and bottom edges must agree, each with its own margin.
fn window(p: &mut Platform, regs: &BTreeMap<u32, u32>) -> [u32; 4] {
    let r = |reg: u32| regs.get(&reg).copied().unwrap_or(0);
    let right = r(GC_SE_SCISSOR_RIGHT).wrapping_sub(GC_SE_SCISSOR_MARGIN_RIGHT);
    let bottom = r(GC_SE_SCISSOR_BOTTOM).wrapping_sub(GC_SE_SCISSOR_MARGIN_BOTTOM);
    let clip = [r(GC_SE_CLIP_RIGHT), r(GC_SE_CLIP_BOTTOM)].map(|v| v.wrapping_sub(GC_SE_CLIP_MARGIN));
    if clip != [right, bottom] {
        p.faults.push(format!("the clip {clip:x?} is not the scissor's {right:x}, {bottom:x}"));
    }
    [r(GC_SE_SCISSOR_LEFT) >> 16, r(GC_SE_SCISSOR_TOP) >> 16, right >> 16, bottom >> 16]
}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    assert_eq!(len, core::mem::size_of::<GcKick>());
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        let Some(a) = p.allocs.get(&k.stream_gpu).filter(|_| k.magic == GC_KICK_MAGIC) else {
            p.faults.push(format!("a kick of 0x{:x} with magic 0x{:x}", k.stream_gpu, k.magic));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        let mut regs = BTreeMap::new();
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            i += match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => {
                    let count = (w >> 16 & 0x3ff) as usize;
                    for (n, v) in words[i + 1..].iter().take(count).enumerate() {
                        regs.insert((w & 0xffff) * 4 + 4 * n as u32, *v);
                    }
                    1 + count
                }
                GC_OP_DRAW_INSTANCED => {
                    let win = window(p, &regs);
                    p.draws.push(Drawn { window: win, stream: p.streams });
                    4
                }
                GC_OP_STALL => 2,
                _ => 1,
            };
        }
        p.streams += 1;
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context, the dedup's verify mode off.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| p.draws.clear());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        dedup::set_verify(false);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    dedup::set_verify(true);
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- GL plumbing --------------------------------------------------------- */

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

fn program() -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The colour target's size.
const COLOUR: (u32, u32) = (64, 48);

/// A `w` x `h` texture of `format`.
fn texture(format: GLenum, (w, h): (u32, u32)) -> GLuint {
    let mut name = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexStorage2D(GL_TEXTURE_2D, 1, format, w as GLsizei, h as GLsizei);
    }
    no_error("the texture");
    name
}

/// A framebuffer over one [`COLOUR`] target draws a quad of the whole target
/// once per entry of `depths` (the depth texture's size, or none), all by one
/// program in one stream. Returns each draw's window.
fn windows(depths: &[Option<(u32, u32)>]) -> Vec<[u32; 4]> {
    let mut got = Vec::new();
    on_gc7000(|| {
        let colour = texture(GL_RGBA8, COLOUR);
        let images: Vec<GLuint> = depths.iter().map(|d| d.map_or(0, |s| texture(GL_DEPTH_COMPONENT24, s))).collect();
        let p = program();
        let refused = gc_refused_draws();
        let mut fbo = 0;
        // SAFETY: plain GL calls; QUAD is a static.
        unsafe {
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, colour, 0);
            glViewport(0, 0, COLOUR.0 as GLsizei, COLOUR.1 as GLsizei);
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_ALWAYS);
            glUseProgram(p);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            for &image in &images {
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, image, 0);
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                no_error("the draw");
            }
            glFinish();
        }
        no_error("glFinish");
        assert_eq!(gc_refused_draws(), refused, "nothing is refused");
        let draws = with_platform(|p| p.draws.clone());
        assert!(draws.iter().all(|d| d.stream == draws[0].stream), "one stream: {draws:?}");
        got = draws.iter().map(|d| d.window).collect();
    });
    got
}

/* ---- the tests ----------------------------------------------------------- */

const WHOLE: [u32; 4] = [0, 0, COLOUR.0, COLOUR.1];

#[test]
fn a_changed_depth_size_changes_the_window_within_a_stream() {
    let (big, small) = (Some(COLOUR), Some((32, 32)));
    assert_eq!(windows(&[big, small, big]), [WHOLE, [0, 0, 32, 32], WHOLE]);
    assert_eq!(windows(&[small, big, small]), [[0, 0, 32, 32], WHOLE, [0, 0, 32, 32]]);
}

/// The width and the height each alone.
#[test]
fn each_side_of_the_depth_image_is_in_the_key() {
    assert_eq!(windows(&[Some(COLOUR), Some((32, 48))]), [WHOLE, [0, 0, 32, 48]]);
    assert_eq!(windows(&[Some(COLOUR), Some((64, 20))]), [WHOLE, [0, 0, 64, 20]]);
}

#[test]
fn a_draw_without_depth_beside_one_with_owned_depth_has_its_own_window() {
    let small = Some((32, 32));
    assert_eq!(windows(&[small, None, small]), [[0, 0, 32, 32], WHOLE, [0, 0, 32, 32]]);
    assert_eq!(windows(&[None, small, None]), [WHOLE, [0, 0, 32, 32], WHOLE]);
}
