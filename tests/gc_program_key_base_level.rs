// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): GL_TEXTURE_BASE_LEVEL changed between two draws of one
//! kick reaches the second draw's `textureSize` (issue #24).
//!
//! The size constant a shader reads is the base level's
//! (src/vivante/shader.rs `const_value`), and it is written with the program
//! state group, which is skipped when its key equals the previous draw's
//! (src/vivante/dedup.rs). The key (backend.rs `program_key`) left the base
//! level out, so the second draw kept the first draw's size.
//!
//! Each test draws twice through the GL API and the Vivante back end on a
//! stand-in OSAL that keeps every submitted stream, with base level 1 and
//! then 2 of a 64x64 texture and nothing else changed, and reads the size
//! registers in effect at each DRAW_INSTANCED: (32, 32), then (16, 16).
//!
//! The skip's verify mode (on in a host-test build) is off here, as in a
//! product build: a key that misses an input panics inside `gc_draw`, which
//! aborts the process.
//!
//! HOST-ONLY: what the driver writes; not what the silicon does with it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_program_key_base_level
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::backend::{forget_compiled, SHC_ONLINE};
use yakogl::shaderc::{
    ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX, SHC_VIV_CONST_TEXTURE_HEIGHT, SHC_VIV_CONST_TEXTURE_WIDTH,
};
use yakogl::vivante::dedup;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/es3_texturesize_level_gc.rs) ----------- */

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
/// Serialises the tests: the OSAL pointer, the back end, `g_backend` and the
/// online compiler's store (one static: a compile frees the previous
/// compile's extents) are process-global. Taken once per test, around the
/// compile of [`size_slots`] and the GL draws both.
static SERIAL: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context. The caller holds [`SERIAL`].
fn on_gc7000(case: impl FnOnce()) {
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

/* ---- the streams -------------------------------------------------------- */

/// The registers in effect at each DRAW_INSTANCED of the stream.
fn draw_regs(words: &[u32]) -> Vec<BTreeMap<u32, u32>> {
    let mut regs = BTreeMap::new();
    let mut out = Vec::new();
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
            GC_OP_DRAW_INSTANCED => {
                out.push(regs.clone());
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    out
}

/* ---- the GL side -------------------------------------------------------- */

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The stage that samples.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Vertex,
    Fragment,
}

fn sources(stage: Stage) -> (&'static str, &'static str) {
    match stage {
        Stage::Fragment => (
            "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n",
            "#version 300 es\nprecision highp float;\nuniform highp sampler2D u_sampler;\nout vec4 o_color;\n\
             void main() { o_color = vec4(vec2(textureSize(u_sampler, 0)), 0.0, 1.0); }\n",
        ),
        Stage::Vertex => (
            "#version 300 es\nin highp vec4 a_position;\nuniform highp sampler2D u_sampler;\nout highp vec2 v_size;\n\
             void main() { v_size = vec2(textureSize(u_sampler, 0)); gl_Position = a_position; }\n",
            "#version 300 es\nprecision highp float;\nin highp vec2 v_size;\nout vec4 o_color;\n\
             void main() { o_color = vec4(v_size, 0.0, 1.0); }\n",
        ),
    }
}

/// The constant-file dwords of the sampling stage that hold the texture's
/// width and height, from the shader compiled as glCompileShader does.
fn size_slots(stage: Stage) -> [usize; 2] {
    let (vs, fs) = sources(stage);
    let (kind, src) = match stage {
        Stage::Vertex => (SHC_STAGE_VERTEX, vs),
        Stage::Fragment => (SHC_STAGE_FRAGMENT, fs),
    };
    forget_compiled();
    let text = CString::new(src).unwrap();
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 512];
    let compile = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { compile(kind, text.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    let log: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "{src}: {log}");
    let contents = sh.viv.const_contents();
    [SHC_VIV_CONST_TEXTURE_WIDTH, SHC_VIV_CONST_TEXTURE_HEIGHT]
        .map(|want| contents.iter().position(|&c| c == want).unwrap_or_else(|| panic!("{stage:?}: no slot {want}")))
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
        assert_eq!(ok, 1, "the shader compiles");
        s
    }
}

/// A bound 64x64 RGBA8 texture with its whole chain, on unit 0.
///
/// # Safety
/// A current context.
unsafe fn texture(immutable: bool, min_filter: GLenum) {
    // SAFETY: plain GL calls; no data is read.
    unsafe {
        let mut t: GLuint = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        if immutable {
            glTexStorage2D(GL_TEXTURE_2D, 7, GL_RGBA8, 64, 64);
        } else {
            for level in 0..7 {
                glTexImage2D(
                    GL_TEXTURE_2D,
                    level,
                    GL_RGBA8 as GLint,
                    64 >> level,
                    64 >> level,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    core::ptr::null(),
                );
            }
        }
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min_filter as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    no_error("the texture");
}

/// Two draws of one kick, base level 1 then 2, and the (width, height) in the
/// sampling stage's constant file at each.
fn sizes(stage: Stage, immutable: bool, min_filter: GLenum) -> Vec<[u32; 2]> {
    let _g = one_at_a_time();
    let slots = size_slots(stage);
    let (vs, fs) = sources(stage);
    let mut kicks = Vec::new();
    on_gc7000(|| {
        /* as a product build: a key hit does not write the words */
        dedup::set_verify(false);
        // SAFETY: plain GL calls in the context on_gc7000 made; QUAD is a static.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
            glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
            glBindAttribLocation(p, 0, c"a_position".as_ptr());
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "link failed");
            texture(immutable, min_filter);
            glViewport(0, 0, 64, 64);
            glUseProgram(p);
            glUniform1i(glGetUniformLocation(p, c"u_sampler".as_ptr()), 0);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            glFinish();
            let before = with_platform(|p| p.kicks.len());
            for base in [1, 2] {
                glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, base);
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
                no_error("draw");
            }
            glFinish();
            kicks = with_platform(|p| p.kicks.split_off(before));
        }
        dedup::set_verify(true);
    });
    assert_eq!(kicks.len(), 1, "both draws in one kick");
    let draws = draw_regs(&kicks[0]);
    assert_eq!(draws.len(), 2, "two draws");
    draws
        .iter()
        .map(|regs| {
            let base = match stage {
                Stage::Vertex => GC_SH_HALTI5_UNIFORMS_VS,
                Stage::Fragment => GC_SH_HALTI5_UNIFORMS_PS + regs[&GC_PS_UNIFORM_BASE] * 16,
            };
            slots.map(|s| regs[&(base + 4 * s as u32)])
        })
        .collect()
}

fn check(stage: Stage, immutable: bool) {
    for min_filter in [GL_NEAREST, GL_NEAREST_MIPMAP_NEAREST] {
        let got = sizes(stage, immutable, min_filter);
        assert_eq!(
            got,
            [[32, 32], [16, 16]],
            "{stage:?} stage, immutable {immutable}, min filter 0x{min_filter:x}: textureSize's registers per draw"
        );
    }
}

#[test]
fn immutable_texture_in_the_fragment_stage() {
    check(Stage::Fragment, true);
}

#[test]
fn mutable_texture_in_the_fragment_stage() {
    check(Stage::Fragment, false);
}

#[test]
fn immutable_texture_in_the_vertex_stage() {
    check(Stage::Vertex, true);
}

#[test]
fn mutable_texture_in_the_vertex_stage() {
    check(Stage::Vertex, false);
}
