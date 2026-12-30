// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): a blend that reduces to ONE, ZERO, ADD on draw buffer
//! 0 turns the blender off there (issue #24).
//!
//! A colour buffer without alpha reads destination alpha 1, so on an RGB8
//! target glBlendFunc(GL_DST_ALPHA, GL_ONE_MINUS_DST_ALPHA) is ONE, ZERO: no
//! blending. A draw with the blender on and those factors writes nothing on
//! this part (measured 2026-09-21, `emit_pe_state` in src/vivante/backend.rs),
//! and Mesa leaves the blender off for them: st_atom_blend.c `fix_xrgb_alpha`
//! rewrites the factors first, then etnaviv_blend.c `etna_blend_state_create`
//! clears `alpha_enable` for ONE, ZERO, ADD in both halves, for every render
//! target. `emit_pe_state` tested the factors before the rewrite, and after it
//! for the later draw buffers alone (tests/gc_mrt_blend_dst_alpha.rs).
//!
//! The stand-in GPU keeps the register state and copies the blend and
//! colour-mask words of every hardware target at each DRAW.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_blend_replace_slot0
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/// The online compiler's store and the back end are process-global.
static STORE: Mutex<()> = Mutex::new(());

const W: u32 = 64;
const H: u32 = 64;

/* ---- the stand-in OSAL: host memory and the register state --------------- */

/// One hardware target of a DRAW: its blend word, its COMPONENTS mask and its
/// OVERWRITE bit.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Target {
    blend: u32,
    mask: u32,
    overwrite: bool,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The register state, as every stream so far has written it.
    state: HashMap<u32, u32>,
    /// The hardware targets of every DRAW so far.
    runs: Vec<Vec<Target>>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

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
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// The targets of the DRAW the state describes.
fn run_draw(p: &mut Platform) {
    let get = |r: u32| p.state.get(&r).copied().unwrap_or(0);
    let run = (0..((get(GC_PS_CONTROL) >> 8) & 7) + 1)
        .map(|rt| match rt {
            0 => {
                let colour = get(GC_PE_COLOR_FORMAT);
                Target {
                    blend: get(GC_PE_ALPHA_CONFIG),
                    mask: (colour >> 8) & 0xf,
                    overwrite: colour & GC_PE_COLOR_FORMAT_OVERWRITE != 0,
                }
            }
            _ => {
                let colour = get(pe_halti5_rt_colormask(rt));
                Target {
                    blend: get(pe_halti5_rt_alpha_config(rt)),
                    mask: (colour >> 4) & 0xf,
                    overwrite: colour & GC_PE_HALTI5_RT_COLORMASK_OVERWRITE != 0,
                }
            }
        })
        .collect();
    p.runs.push(run);
}

