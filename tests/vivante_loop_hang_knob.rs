// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! The `[loop]` hang knob (src/core/gpu/vivante/knob_loop_hang.rs, the test
//! knob `gc_debug_set_loop_hang`, issue #36745): what each mode does to the
//! words of a submitted stream.
//!
//! * Mode 0 writes the program's own `VS_LOAD_BALANCING` word, the two
//!   instruction prefetches at every draw, and nothing after the last draw;
//!   so do the values that are no mode.
//! * Against mode 0's stream, mode 1 changes the `VS_LOAD_BALANCING` value
//!   and no other word, mode 2 adds one FE to PE semaphore and stall at the
//!   end, and mode 3 lacks the prefetch writes.
//! * Mode 0's two vertex-window words are the part's default: NXP's on the
//!   i.MX 8M Nano, for 1 to 15 outputs, and on the i.MX8MP and the
//!   STM32MP257F the ones they had.
//! * Modes 4 to 8 are NXP's: mode 4 changes the two vertex-window values
//!   (src/core/gpu/vivante/vs_window.rs), mode 5 those and the low byte of
//!   `VS_LOAD_BALANCING`, mode 6 the stall before each draw, mode 7 lacks the
//!   instruction cache invalidate at the stream's start, and mode 8 is mode 4
//!   with one `GL_USC_CONTROL` write there; no other word moves. On the
//!   i.MX 8M Nano the window values are the default, so mode 4 is mode 0.
//!   On the STM32MP257F they are derived from its cache sizes.
//! * Mode 9 compiles the loops without the hidden guard counter: the vertex
//!   program still branches backward, the counter's instructions are gone,
//!   and the stream is mode 0's but for the words that hold a program's
//!   size, registers or address. Under mode 0 again the program is the one
//!   from before.
//! * A switch between two draws of one stream reaches the second draw, though
//!   the shader state group is skipped while its key is unchanged
//!   (src/vivante/dedup.rs).
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps every submitted stream (as
//! tests/gc_state_dedup.rs). What the words do on the GPU is the board's to
//! say.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test vivante_loop_hang_knob
//! cargo test --no-default-features --features host-test,vivante-imx8mn,shaderc-online,test-knobs --test vivante_loop_hang_knob
//! cargo test --no-default-features --features host-test,vivante-st,shaderc-online,test-knobs --test vivante_loop_hang_knob
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-imx8mn,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-st,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glFinish, glGetError, glViewport};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::select::{loop_unguarded, LOOP_CAP};
use yakogl::shaderc::online::vivante::{decode, listing};
use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::cmd::GcCmd;
use yakogl::vivante::dedup;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::knob_loop_hang::{
    gc_debug_set_loop_hang, mode, vs_load_balancing, DRAW_FE_STALL, FRAME_END_STALL, HALF_VERTICES,
    NO_ICACHE_INVALIDATE, NO_LOOP_GUARD, NO_PREFETCH, NXP_WINDOW, NXP_WINDOW_BALANCE, NXP_WINDOW_USC, STREAM,
    USC_CONTROL_NXP,
};
use yakogl::vivante::profile::ACTIVE;
use yakogl::vivante::regs::*;
use yakogl::vivante::shader::{gc_debug_vs_halti5_unk008a0, vs_window_words};
use yakogl::vivante::vs_window::{VsCache, VsWindowWords};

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
/// Serialises the tests: the OSAL pointer, the back end, the state cache and
/// `g_backend` are process-global.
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
        p.kicks.push(words.to_vec());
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
/// fresh 64x64 context. The stand-in starts empty and hands out the same
/// addresses as at the last start (the memory of earlier cases is leaked,
/// not reused), so two runs of one GL sequence get the same streams.
fn with_backend<R>(case: impl FnOnce() -> R) -> R {
    with_platform(|p| {
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        *p = Platform::default();
    });
    // SAFETY: the caller holds SERIAL; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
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

/// A linked program of `vs` and `fs`, attribute `p` at 0.
fn program(vs: &str, fs: &str) -> GLuint {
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

/* ---- the streams ------------------------------------------------------------------- */

/// A vertex loop, as glmark2's `[loop]` scenes have, and one varying.
const LOOP_VS: &str = "attribute vec4 p;\nuniform int n;\nvarying vec4 v;\n\
                       void main() {\n  float d = fract(p.x);\n\
                       for (int i = 0; i < n; i++) d = fract(3.0 * d);\n\
                       v = vec4(d); gl_Position = p; }\n";
const LOOP_FS: &str = "precision mediump float;\nvarying vec4 v;\nvoid main() { gl_FragColor = v; }\n";

/// The same loop with the position as its one output, as glmark2's.
const ONE_OUTPUT_VS: &str = "attribute vec4 p;\nuniform int n;\n\
                             void main() {\n  float d = fract(p.x);\n\
                             for (int i = 0; i < n; i++) d = fract(3.0 * d);\n\
                             gl_Position = p + vec4(d); }\n";
const ONE_OUTPUT_FS: &str = "void main() { gl_FragColor = vec4(1.0); }\n";

/// The statements of glmark2's `[loop]` vertex shader, in their order (the
/// text is ours; driver/tools/pvrlab/gl_test_loopstress.inc has the same).
const GLMARK2_VS: &str = "attribute vec3 p;\nuniform mat4 mvp;\nuniform int n;\nvarying vec4 v;\n\
                          void main() {\n  v = vec4(1.0);\n  float d = fract(p.x);\n\
                          for (int i = 0; i < n; i++) d = fract(3.0 * d);\n\
                          gl_Position = mvp * vec4(p.x, p.y + 0.1 * d * fract(p.x), p.z, 1.0); }\n";

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// [`LOOP_VS`]'s `VS_LOAD_BALANCING` word (the band of 0 or 1 outputs,
/// docs/notes/gc-vs-load-balancing.md), and mode 1's.
const WORD: u32 = 0x0f3f_0241;
const HALVED: u32 = 0x0f3f_0220;
/// Mode 5's, the word NXP's driver writes.
const NXP_BALANCE: u32 = 0x0f3f_0280;

/// `VS_HALTI5_OUTPUT_COUNT` and `VS_HALTI5_UNK008A0` of one output and of
/// [`LOOP_VS`]'s two: the build's default, then mode 4's. They are the same
/// on the i.MX 8M Nano.
const ONE_OUTPUT: [[u32; 2]; 2] = [
    if NANO { [0x0801, 0x0100_8005] } else { [0x1001, 0x1101_000e] },
    if ST { [0x0801, 0x0100_8007] } else { [0x0801, 0x0100_8005] },
];
const TWO_OUTPUTS: [[u32; 2]; 2] = [
    if NANO {
        [0x1002, 0x0100_8005]
    } else if ST {
        [0x2002, 0x0881_000e]
    } else {
        [0x2002, 0x0221_000e]
    },
    if ST { [0x1002, 0x0100_8007] } else { [0x1002, 0x0100_8005] },
];
const NANO: bool = cfg!(feature = "vivante-imx8mn");
const ST: bool = cfg!(feature = "vivante-st");

/// `(outputs, VS_HALTI5_OUTPUT_COUNT, VS_HALTI5_UNK008A0)` of a draw with no
/// knob: the i.MX 8M Nano's, NXP's words, the i.MX8MP's and the STM32MP257F's
/// (Mesa 26.2.1's 0x8A0).
const NANO_WORDS: [(usize, u32, u32); 6] = [
    (1, 0x0801, 0x0100_8005),
    (2, 0x1002, 0x0100_8005),
    (3, 0x1803, 0x00f0_8005),
    (8, 0x4008, 0x0050_8005),
    (10, 0x500a, 0x0030_8005),
    (15, 0x780f, 0x0030_8005),
];
const PLUS_WORDS: [(usize, u32, u32); 6] = [
    (1, 0x1001, 0x1101_000e),
    (2, 0x2002, 0x0221_000e),
    (3, 0x3003, 0x0161_000e),
    (8, 0x8008, 0x0081_000e),
    (10, 0xa00a, 0x0061_000e),
    (15, 0xf00f, 0x0041_000e),
];
const ST_WORDS: [(usize, u32, u32); 6] = [
    (1, 0x1001, 0x1101_000e),
    (2, 0x2002, 0x0881_000e),
    (3, 0x3003, 0x05a1_000e),
    (8, 0x8008, 0x0221_000e),
    (10, 0xa00a, 0x01b1_000e),
    (15, 0xf00f, 0x0121_000e),
];

/// One stream with a draw under each of `modes`, in that order; the submit
/// is under the last one. The knob is back at 0 after it.
fn stream(modes: &[i32]) -> Vec<u32> {
    stream_of(LOOP_VS, LOOP_FS, modes)
}

fn stream_of(vs: &str, fs: &str, modes: &[i32]) -> Vec<u32> {
    capture(vs, fs, STREAM, modes).0
}

/// As [`stream_of`], with the program compiled and first drawn under
/// `first`; also the vertex program the stream points the GPU at.
fn capture(vs: &str, fs: &str, first: i32, modes: &[i32]) -> (Vec<u32>, Vec<[u32; 4]>) {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(mode(), STREAM, "off by default");
    let (mut kicks, code) = with_backend(|| {
        /* as a product build: a key hit does not write the words */
        dedup::set_verify(false);
        gc_debug_set_loop_hang(first);
        let p = program(vs, fs);
        // SAFETY: plain GL calls in the context with_backend made; QUAD is a static.
        unsafe {
            glViewport(0, 0, 64, 64);
            glUseProgram(p);
            glUniform1i(glGetUniformLocation(p, c"n".as_ptr()), 5);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            /* past the first draw's one-off writes (GL_VARYING_COMPONENT_USE) */
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            glFinish();
            with_platform(|p| p.kicks.clear());
            for &m in modes {
                gc_debug_set_loop_hang(m);
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                no_error("glDrawArrays");
            }
            glFinish();
        }
        gc_debug_set_loop_hang(STREAM);
        dedup::set_verify(true);
        let kicks = with_platform(|p| core::mem::take(&mut p.kicks));
        let code = vertex_program(&kicks[0]);
        (kicks, code)
    });
    assert_eq!(kicks.len(), 1, "every draw in one stream");
    (kicks.pop().unwrap(), code)
}

/// The vertex program `stream` points the GPU at, an instruction an entry.
fn vertex_program(stream: &[u32]) -> Vec<[u32; 4]> {
    let s = states(stream);
    let last = |reg| s.iter().rev().find(|(r, _)| *r == reg).expect("the stream sets the program").1;
    let (at, n) = (u64::from(last(GC_VS_INST_ADDR)), last(GC_VS_HALTI5_RANGE_HIGH) as usize);
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=at).next_back().expect("the program's memory");
        let (code, _) = a.mem[(at - base) as usize / 8..].as_chunks::<2>();
        code[..n].iter().map(|q| [q[0] as u32, (q[0] >> 32) as u32, q[1] as u32, (q[1] >> 32) as u32]).collect()
    })
}

