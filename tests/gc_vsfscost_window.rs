// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! gl_test case 262 `vsfscost` built with `VSFSCOST_NXP_WINDOW`
//! (driver/tools/pvrlab/gl_test_vsfscost.inc): its two runs of an arm write
//! the two sets of vertex-window words it names. A draw with one vertex
//! output writes NXP's `VS_HALTI5_OUTPUT_COUNT` (0x870) 0x0801 and
//! `VS_HALTI5_UNK008A0` (0x8A0) 0x01008005 in the `nxp` run, and today's
//! words in the `ours` runs before and after it. On the i.MX 8M Nano NXP's
//! words are the default, so there both runs write them and the case compares
//! nothing.
//!
//! The knob's modes are the case's own, read from its table `vfc_words`, and
//! the shaders are the case's `T` arm with no varyings, whose lines the test
//! looks for in the .inc file. A run of an arm is a warm-up draw and three
//! timed ones, each ended by glFinish, as in the case.
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps every submitted stream (as
//! tests/vivante_loop_hang_knob.rs). What the words cost on the GPU is the
//! board's to say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-imx8mn,shaderc-online,test-knobs every-declared
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_vsfscost_window
//! cargo test --no-default-features --features host-test,vivante-imx8mn,shaderc-online,test-knobs --test gc_vsfscost_window
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawElements;
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glFinish, glGetError, glViewport};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribIPointer, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::knob_loop_hang::{gc_debug_set_loop_hang, mode, STREAM};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and the streams the back end submits --------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
    faults: Vec<String>,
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
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        /* leaked, not freed: a static of the library that still names the
         * block must find memory (tests/gc_npot_repeat.rs) */
        match p.allocs.remove(&m.gpu) {
            Some(a) => core::mem::forget(a),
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
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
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

/* ---- the case ---------------------------------------------------------------------- */

const CASE: &str = include_str!("../driver/tools/pvrlab/gl_test_vsfscost.inc");

/// The case's table `vfc_words`, one `{ mode, "name" },` a line.
fn case_words() -> Vec<(i32, &'static str)> {
    let table = CASE.split("} vfc_words[] = {\n").nth(1).expect("the table vfc_words");
    table
        .lines()
        .map_while(|l| l.trim().strip_prefix("{ ")?.strip_suffix(" },"))
        .map(|l| {
            let (mode, name) = l.split_once(", ").expect("a mode and a name");
            (mode.parse().expect("a number"), name.trim_matches('"'))
        })
        .collect()
}

/// The `T` vertex shader with no varyings, as `vfc_make_vs` puts it together.
const VS: &str = "#version 300 es\nprecision highp float;\nuniform mat4 u_m;\nuniform float u_z;\n\
                  uniform vec4 u_a;\nin vec2 a_xy;\nin ivec2 a_aux;\n\
                  void main() {\n    vec4 a = u_a + u_z * vec4(vec2(a_aux), a_xy);\n    \
                  gl_Position = u_m * vec4(a_xy, 0.0, 1.0) + u_z * a;\n}\n";
/// `vfc_make_fs` with no chain step and no varyings.
const FS: &str = "#version 300 es\nprecision highp float;\nuniform vec4 u_b;\n\
                  out vec4 o;\nvoid main() {\n    vec4 a = u_b;\n    o = a;\n}\n";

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

/// The values a stream loads into `reg`, in its order.
fn loads(words: &[u32], reg: u32) -> Vec<u32> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                for k in 0..count {
                    if (w & 0xffff) * 4 + 4 * k as u32 == reg {
                        out.push(words[i + 1 + k]);
                    }
                }
                /* a header and its words, padded to an even number */
                i += (1 + count).next_multiple_of(2);
            }
            GC_OP_DRAW_INSTANCED => i += 4,
            _ => i += 2, /* STALL and its token; a NOP and its pad */
        }
    }
    out
}