/// Walk one stream: every LOAD_STATE into the state, every DRAW noted.
fn execute(p: &mut Platform, words: &[u32]) {
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for (k, &v) in words.iter().skip(i + 1).take(count).enumerate() {
                    p.state.insert(base + 4 * k as u32, v);
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => {
                run_draw(p);
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            return -22;
        }
        let Some(a) = p.allocs.get(&k.stream_gpu) else { return -22 };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: Vec<u32> =
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) }.to_vec();
        execute(p, &words);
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
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| {
        p.state.clear();
        p.runs.clear();
    });
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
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
    with_platform(|p| {
        /* leaked, not freed: an address a static still names must stay memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn link(vs: &str, fs: &str) -> GLuint {
    let compile = |ty: GLenum, src: &str| -> GLuint {
        let text = CString::new(src).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "compile failed:\n{src}");
            s
        }
    };
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, compile(GL_VERTEX_SHADER, vs));
        glAttachShader(p, compile(GL_FRAGMENT_SHADER, fs));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed:\n{vs}\n{fs}");
        p
    }
}

/// A framebuffer of W x H renderbuffers of `formats` at attachments 0..,
/// bound; a 0 is a GL_NONE draw buffer with nothing attached.
fn framebuffer(formats: &[GLenum]) {
    // SAFETY: plain GL calls.
    unsafe {
        let mut fb = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        let mut bufs = Vec::new();
        for (k, &f) in formats.iter().enumerate() {
            let at = GL_COLOR_ATTACHMENT0 + k as u32;
            bufs.push(if f == 0 { GL_NONE } else { at });
            if f != 0 {
                let mut o = 0;
                glGenRenderbuffers(1, &mut o);
                glBindRenderbuffer(GL_RENDERBUFFER, o);
                glRenderbufferStorage(GL_RENDERBUFFER, f, W as GLsizei, H as GLsizei);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, at, GL_RENDERBUFFER, o);
            }
        }
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        assert_eq!(err(), GL_NO_ERROR, "{formats:x?}");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{formats:x?}");
    }
}

/// glBlendFuncSeparate's four factors and glBlendEquationSeparate's two.
#[derive(Clone, Copy, Debug)]
struct Blend {
    func: [GLenum; 4],
    eq: [GLenum; 2],
}

/// glBlendFunc(`src`, `dst`) with GL_FUNC_ADD.
const fn both(src: GLenum, dst: GLenum) -> Blend {
    separate([src, dst, src, dst])
}

const fn separate(func: [GLenum; 4]) -> Blend {
    Blend { func, eq: [GL_FUNC_ADD, GL_FUNC_ADD] }
}

/// One draw with each of `blends`, all in one stream, into a framebuffer of
/// `formats`: the hardware targets of each.
fn draws(formats: &[GLenum], blends: &[Blend]) -> Vec<Vec<Target>> {
    framebuffer(formats);
    let mut fs = String::from("#version 300 es\nprecision highp float;\n");
    let mut body = String::new();
    for k in 0..formats.len() {
        fs += &format!("layout(location = {k}) out vec4 o{k};\n");
        body += &format!("o{k} = vec4(0.5, 0.5, 0.5, 0.25);\n");
    }
    let prog = link(
        "#version 300 es\nlayout(location = 0) in vec4 p;\nvoid main() { gl_Position = p; }\n",
        &format!("{fs}void main() {{\n{body}}}\n"),
    );
    let tri: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    // SAFETY: plain GL calls; the client array outlives the draws.
    unsafe {
        glUseProgram(prog);
        glEnable(GL_BLEND);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, tri.as_ptr() as *const c_void);
        for b in blends {
            glBlendFuncSeparate(b.func[0], b.func[1], b.func[2], b.func[3]);
            glBlendEquationSeparate(b.eq[0], b.eq[1]);
            glDrawArrays(GL_TRIANGLES, 0, 3);
        }
        glFinish();
        assert_eq!(err(), GL_NO_ERROR, "{formats:x?}");
    }
    let r = with_platform(|p| core::mem::take(&mut p.runs));
    assert_eq!(r.len(), blends.len(), "{formats:x?}: one DRAW a draw");
    r
}

/// The blends that are ONE, ZERO, ADD where destination alpha is 1, and the
/// word of each where it is not.
const REDUCED: [(Blend, u32); 5] = [
    (both(GL_DST_ALPHA, GL_ONE_MINUS_DST_ALPHA), 0x0760_0761),
    (both(GL_DST_ALPHA, GL_ZERO), 0x0060_0061),
    (both(GL_ONE, GL_ONE_MINUS_DST_ALPHA), 0x0710_0711),
    /* the halves differ as GL states them and agree once rewritten */
    (separate([GL_DST_ALPHA, GL_ZERO, GL_ONE, GL_ZERO]), 0x0011_0061),
    (separate([GL_ONE, GL_ZERO, GL_ONE, GL_ONE_MINUS_DST_ALPHA]), 0x0711_0011),
];

fn reduced() -> Vec<Blend> {
    REDUCED.map(|(b, _)| b).to_vec()
}

/// A single attachment without alpha: the blender is off and nothing else of
/// the colour words moves (the alpha byte is not written, so no OVERWRITE).
#[test]
fn a_blend_that_reduces_to_replace_is_off_on_a_target_without_alpha() {
    for format in [GL_RGB8, GL_RGB565] {
        on_gc7000(|| {
            let r = draws(&[format], &reduced());
            for (run, (b, _)) in r.iter().zip(REDUCED) {
                assert_eq!(*run, [Target { blend: 0, mask: 0x7, overwrite: false }], "{format:x}, {b:x?}");
            }
        });
    }
}

/// With alpha the same blends read the stored byte: the blender stays on.
#[test]
fn the_same_blends_stay_on_with_alpha() {
    on_gc7000(|| {
        let r = draws(&[GL_RGBA8], &reduced());
        for (run, (b, word)) in r.iter().zip(REDUCED) {
            assert_eq!(*run, [Target { blend: word, mask: 0xf, overwrite: false }], "{b:x?}");
        }
    });
}

/// One half or one equation short of ONE, ZERO, ADD is still a blend, and
/// keeps the word it had, SEPARATE_ALPHA included.
#[test]
fn a_blend_that_does_not_reduce_keeps_its_word() {
    let subtract = |eq| Blend { eq, ..both(GL_DST_ALPHA, GL_ZERO) };
    let cases = [
        /* the colour half alone reduces, then the alpha half alone */
        (separate([GL_DST_ALPHA, GL_ZERO, GL_ONE, GL_ONE]), 0x0111_0011),
        (separate([GL_ONE, GL_ONE, GL_DST_ALPHA, GL_ZERO]), 0x0011_0111),
        (subtract([GL_FUNC_SUBTRACT, GL_FUNC_SUBTRACT]), 0x1010_1011),
        (subtract([GL_FUNC_SUBTRACT, GL_FUNC_ADD]), 0x0011_1011),
        (subtract([GL_FUNC_ADD, GL_FUNC_SUBTRACT]), 0x1011_0011),
        (both(GL_DST_ALPHA, GL_ONE), 0x0110_0111),
        (both(GL_ONE_MINUS_DST_ALPHA, GL_ZERO), 0x0000_0001),
        (both(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA), 0x0540_0541),
        /* off before the rewrite, as it was */
        (both(GL_ONE, GL_ZERO), 0),
    ];
    on_gc7000(|| {
        let r = draws(&[GL_RGB8], &cases.map(|(b, _)| b));
        for (run, (b, word)) in r.iter().zip(cases) {
            assert_eq!(*run, [Target { blend: word, mask: 0x7, overwrite: false }], "{b:x?}");
        }
    });
}

/// Draw buffer 0 decides for itself: a later one with alpha still blends
/// when 0 is off, and 0 still blends when a later one is off.
#[test]
fn draw_buffer_0_decides_for_itself_beside_others() {
    for formats in [[GL_RGB8, GL_RGBA8], [GL_RGBA8, GL_RGB8], [GL_RGB8, GL_RGB8]] {
        on_gc7000(|| {
            let r = draws(&formats, &reduced());
            for (run, (b, word)) in r.iter().zip(REDUCED) {
                let want = formats.map(|f| match f {
                    GL_RGBA8 => Target { blend: word, mask: 0xf, overwrite: false },
                    _ => Target { blend: 0, mask: 0x7, overwrite: false },
                });
                assert_eq!(*run, want, "{formats:x?}, {b:x?}");
            }
        });
    }
}

/// Draws of one stream that turn the blender off and on again each get their
/// own word.
#[test]
fn the_blender_comes_back_on_in_the_same_stream() {
    let (off, on) = (both(GL_DST_ALPHA, GL_ZERO), both(GL_DST_ALPHA, GL_ONE));
    on_gc7000(|| {
        let r = draws(&[GL_RGB8], &[on, off, off, on]);
        let got: Vec<u32> = r.iter().map(|t| t[0].blend).collect();
        assert_eq!(got, [0x0110_0111, 0, 0, 0x0110_0111]);
    });
}
