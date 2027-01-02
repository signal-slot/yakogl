// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000 and the STM32MP257F-DK's GPU: every program the GL core uploads
//! for a draw, its variants included, and every program the back end uploads
//! for itself asks the allocator for a 256-byte boundary (`alloc_program`,
//! src/gl/draw.rs; `upload_shader`, src/vivante/backend.rs). The real Vivante
//! back end and the online compiler draw over a stand-in OSAL that records the
//! flags of each allocation in the shader heap:
//!
//! * the back end's clear vertex, clear fragment and mipmap fragment
//!   programs, which `gc_init` uploads before the first draw;
//! * a program's own vertex and fragment code;
//! * its blend variant (the gl_FrontFacing twin);
//! * the state variant the build has: the sampler-state variant (a build
//!   that reports ES 2.0) or the 128-bit plane variant (a build that reports
//!   ES 3.0).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_program_align
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test gc_program_align
//! cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test gc_program_align
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online every-declared
//! gate: test host-test,gpu-vivante,shaderc-online,report-es2 every-declared
//! gate: test host-test,vivante-st,shaderc-online every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::GLES_HEAP_SHADER;
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glFrontFace, glGetError, glViewport};
use yakogl::gl::texture::{glBindTexture, glGenTextures, glTexImage2D, glTexParameteri};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OSAL_MEM_ALIGN_SHIFT, OSAL_MEM_DATA};
use yakogl::vivante::backend::{gc_init, gc_refused_draws, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};

/* ---- the stand-in OSAL (as tests/gc_es2ctx_drift_blend_key.rs) ------ */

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
    /// The flags of every allocation in the shader heap, in order.
    shader_flags: Vec<u32>,
    /// Those of `gc_init`'s.
    init_shader_flags: Vec<u32>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are
/// process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    let shader_heap = yakogl::backend::heap_base(GLES_HEAP_SHADER);
    with_platform(|p| {
        if heap_base == shader_heap {
            p.shader_flags.push(flags);
        }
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
        with_platform(|p| p.init_shader_flags = core::mem::take(&mut p.shader_flags));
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

/// The flags of a program's allocation: plain data on a 256-byte boundary.
const PROGRAM_FLAGS: u32 = OSAL_MEM_DATA | 8 << OSAL_MEM_ALIGN_SHIFT;

/// A linked program of the two sources, attribute `p` at 0, made current.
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
        glUseProgram(p);
        p
    }
}

/// Draw a triangle; how many shader-heap allocations the draw made, each of
/// which asked for a program's flags.
fn draw(what: &str) -> usize {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    let refused = gc_refused_draws();
    with_platform(|p| p.shader_flags.clear());
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    no_error(what);
    assert_eq!(gc_refused_draws(), refused, "{what}: the draw was refused");
    let flags = with_platform(|p| core::mem::take(&mut p.shader_flags));
    assert!(flags.iter().all(|&f| f == PROGRAM_FLAGS), "{what}: {flags:x?}");
    flags.len()
}

/// A complete one-level 2x2 texture on unit 0 with the filters given.
fn texture(internal: GLenum, format: GLenum, ty: GLenum, min: GLenum, mag: GLenum, levels: bool) {
    let texels = [0x3fu32; 16];
    let mut t = 0;
    // SAFETY: plain GL calls; `texels` holds 2x2 texels of either type.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        for (level, size) in [(0, 2), (1, 1)].into_iter().take(if levels { 2 } else { 1 }) {
            let data = texels.as_ptr() as *const c_void;
            glTexImage2D(GL_TEXTURE_2D, level, internal as GLint, size, size, 0, format, ty, data);
        }
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, mag as GLint);
    }
    no_error("the texture");
}

const VS: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";

/* `gc_init` also takes the incomplete texture's texel from the shader heap,
 * which is no program and asks for no boundary. */
#[test]
fn the_back_ends_own_programs_ask_for_the_boundary() {
    with_backend(|| {
        let flags = with_platform(|p| p.init_shader_flags.clone());
        let (programs, other): (Vec<u32>, Vec<u32>) = flags.iter().partition(|&&f| f == PROGRAM_FLAGS);
        assert_eq!(programs.len(), 3, "the clear vertex, clear fragment and mipmap fragment programs: {flags:x?}");
        assert!(other.iter().all(|&f| f == OSAL_MEM_DATA), "{flags:x?}");
    });
}

#[test]
fn a_programs_own_code_asks_for_the_boundary() {
    with_backend(|| {
        program(VS, "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n");
        assert_eq!(draw("the first draw"), 2, "the vertex and the fragment program");
        assert_eq!(draw("the second draw"), 0, "uploaded once");
    });
}

#[test]
fn a_blend_variant_asks_for_the_boundary() {
    with_backend(|| {
        program(VS, "precision mediump float;\nvoid main() { gl_FragColor = vec4(gl_FrontFacing ? 1.0 : 0.5); }\n");
        /* the window is y-flipped, so it is glFrontFace(GL_CW) that draws
         * with the shader's own binary and GL_CCW that takes the twin */
        // SAFETY: a plain GL call.
        unsafe { glFrontFace(GL_CW) };
        assert_eq!(draw("the program's own"), 2);
        // SAFETY: a plain GL call.
        unsafe { glFrontFace(GL_CCW) };
        assert_eq!(draw("the other winding"), 1, "the fragment shader's front-facing twin");
    });
}

/* One test in every build, so that each row runs every test declared here:
 * which of the two variants it draws depends on the ES version reported. */
#[test]
fn the_builds_state_variant_asks_for_the_boundary() {
    #[cfg(feature = "report-es2")]
    a_sampler_state_variant();
    #[cfg(not(feature = "report-es2"))]
    a_128_bit_plane_variant();
}

/* The GC7000's sampler-state variant is the magnification switch's, which
 * only a build that reports ES 2.0 has (shaderc::online::lodkey). */
#[cfg(feature = "report-es2")]
fn a_sampler_state_variant() {
    const LOD_VS: &str = "attribute vec4 p;\nuniform sampler2D s;\nvarying vec4 c;\n\
                          void main() { c = texture2DLod(s, p.xy, 0.25); gl_Position = p; }\n";
    const FS: &str = "precision mediump float;\nvarying vec4 c;\nvoid main() { gl_FragColor = c; }\n";
    with_backend(|| {
        program(LOD_VS, FS);
        texture(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE, GL_LINEAR, GL_LINEAR, false);
        assert_eq!(draw("min and mag alike"), 2);
        texture(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE, GL_NEAREST_MIPMAP_NEAREST, GL_LINEAR, true);
        assert!(draw("mag LINEAR, min NEAREST_MIPMAP_NEAREST") > 0, "a sampler-state variant is uploaded");
    });
}

#[cfg(not(feature = "report-es2"))]
fn a_128_bit_plane_variant() {
    const VS3: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    const FS3: &str = "#version 300 es\nprecision highp float;\nuniform highp usampler2D s;\n\
                       out uvec4 o;\nvoid main() { o = texture(s, vec2(0.5)); }\n";
    with_backend(|| {
        program(VS3, FS3);
        texture(GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE, GL_NEAREST, GL_NEAREST, false);
        assert_eq!(draw("one plane"), 2);
        texture(GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT, GL_NEAREST, GL_NEAREST, false);
        assert_eq!(draw("two planes"), 1, "the plane-joined fragment variant");
    });
}