/// Every state the stream loads, `(register, value)`, in its order.
fn states(stream: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for c in commands(stream).iter().filter(|c| c[0] & 0xf800_0000 == GC_OP_LOAD_STATE) {
        let n = ((c[0] >> 16) & 0x3ff) as usize;
        out.extend((0..n).map(|k| ((c[0] & 0xffff) * 4 + 4 * k as u32, c[1 + k])));
    }
    out
}

/// The stream cut into its commands, each with its words.
fn commands(words: &[u32]) -> Vec<Vec<u32>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let n = match words[i] & 0xf800_0000 {
            GC_OP_LOAD_STATE => GcCmd::state_words((words[i] >> 16) & 0x3ff) as usize,
            GC_OP_DRAW_INSTANCED => 4,
            _ => 2, /* STALL and its token; a NOP and its pad */
        };
        out.push(words[i..i + n].to_vec());
        i += n;
    }
    out
}

/// The command that writes `value` into the one register `reg`.
fn write(reg: u32, value: u32) -> Vec<u32> {
    vec![load_state(reg, 1, false), value]
}

/// The values the stream writes into `reg` by a command of its own.
fn values(words: &[u32], reg: u32) -> Vec<u32> {
    commands(words).iter().filter(|c| c[0] == load_state(reg, 1, false)).map(|c| c[1]).collect()
}

