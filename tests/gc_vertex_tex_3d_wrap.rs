// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, measured on the Armadillo-X2): a vertex-stage 3D
//! look-up's W wrap is GL_TEXTURE_WRAP_R (family gc-vertex-tex-3d-wrap,
//! tools/cts/x2-gles3-families/gc-vertex-tex-3d-wrap.txt; issue #24).
//!
//! Before 840ea7ec0 SAMP_CTRL0's WWRAP (bits 6-8) carried the S wrap mode for
//! every texture, so a texture.vertex.3d.wrap case whose S and R modes differ
//! wrapped the third axis with the wrong mode (S == R passing). The back end
//! now takes wrap_r for a 3D binding (src/vivante/texture.rs,
//! docs/notes/gc-texture-swizzle-wrap.md); the fragment-stage half of the rule
//! is pinned by tests/es3_tex_swizzle_gc.rs.
//!
//! Each case binds a 2x2x2 RGBA8 texture to a vertex-stage sampler with S and
//! R wrap modes that differ and draws one quad through the GL API on the
//! stand-in OSAL; the kept stream gives slot 0's SAMP_CTRL0. All six S/R pairs
//! of REPEAT, CLAMP_TO_EDGE and MIRRORED_REPEAT, and a 2D control whose W
//! stays on S.
//!
//! HOST-ONLY: the command stream on the host back end, never pictures and
//! not a board result (tools/cts/README.md 2b).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_vertex_tex_3d_wrap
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
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and the streams the back end submits ---- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// Every submitted stream's words, in order.
    kicks: Vec<Vec<u32>>,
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

/* ---- decoding a submitted stream ---- */

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    out.push((base + 4 * k as u32, *v));
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
    out
}

/* ---- a fresh context, back end and OSAL per case ---- */

fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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
        /* leaked, not freed: addresses keep counting up (gc_npot_repeat.rs) */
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

/* ---- GL plumbing ---- */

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

const VS_3D: &str = concat!(
    "#version 300 es\nin vec4 p;\nout vec4 o;\nuniform mediump sampler3D s;\n",
    "void main() { o = texture(s, vec3(p.xy * 0.5 + 0.5, 0.5)); gl_Position = p; }\n"
);
const VS_2D: &str = concat!(
    "#version 300 es\nin vec4 p;\nout vec4 o;\nuniform mediump sampler2D s;\n",
    "void main() { o = texture(s, p.xy * 0.5 + 0.5); gl_Position = p; }\n"
);
const FS: &str =
    concat!("#version 300 es\nprecision mediump float;\nin vec4 o;\nout vec4 c;\n", "void main() { c = o; }\n");

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The hardware's TEXTURE_WRAPMODE values (common_3d.xml.h:107-110), which
/// GL's three wrap modes happen to number the same way.
const WRAP_REPEAT: u32 = 0;
const WRAP_MIRRORED: u32 = 1;
const WRAP_CLAMP: u32 = 2;

/// One quad with the vertex-stage program `vs` sampling unit 0 (a fragment
/// sampler is bound by none, so the vertex stage starts at slot 0), drawn and
/// finished; slot 0's SAMP_CTRL0 from the kept stream.
fn render_quad(vs: &str) -> u32 {
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("draw");
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
    let stream = with_platform(|p| {
        assert!(p.kicks.len() > kicks0, "the quad produced no kick");
        p.kicks.last().cloned().unwrap()
    });
    let w = writes(&stream);
    w.iter()
        .rev()
        .find(|(r, _)| *r == nte_descriptor_samp_ctrl0(0))
        .map(|(_, v)| *v)
        .unwrap_or_else(|| panic!("SAMP_CTRL0 (0x{:x}) was never written", nte_descriptor_samp_ctrl0(0)))
}

/// SAMP_CTRL0's UWRAP, VWRAP, WWRAP (bits 0-2, 3-5, 6-8).
fn wraps(ctrl0: u32) -> [u32; 3] {
    [0, 3, 6].map(|s| (ctrl0 >> s) & 7)
}

