// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; measured on the Armadillo-X2 in place of the Verdin):
//! an ES 3.0 depth texture that a draw rendered reads (d, 0, 0, 1) when it
//! is sampled through the D24X8 view, as its texels and Mesa's etnaviv give
//! (issue #24).
//!
//! dEQP-GLES3 fbo.invalidate.whole.unbind_read_color / _stencil /
//! _color_stencil and sub.unbind_read_depth / _stencil / _depth_stencil
//! failed on the X2 at 622b54b4 (tools/cts/log/2026-12-28-x2-gles3-622b54b4-
//! rows03-10/), and at 2b96aa4b and 5fc70100 before it. Each one draws a
//! gradient into an FBO whose colour is an RGBA8 texture and whose depth and
//! stencil points both hold one DEPTH24_STENCIL8 texture, invalidates some
//! attachments (a no-op here), binds the default framebuffer, and draws a
//! quad whose fragment shader writes `texture(depth, uv)` whole. The
//! reference is (d, 0, 0, 1), a red ramp. The six cases are the ones that
//! sample the depth texture; the four that sample the colour pass.
//!
//! The product's dtpu mode 4 samples that depth from the back end's own
//! D24S8 surface (`depth_sample::view_binding`, `GC_TEXFMT_DEPTH_VIEW`).
//! Until 2026-12-28 the view always took the ES 2.0 luminance base
//! (d, d, d, 1), so green and blue read d and the picture came out grey.
//! The view now keeps the binding's own `depth_luminance`, and
//! `texture::descriptor_swizzle` gives D24X8 (R, ZERO, ZERO, ONE) for an
//! ES 3.0 binding.
//!
//! For each of the six cases' invalidations this file runs the same
//! sequence on the stand-in OSAL, with owned storage off as in the product.
//! It checks from the submitted streams that the sampling draw is taken
//! (nothing refused), that slot 0's descriptor is the D24X8 view (format
//! D24X8, level 0 outside the texture's own storage, so the view and not the
//! texels), and that its swizzle is (R, 0, 0, 1). The host OSAL runs no
//! GPU: what the texture unit returns is for the X2 rerun to show.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_depth_view_es3_red
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::depth_sample::GC_TEX_FORMAT_D24X8;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_depth_sample.rs) ------ */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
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
        p.allocs.insert(gpu, Alloc { mem, size });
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

/// `n` words of the stand-in's memory at GPU address `gpu`.
fn words_at(gpu: u64, n: usize) -> Vec<u32> {
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=gpu).next_back().unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        let off = (gpu - base) as usize;
        assert!(off + n * 4 <= a.size, "0x{gpu:x}+{} runs off the allocation at 0x{base:x}", n * 4);
        // SAFETY: inside the allocation (checked just above).
        let b = unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), n * 4) };
        b.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    })
}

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