fn is_prefetch(c: &[u32]) -> bool {
    *c == write(GC_VS_ICACHE_PREFETCH, 0) || *c == write(GC_PS_ICACHE_PREFETCH, 0)
}

/// `stream`'s commands with each `(register, from, to)` of `changes` made;
/// every one must be there.
fn changed(stream: &[u32], changes: &[(u32, u32, u32)]) -> Vec<Vec<u32>> {
    let mut out = commands(stream);
    for &(reg, from, to) in changes {
        let mut n = 0;
        for c in out.iter_mut().filter(|c| **c == write(reg, from)) {
            c[1] = to;
            n += 1;
        }
        assert_eq!(n, 1, "register 0x{reg:x}: written once, as the second draw's shader group is equal");
    }
    out
}

/// Mode 4's changes to a stream whose program has the words `w`.
fn window(w: [[u32; 2]; 2]) -> Vec<(u32, u32, u32)> {
    vec![(GC_VS_HALTI5_OUTPUT_COUNT, w[0][0], w[1][0]), (GC_VS_HALTI5_UNK008A0, w[0][1], w[1][1])]
}

/* ---- the tests --------------------------------------------------------------------- */

#[test]
fn the_setter_returns_the_previous_mode_and_mode_1_halves_the_low_byte_only() {
    assert_eq!(mode(), STREAM);
    assert_eq!(vs_load_balancing(WORD), WORD);
    assert_eq!(gc_debug_set_loop_hang(1), 0);
    assert_eq!(mode(), HALF_VERTICES);
    assert_eq!(vs_load_balancing(WORD), HALVED);
    assert_eq!(vs_load_balancing(0xffff_ffff), 0xffff_ff7f);
    assert_eq!(gc_debug_set_loop_hang(2), 1);
    assert_eq!(vs_load_balancing(WORD), WORD);
    assert_eq!(gc_debug_set_loop_hang(3), 2);
    assert_eq!(vs_load_balancing(WORD), WORD);
    assert_eq!(gc_debug_set_loop_hang(0), 3);
}