fn param(target: GLenum, pname: GLenum, v: GLenum) {
    // SAFETY: a plain GL call.
    unsafe { glTexParameteri(target, pname, v as GLint) };
    no_error("glTexParameteri");
}

/// A 2x2x`depth` RGBA8 texture on unit 0, NEAREST, no mips: two texels on
/// every axis, so no axis collapses to one texel and clamps.
fn texture_3d(depth: i32) {
    let texels = vec![0x80u8; 16 * depth as usize];
    // SAFETY: plain GL calls; `texels` holds the 2x2xdepth image.
    unsafe {
        let mut t: GLuint = 0;
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_3D, t);
        glTexImage3D(
            GL_TEXTURE_3D,
            0,
            GL_RGBA8 as GLint,
            2,
            2,
            depth,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            texels.as_ptr().cast(),
        );
    }
    param(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    param(GL_TEXTURE_3D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    no_error("texture_3d");
}

/// A 2x2 RGBA8 texture on unit 0, NEAREST, no mips.
fn texture_2d() {
    let texels = [0x80u8; 16];
    // SAFETY: plain GL calls; `texels` holds the 2x2 image.
    unsafe {
        let mut t: GLuint = 0;
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8 as GLint, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
    }
    param(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    param(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    no_error("texture_2d");
}

/* ---- the tests ---- */

/// A vertex-stage 3D look-up: WWRAP is GL_TEXTURE_WRAP_R, not the S mode.
/// The six S/R pairs that differ (T stays REPEAT); every pair fails before
/// 840ea7ec0 put wrap_r on WWRAP.
#[test]
fn the_vertex_stage_w_wrap_is_the_r_mode() {
    on_gc7000(|| {
        texture_3d(2);
        let pairs = [
            (GL_REPEAT, GL_CLAMP_TO_EDGE, WRAP_REPEAT, WRAP_CLAMP),
            (GL_REPEAT, GL_MIRRORED_REPEAT, WRAP_REPEAT, WRAP_MIRRORED),
            (GL_CLAMP_TO_EDGE, GL_REPEAT, WRAP_CLAMP, WRAP_REPEAT),
            (GL_CLAMP_TO_EDGE, GL_MIRRORED_REPEAT, WRAP_CLAMP, WRAP_MIRRORED),
            (GL_MIRRORED_REPEAT, GL_REPEAT, WRAP_MIRRORED, WRAP_REPEAT),
            (GL_MIRRORED_REPEAT, GL_CLAMP_TO_EDGE, WRAP_MIRRORED, WRAP_CLAMP),
        ];
        for (s, r, hw_s, hw_r) in pairs {
            param(GL_TEXTURE_3D, GL_TEXTURE_WRAP_S, s);
            param(GL_TEXTURE_3D, GL_TEXTURE_WRAP_T, GL_REPEAT);
            param(GL_TEXTURE_3D, GL_TEXTURE_WRAP_R, r);
            let c = wraps(render_quad(VS_3D));
            let what = format!("S 0x{s:x} R 0x{r:x}");
            assert_eq!(c, [hw_s, WRAP_REPEAT, hw_r], "{what}: SAMP_CTRL0 UWRAP VWRAP WWRAP");
        }
    });
}

/// A vertex-stage 2D look-up has no third coordinate: W stays on S even when
/// R says otherwise (the fragment stage's half is es3_tex_swizzle_gc).
#[test]
fn the_vertex_stage_2d_w_wrap_stays_on_s() {
    on_gc7000(|| {
        texture_2d();
        param(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_MIRRORED_REPEAT);
        param(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_REPEAT);
        param(GL_TEXTURE_2D, GL_TEXTURE_WRAP_R, GL_CLAMP_TO_EDGE);
        assert_eq!(wraps(render_quad(VS_2D)), [WRAP_MIRRORED, WRAP_REPEAT, WRAP_MIRRORED]);
    });
}