/// Run `case` with the Vivante back end up on the stand-in OSAL, owned
/// storage off (the product's), and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let (ctx, was) = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        let was = owned::set_enabled(false);
        let c = context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        (c, was)
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    owned::set_enabled(was);
    with_platform(|p| {
        /* leaked, not freed: an address a static still names must stay memory */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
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

fn program(vs: &str, fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

/// dEQP's GradientShader in short: a colour ramp, depth from the vertex z.
const GRAD_VS: &str = "#version 300 es\nin highp vec4 a_position;\nout mediump vec2 v;\n\
                       void main() { gl_Position = a_position; v = a_position.xy * 0.5 + 0.5; }\n";
const GRAD_FS: &str = "#version 300 es\nprecision mediump float;\nin mediump vec2 v;\n\
                       layout(location = 0) out vec4 o;\nvoid main() { o = vec4(v, 0.5, 1.0); }\n";
/// dEQP's Texture2DShader with scale 1 and bias 0: the texel, written whole.
const TEX_FS: &str = "#version 300 es\nprecision mediump float;\nuniform sampler2D u_sampler0;\n\
                      in mediump vec2 v;\nlayout(location = 0) out vec4 o;\n\
                      void main() { o = texture(u_sampler0, v); }\n";

/// drawQuad from (-1, -1, -1) to (1, 1, 1): the depth ramps across the quad.
static GRAD_QUAD: [f32; 16] = [-1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0];
/// drawQuad at z 0.
static FLAT_QUAD: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];

/// The invalidation each failing case makes between the depth pass and the
/// sampling draw; `sub` is glInvalidateSubFramebuffer of the left half.
struct Case {
    name: &'static str,
    attachments: &'static [GLenum],
    sub: bool,
}

const CASES: [Case; 6] = [
    Case { name: "whole.unbind_read_color", attachments: &[GL_COLOR_ATTACHMENT0], sub: false },
    Case { name: "whole.unbind_read_stencil", attachments: &[GL_STENCIL_ATTACHMENT], sub: false },
    Case {
        name: "whole.unbind_read_color_stencil",
        attachments: &[GL_COLOR_ATTACHMENT0, GL_STENCIL_ATTACHMENT],
        sub: false,
    },
    Case { name: "sub.unbind_read_depth", attachments: &[GL_DEPTH_ATTACHMENT], sub: true },
    Case { name: "sub.unbind_read_stencil", attachments: &[GL_STENCIL_ATTACHMENT], sub: true },
    Case { name: "sub.unbind_read_depth_stencil", attachments: &[GL_DEPTH_STENCIL_ATTACHMENT], sub: true },
];

/// The case's sequence; the GPU address and size of the depth texture's own
/// storage, and the writes of the stream that holds the sampling draw.
fn run(c: &Case) -> (u64, usize, Vec<(u32, u32)>) {
    let (mut color, mut depth, mut fbo) = (0, 0, 0);
    let grad = program(GRAD_VS, GRAD_FS);
    let tex = program(GRAD_VS, TEX_FS);
    // SAFETY: plain GL calls; no pixels; the quads are statics.
    unsafe {
        glGenTextures(1, &mut color);
        glBindTexture(GL_TEXTURE_2D, color);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8 as GLint, 64, 64, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glGenTextures(1, &mut depth);
        glBindTexture(GL_TEXTURE_2D, depth);
        let (f, t) = (GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_DEPTH24_STENCIL8 as GLint, 64, 64, 0, f, t, core::ptr::null());
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        no_error("the textures");

        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, color, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, depth, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_TEXTURE_2D, depth, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{}", c.name);
        glViewport(0, 0, 64, 64);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_STENCIL_TEST);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        glStencilFunc(GL_ALWAYS, 1, 0xff);
        glUseProgram(grad);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, GRAD_QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        no_error("the depth pass");

        let n = c.attachments.len() as GLsizei;
        if c.sub {
            glInvalidateSubFramebuffer(GL_FRAMEBUFFER, n, c.attachments.as_ptr(), 0, 0, 32, 64);
        } else {
            glInvalidateFramebuffer(GL_FRAMEBUFFER, n, c.attachments.as_ptr());
        }
        no_error("the invalidate");

        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
        if c.sub {
            glClearColor(0.25, 0.5, 0.75, 1.0);
            glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
            glScissor(32, 0, 32, 64);
            glEnable(GL_SCISSOR_TEST);
        }
        glUseProgram(tex);
        glUniform1i(glGetUniformLocation(tex, c"u_sampler0".as_ptr()), 0);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, depth);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, FLAT_QUAD.as_ptr() as *const c_void);
        let kicks0 = with_platform(|p| p.kicks.len());
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        no_error("the sampling draw");
        glFinish();
        no_error("glFinish");
        if c.sub {
            glDisable(GL_SCISSOR_TEST);
        }
        let stream: Vec<(u32, u32)> = with_platform(|p| {
            assert!(p.kicks.len() > kicks0, "{}: the sampling draw produced no kick", c.name);
            p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect()
        });
        let cx = context::current().expect("a current context");
        let slot = names::slot_of(cx, names::Kind::Texture, depth).expect("a texture name");
        let t = cx.texture_object(slot).expect("a texture object");
        (t.mem.gpu, t.mem.size, stream)
    }
}

/// The words of slot `slot`'s last descriptor in `stream`.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Vec<u32> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot)).expect("slot 0 is described").1;
    assert_ne!(a, 0, "slot 0's descriptor address");
    words_at(u64::from(a), GC_TEXDESC_BYTES / 4)
}

/// Each of the six cases samples its rendered DEPTH24_STENCIL8 texture
/// through the D24X8 view with ES 3.0's (R, 0, 0, 1): what its texels and
/// dEQP's reference give, not the ES 2.0 luminance (d, d, d, 1).
#[test]
fn a_rendered_es3_depth_texture_reads_red_through_the_view() {
    for c in &CASES {
        on_gc7000(|| {
            let refused0 = (gc_refused_draws(), yakogl::backend::draws_refused());
            let (gpu, size, stream) = run(c);
            assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused0, "{}: nothing refused", c.name);
            let d = descriptor(&stream, 0);
            let c0 = d[GC_TEXDESC_CONFIG0 as usize / 4];
            let c1 = d[GC_TEXDESC_CONFIG1 as usize / 4];
            assert_eq!((c0 >> 13) & 0x1f, GC_TEX_FORMAT_D24X8, "{}: slot 0 is the D24X8 view", c.name);
            let lod0 = u64::from(d[texdesc_lod_addr(0) as usize / 4]);
            assert!(
                gpu == 0 || lod0 < gpu || lod0 >= gpu + size as u64,
                "{}: the view reads the depth surface, not the texture's own storage",
                c.name
            );
            let sw = ((c1 >> 8) & 7, (c1 >> 12) & 7, (c1 >> 16) & 7, (c1 >> 20) & 7);
            assert_eq!(
                sw,
                (GC_SWIZZLE_R, GC_SWIZZLE_0, GC_SWIZZLE_0, GC_SWIZZLE_1),
                "{}: (d, 0, 0, 1), as the texels and dEQP's reference",
                c.name
            );
        });
    }
}