#[test]
fn mode_0_writes_todays_words() {
    let s = stream(&[STREAM, STREAM]);
    assert_eq!(values(&s, GC_VS_LOAD_BALANCING), [WORD], "once: the second draw's shader group is equal");
    let c = commands(&s);
    let draws: Vec<usize> = (0..c.len()).filter(|&i| c[i][0] & 0xf800_0000 == GC_OP_DRAW_INSTANCED).collect();
    assert_eq!(draws.len(), 2);
    for d in draws {
        /* the prefetches, VS then PS, and the RA to PE stall before the draw */
        assert_eq!(c[d - 4], write(GC_VS_ICACHE_PREFETCH, 0));
        assert_eq!(c[d - 3], write(GC_PS_ICACHE_PREFETCH, 0));
        assert_eq!(c[d - 2], write(GC_GL_SEMAPHORE_TOKEN, stall_token(GC_SYNC_RA, GC_SYNC_PE)));
        assert_eq!(c[d - 1], write(GC_GL_STALL_TOKEN, stall_token(GC_SYNC_RA, GC_SYNC_PE)));
    }
    assert_eq!(c.iter().filter(|c| is_prefetch(c)).count(), 4);
    assert_eq!(c.last().unwrap()[0] & 0xf800_0000, GC_OP_DRAW_INSTANCED, "nothing after the last draw");
    for other in [-1, 10, i32::MAX] {
        assert_eq!(stream(&[other, other]), s, "{other} is no mode");
    }
}

#[test]
fn mode_1_changes_the_load_balancing_value_and_no_other_word() {
    let mut want = commands(&stream(&[STREAM, STREAM]));
    for c in &mut want {
        if *c == write(GC_VS_LOAD_BALANCING, WORD) {
            c[1] = HALVED;
        }
    }
    let got = stream(&[HALF_VERTICES, HALF_VERTICES]);
    assert_eq!(values(&got, GC_VS_LOAD_BALANCING), [HALVED]);
    assert_eq!(commands(&got), want);
}

