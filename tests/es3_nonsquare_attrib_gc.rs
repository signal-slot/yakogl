// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): a non-square matrix attribute (`mat2x3`, `mat2x4`,
//! `mat3x2`, `mat3x4`, `mat4x2`, `mat4x3`) read through one later column
//! alone is in the program: `glGetAttribLocation` finds it and the draw
//! fetches that column's current value (dEQP default_vertex_attrib.mat*x*,
//! 9bc82915; family tools/cts/x2-gles3-families/gc-select-nonsquare-attrib.txt).
//!
//! `varying_columns` in src/shaderc/online/select.rs knew only mat2/3/4, so
//! the use check looked at column 0, found no read and dropped the attribute.
//! Per type, a vertex shader reads only column 1 (and a second one only the
//! last column); each is linked, the location asked for, and one draw made
//! with the array disabled and the column's register set by
//! glVertexAttrib4f: the staged 16 bytes of some stream are that column.
//!
//! How it runs: the real GL core and the real Vivante back end over a
//! stand-in OSAL that keeps every submitted stream (as
//! tests/gc_current_attrib_stage.rs).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_nonsquare_attrib_gc
//! ```
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::program::{
    glAttachShader, glCreateProgram, glGetActiveAttrib, glGetAttribLocation, glGetProgramiv, glLinkProgram,
    glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glFinish, glGetError, glViewport};
use yakogl::gl::types::*;
use yakogl::gl::vertex::glVertexAttrib4f;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};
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

/// A linked program of the vertex shader `vs` and a trivial fragment shader.
fn program(vs: &str) -> GLuint {
    const FS: &str = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

fn take_kicks() -> Vec<Vec<u32>> {
    with_platform(|p| core::mem::take(&mut p.kicks))
}

/// Every register written in the streams since the last call, last write winning.
fn final_state(kicks: &[Vec<u32>]) -> BTreeMap<u32, u32> {
    let mut regs = BTreeMap::new();
    for words in kicks {
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => {
                    let count = ((w >> 16) & 0x3ff) as usize;
                    let base = (w & 0xffff) * 4;
                    for k in 0..count {
                        regs.insert(base + 4 * k as u32, words[i + 1 + k]);
                    }
                    i += 1 + count;
                }
                GC_OP_DRAW_INSTANCED => i += 4,
                GC_OP_STALL => i += 2,
                _ => i += 1,
            }
        }
    }
    regs
}

/// The 16 bytes at GPU address `gpu`, as four dwords, if inside an allocation.
fn fetch16(gpu: u32) -> Option<[u32; 4]> {
    with_platform(|p| {
        let (&base, a) = p.allocs.range(..=u64::from(gpu)).next_back()?;
        let off = (u64::from(gpu) - base) as usize;
        if off + 16 > a.mem.len() * 8 {
            return None;
        }
        // SAFETY: bounds checked above; the allocation is plain host memory.
        let b = unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), 16) };
        Some(core::array::from_fn(|k| u32::from_ne_bytes(b[4 * k..4 * k + 4].try_into().unwrap())))
    })
}

/// (GLSL type, column count, rows = components of a column, GL type enum)
const TYPES: [(&str, u32, u32, GLenum); 6] = [
    ("mat2x3", 2, 3, 0x8b65),
    ("mat2x4", 2, 4, 0x8b66),
    ("mat3x2", 3, 2, 0x8b67),
    ("mat3x4", 3, 4, 0x8b68),
    ("mat4x2", 4, 2, 0x8b69),
    ("mat4x3", 4, 3, 0x8b6a),
];

/// The vertex shader reading only column `col` of one `ty` attribute `a`.
fn vs_reading(ty: &str, col: u32, rows: u32) -> String {
    let take = match rows {
        2 => "vec4(a[COL], 0.0, 1.0)",
        3 => "vec4(a[COL], 1.0)",
        _ => "a[COL]",
    }
    .replace("COL", &col.to_string());
    format!("#version 300 es\nin highp {ty} a;\nvoid main() {{ gl_Position = {take}; }}\n")
}

fn check_column(ty: &str, cols: u32, rows: u32, col: u32) {
    with_backend(|| {
        // SAFETY: plain GL calls.
        let loc = unsafe {
            let p = program(&vs_reading(ty, col, rows));
            glUseProgram(p);
            glViewport(0, 0, 64, 64);
            glGetAttribLocation(p, c"a".as_ptr())
        };
        assert_ne!(loc, -1, "{ty}: a read only through column {col} lost its attribute row");
        no_error("the program");
        assert!(col < cols);
        let val = [0.125f32, -2.0, 4.5, 8.0];
        // SAFETY: plain GL calls; every array is disabled.
        unsafe {
            for c in 0..cols {
                let v = if c == col { val } else { [0.0; 4] };
                glVertexAttrib4f(loc as GLuint + c, v[0], v[1], v[2], v[3]);
            }
        }
        no_error("the current values");
        let _ = take_kicks();
        // SAFETY: plain GL calls.
        unsafe {
            glDrawArrays(GL_POINTS, 0, 3);
            glFinish();
        }
        no_error("glDrawArrays");
        let regs = final_state(&take_kicks());
        let want: [u32; 4] = core::array::from_fn(|k| val[k].to_bits());
        let found = (0..16)
            .any(|i| regs.get(&nfe_vertex_streams_base_addr(i)).and_then(|&b| fetch16(b)).is_some_and(|w| w == want));
        assert!(found, "{ty} column {col}: no stream stages the column's current value");
    });
}

#[test]
fn a_non_square_matrix_attribute_read_through_column_one_alone_is_in_the_program() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for (ty, cols, rows, _) in TYPES {
        check_column(ty, cols, rows, 1);
    }
}

#[test]
fn a_non_square_matrix_attribute_read_through_its_last_column_alone_is_in_the_program() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for (ty, cols, rows, _) in TYPES {
        check_column(ty, cols, rows, cols - 1);
    }
}

#[test]
fn a_non_square_matrix_attribute_reports_its_gl_type() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for (ty, _cols, rows, gl_type) in TYPES {
        with_backend(|| {
            // SAFETY: plain GL calls.
            unsafe {
                let p = program(&vs_reading(ty, 1, rows));
                let (mut size, mut t): (GLint, GLenum) = (0, 0);
                let mut name = [0 as c_char; 16];
                let mut len: GLsizei = 0;
                glGetActiveAttrib(p, 0, 16, &mut len, &mut size, &mut t, name.as_mut_ptr());
                assert_eq!(no_err_val(), GL_NO_ERROR, "{ty}: glGetActiveAttrib");
                assert_eq!(t, gl_type, "{ty}: the active attribute's type");
                assert_eq!(size, 1);
            }
        });
    }
}

fn no_err_val() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}