/// `(0x870, 0x8A0)` of a one-output draw: the build's default, which on the
/// i.MX 8M Nano is NXP's, and NXP's.
const OURS: (u32, u32) = if cfg!(feature = "vivante-imx8mn") { NXP } else { (0x1001, 0x1101_000e) };
const NXP: (u32, u32) = (0x0801, 0x0100_8005);

#[test]
fn each_run_of_a_one_output_arm_writes_the_words_it_names() {
    let words = case_words();
    assert_eq!(words, [(0, "ours"), (4, "nxp")]);
    assert_eq!((GC_VS_HALTI5_OUTPUT_COUNT, GC_VS_HALTI5_UNK008A0), (0x870, 0x8a0));
    /* the shaders above are the case's */
    for line in [
        "uniform vec4 u_a;\\nin vec2 a_xy;\\nin ivec2 a_aux;\\n",
        "    vec4 a = u_a + u_z * vec4(vec2(a_aux), a_xy);\\n",
        "    gl_Position = u_m * vec4(a_xy, 0.0, 1.0) + u_z * a;\\n}\\n",
    ] {
        assert!(CASE.contains(line), "the case's shader has no {line:?}");
    }
    assert_eq!(mode(), STREAM, "off by default");

    // SAFETY: the tables are statics; one test, one thread.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        yakogl::gl::context::gl_context_create(64, 64)
    };
    assert!(!ctx.is_null(), "context pool exhausted");

    let xy: [f32; 8] = [0.0, 0.0, 8.0, 0.0, 0.0, 2.0, 8.0, 2.0];
    let aux: [i16; 8] = [0, 0, 1, 0, 2, 0, 3, 0];
    let index: [u16; 6] = [0, 1, 2, 1, 3, 2];
    // SAFETY: plain GL calls in the context made above; glBufferData copies
    // the indices, the attribute arrays outlive the draws.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        let a_xy = glGetAttribLocation(p, c"a_xy".as_ptr()) as GLuint;
        let a_aux = glGetAttribLocation(p, c"a_aux".as_ptr()) as GLuint;
        glVertexAttribPointer(a_xy, 2, GL_FLOAT, 0, 0, xy.as_ptr() as *const c_void);
        glVertexAttribIPointer(a_aux, 2, GL_SHORT, 0, aux.as_ptr() as *const c_void);
        glEnableVertexAttribArray(a_xy);
        glEnableVertexAttribArray(a_aux);
        let mut ib = 0;
        glGenBuffers(1, &mut ib);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ib);
        let bytes = core::mem::size_of_val(&index) as GLsizeiptr;
        glBufferData(GL_ELEMENT_ARRAY_BUFFER, bytes, index.as_ptr() as *const c_void, GL_STATIC_DRAW);
        glViewport(0, 0, 64, 64);
        glFinish();
    }

    let refused = yakogl::vivante::backend::gc_refused_draws();
    /* two arms in a row, each under every word set: `ours` is looked at
     * before and after an `nxp` run */
    for run in 0..2 * words.len() {
        let (knob, name) = words[run % words.len()];
        gc_debug_set_loop_hang(knob);
        with_platform(|p| p.kicks.clear());
        for _ in 0..4 {
            // SAFETY: as above.
            unsafe {
                glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, core::ptr::null());
                glFinish();
            }
        }
        let kicks = with_platform(|p| core::mem::take(&mut p.kicks));
        assert_eq!(kicks.len(), 4, "run {run} {name}: one submit a draw");
        let want = if name == "nxp" { NXP } else { OURS };
        for (draw, kick) in kicks.iter().enumerate() {
            let got = (loads(kick, GC_VS_HALTI5_OUTPUT_COUNT), loads(kick, GC_VS_HALTI5_UNK008A0));
            assert_eq!(got, (vec![want.0], vec![want.1]), "run {run} {name}, draw {draw}");
        }
    }
    gc_debug_set_loop_hang(STREAM);
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR);
    assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused, "no draw refused");

    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        gc_shutdown();
    }
    let faults = with_platform(|p| core::mem::take(&mut p.faults));
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}