#[test]
fn mode_2_adds_one_stall_at_the_end_of_the_stream() {
    let token = stall_token(GC_SYNC_FE, GC_SYNC_PE);
    let mut want = stream(&[STREAM, STREAM]);
    want.extend(write(GC_GL_SEMAPHORE_TOKEN, token));
    want.extend([GC_OP_STALL, token]);
    assert_eq!(stream(&[FRAME_END_STALL, FRAME_END_STALL]), want);
}

#[test]
fn mode_3_leaves_out_the_two_prefetches_of_every_draw() {
    let mut want = commands(&stream(&[STREAM, STREAM]));
    want.retain(|c| !is_prefetch(c));
    assert_eq!(commands(&stream(&[NO_PREFETCH, NO_PREFETCH])), want);
}

#[test]
fn a_switch_inside_one_stream_reaches_the_next_draw() {
    let s = stream(&[STREAM, HALF_VERTICES, HALF_VERTICES, STREAM]);
    assert_eq!(values(&s, GC_VS_LOAD_BALANCING), [WORD, HALVED, WORD], "written at each switch");
    let s = stream(&[STREAM, NO_PREFETCH, STREAM]);
    assert_eq!(commands(&s).iter().filter(|c| is_prefetch(c)).count(), 4, "the middle draw has none");
}

#[test]
fn the_window_words_for_1_2_3_and_8_outputs_and_no_window_above_16() {
    let revision = if NANO {
        0x6203
    } else if ST {
        0x6205
    } else {
        0x6204
    };
    assert_eq!(ACTIVE.revision, revision, "the i.MX 8M Nano's, the STM32MP257F's or the i.MX8MP's profile");
    let cache = VsCache::of(ACTIVE).expect("the part's cache sizes");
    /* the STM32MP257F's derivation is in vs_window.rs's tests */
    let want = if ST {
        [(1, 0x0801, 0x0100_8007), (2, 0x1002, 0x0100_8007), (3, 0x1803, 0x0100_8007), (6, 0x3006, 0x00b0_8007)]
    } else {
        [(1, 0x0801, 0x0100_8005), (2, 0x1002, 0x0100_8005), (3, 0x1803, 0x00f0_8005), (8, 0x4008, 0x0050_8005)]
    };
    for (n, count, config) in want {
        let w = cache.words(n);
        assert_eq!((w.output_count, w.cache_config), (count, config), "{n} outputs");
    }
    assert!((0..=64).all(|n| cache.words(n).result_window() <= 16));
}

#[test]
fn a_draw_with_every_knob_off_writes_the_parts_own_window_words() {
    for (n, count, config) in if NANO {
        NANO_WORDS
    } else if ST {
        ST_WORDS
    } else {
        PLUS_WORDS
    } {
        /* the position and n - 1 varyings of four components */
        let of = |f: &dyn Fn(usize) -> String| (1..n).map(f).collect::<String>();
        let decl = of(&|i| format!("varying vec4 v{i};\n"));
        let sets = of(&|i| format!("v{i} = p * {i}.5; "));
        let sum = of(&|i| format!(" + v{i}"));
        let vs = format!("attribute vec4 p;\nuniform int n;\n{decl}void main() {{ {sets}gl_Position = p; }}\n");
        let fs = format!("precision highp float;\n{decl}void main() {{ gl_FragColor = vec4(0.5){sum}; }}\n");
        let s = stream_of(&vs, &fs, &[STREAM]);
        assert_eq!(values(&s, GC_VS_OUTPUT_COUNT), [n as u32], "{n} outputs");
        assert_eq!(values(&s, GC_VS_HALTI5_OUTPUT_COUNT), [count], "{n} outputs: 0x870");
        assert_eq!(values(&s, GC_VS_HALTI5_UNK008A0), [config], "{n} outputs: 0x8a0");
        /* what the draw writes is what the library says it writes */
        assert_eq!(vs_window_words(n as u32), VsWindowWords { output_count: count, cache_config: config });
        assert_eq!(gc_debug_vs_halti5_unk008a0(n as u32), config, "{n} outputs: the C query");
    }
}

#[test]
fn mode_4_changes_the_two_window_values_and_no_other_word() {
    for (vs, fs, w) in [(LOOP_VS, LOOP_FS, TWO_OUTPUTS), (ONE_OUTPUT_VS, ONE_OUTPUT_FS, ONE_OUTPUT)] {
        let plain = stream_of(vs, fs, &[STREAM, STREAM]);
        let window_stream = stream_of(vs, fs, &[NXP_WINDOW, NXP_WINDOW]);
        assert_eq!(window_stream.len(), plain.len(), "mode 4 keeps the stream's length");
        let want = changed(&plain, &window(w));
        assert_eq!(commands(&window_stream), want);
        if NANO {
            assert_eq!(want, commands(&stream_of(vs, fs, &[STREAM, STREAM])), "the Nano: mode 4 is mode 0");
        }
    }
}

#[test]
fn mode_5_is_mode_4_and_the_load_balancing_low_byte() {
    let mut changes = window(TWO_OUTPUTS);
    changes.push((GC_VS_LOAD_BALANCING, WORD, NXP_BALANCE));
    let want = changed(&stream(&[STREAM, STREAM]), &changes);
    assert_eq!(commands(&stream(&[NXP_WINDOW_BALANCE, NXP_WINDOW_BALANCE])), want);
}

#[test]
fn mode_6_holds_the_front_end_directly_before_each_draw() {
    let (ra, fe) = (stall_token(GC_SYNC_RA, GC_SYNC_PE), stall_token(GC_SYNC_FE, GC_SYNC_PE));
    let mut want = commands(&stream(&[STREAM, STREAM]));
    let mut draws = 0;
    for i in 2..want.len() {
        if want[i][0] & 0xf800_0000 == GC_OP_DRAW_INSTANCED {
            assert_eq!(want[i - 2..i], [write(GC_GL_SEMAPHORE_TOKEN, ra), write(GC_GL_STALL_TOKEN, ra)]);
            want[i - 2] = write(GC_GL_SEMAPHORE_TOKEN, fe);
            want[i - 1] = vec![GC_OP_STALL, fe];
            draws += 1;
        }
    }
    assert_eq!(draws, 2);
    assert_eq!(commands(&stream(&[DRAW_FE_STALL, DRAW_FE_STALL])), want);
}

#[test]
fn mode_7_leaves_out_the_instruction_cache_invalidate() {
    let invalidate = write(GC_VS_ICACHE_INVALIDATE, GC_VS_ICACHE_INVALIDATE_ALL);
    let mut want = commands(&stream(&[STREAM, STREAM]));
    assert_eq!(want.iter().filter(|c| **c == invalidate).count(), 1, "once, at the stream's start");
    want.retain(|c| *c != invalidate);
    assert_eq!(commands(&stream(&[NO_ICACHE_INVALIDATE, NO_ICACHE_INVALIDATE])), want);
}

#[test]
fn mode_8_is_mode_4_and_one_usc_control_write_at_the_start() {
    assert_eq!(USC_CONTROL_NXP, 0x0002_0002);
    let usc = write(GC_GL_USC_CONTROL, USC_CONTROL_NXP);
    let mut got = commands(&stream(&[NXP_WINDOW_USC, NXP_WINDOW_USC]));
    let at = got.iter().position(|c| *c == usc).expect("no GL_USC_CONTROL write");
    let first = got.iter().position(|c| c[0] == load_state(GC_VS_HALTI5_UNK008A0, 1, false)).unwrap();
    assert!(at < first, "before the first draw's state");
    got.remove(at);
    assert_eq!(got, changed(&stream(&[STREAM, STREAM]), &window(TWO_OUTPUTS)));
}

#[test]
fn a_switch_to_or_from_modes_4_5_and_8_writes_the_shader_words_again() {
    let s = stream(&[STREAM, NXP_WINDOW, NXP_WINDOW, NXP_WINDOW_BALANCE, STREAM, NXP_WINDOW_USC, STREAM]);
    let [ours, nxp] = TWO_OUTPUTS;
    for (i, reg) in [GC_VS_HALTI5_OUTPUT_COUNT, GC_VS_HALTI5_UNK008A0].into_iter().enumerate() {
        /* on the Nano only mode 5's balancing byte makes the group differ: a
         * group whose words are equal is not written again */
        let want = if NANO { vec![nxp[i]; 3] } else { vec![ours[i], nxp[i], nxp[i], ours[i], nxp[i], ours[i]] };
        assert_eq!(values(&s, reg), want, "0x{reg:x}");
    }
    let want = if NANO { vec![WORD, NXP_BALANCE, WORD] } else { vec![WORD, WORD, NXP_BALANCE, WORD, WORD, WORD] };
    assert_eq!(values(&s, GC_VS_LOAD_BALANCING), want);
    /* the cache split only moves where a stream starts */
    assert_eq!(values(&s, GC_GL_USC_CONTROL), []);
}

/// The vertex loop of a program: its listing, its backward branches, and
/// the compares against the guard's limit.
fn vertex_loop(code: &[[u32; 4]]) -> (Vec<String>, usize, usize) {
    let (mut list, mut backward) = (Vec::new(), 0);
    for (i, dw) in code.iter().enumerate() {
        let ins = decode::decode_instr(dw).expect("decodes");
        let mut text = String::new();
        listing::instr_text(&mut text, i, &ins).expect("lists");
        list.push(text);
        if ins.op().name.starts_with("branch") {
            backward += usize::from(ins.get("TARGET").expect("a branch has a target") as usize <= i);
        }
    }
    let past = format!(" {}:s20", LOOP_CAP + 1);
    let guards = list.iter().filter(|t| t.contains("cmp.ge.s32") && t.contains(&past)).count();
    (list, backward, guards)
}

#[test]
fn mode_9_compiles_the_loop_without_its_guard_and_keeps_the_stream() {
    /* what may differ between two programs of one shader: size, registers, address */
    let of_the_program = [GC_VS_INST_ADDR, GC_VS_HALTI5_RANGE_HIGH, GC_VS_ICACHE_COUNT, GC_VS_TEMP_REGISTER_CONTROL];
    for (vs, fs) in [(GLMARK2_VS, LOOP_FS), (LOOP_VS, LOOP_FS), (ONE_OUTPUT_VS, ONE_OUTPUT_FS)] {
        let (off, guarded) = capture(vs, fs, STREAM, &[STREAM, STREAM]);
        let (on, unguarded) = capture(vs, fs, NO_LOOP_GUARD, &[NO_LOOP_GUARD, NO_LOOP_GUARD]);
        assert!(!loop_unguarded::on(), "the compiler's knob follows the mode back to 0");

        let (list, backward, guards) = vertex_loop(&guarded);
        assert_eq!((backward, guards), (1, 1), "mode 0: a loop with its guard: {list:#?}");
        let adds = |l: &[String]| l.iter().filter(|t| t.contains("add.s32")).count();
        assert_eq!(adds(&list), 2, "mode 0: the source's counter and the guard's: {list:#?}");
        let (list, backward, guards) = vertex_loop(&unguarded);
        assert_eq!((backward, guards), (1, 0), "mode 9: a loop, no guard: {list:#?}");
        assert_eq!(adds(&list), 1, "mode 9: the source's own counter alone: {list:#?}");
        assert_eq!(unguarded.len() + 5, guarded.len(), "the guard's five instructions are gone");

        /* the same commands for the same registers, and every other value equal */
        let heads = |s: &[u32]| commands(s).iter().map(|c| (c[0], c.len())).collect::<Vec<_>>();
        assert_eq!(heads(&on), heads(&off));
        let (a, b) = (states(&off), states(&on));
        let moved: Vec<_> = a.iter().zip(&b).filter(|(x, y)| x != y).collect();
        println!("moved (register, mode 0) (register, mode 9): {moved:x?}");
        assert!(moved.iter().any(|(x, _)| x.0 == GC_VS_HALTI5_RANGE_HIGH), "the program's size differs");
        for (x, y) in moved {
            assert!(of_the_program.contains(&x.0), "register 0x{:x}: 0x{:x}, mode 9 0x{:x}", x.0, x.1, y.1);
        }
        let rest =
            |s: &[u32]| commands(s).into_iter().filter(|c| c[0] & 0xf800_0000 != GC_OP_LOAD_STATE).collect::<Vec<_>>();
        assert_eq!(rest(&on), rest(&off), "the draws");

        /* off again: no unguarded program is left in the compile cache's answer */
        assert_eq!(capture(vs, fs, STREAM, &[STREAM, STREAM]), (off, guarded), "mode 0 after mode 9");
    }
}
