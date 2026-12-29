// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; the Armadillo-X2 stands in for the Verdin): an owned
//! depth image smaller than the colour target limits the render area; the
//! draw is not refused (issue #24, item owned-depth-area).
//!
//! GL lets a framebuffer's attachments differ in size: the render area is
//! their intersection. Mesa limits the framebuffer to the smallest
//! attachment (st_atom_framebuffer.c:61-69, :196-198) and programs the
//! pixel engine with that size. Here a 64x64 RGBA8 texture is the colour
//! target and a 32x32 DEPTH_COMPONENT32F texture (owned SUPER_TILED D24S8
//! storage) the depth attachment, owned storage on. The stand-in GPU
//! executes nothing, so the test reads the streams the draw submits:
//!
//! - the draw is recorded and nothing is refused;
//! - PE_PIPE_DEPTH_ADDR is the depth image's place, the depth test is on;
//! - the scissor and clip windows end at 32x32, not 64x64, so the pixel
//!   engine never addresses depth past the 32x32 image (the pixels of the
//!   colour target outside it are not drawn);
//! - a viewport and scissor larger than the depth image are clamped too;
//! - with both attachments the same size the window is the whole target.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_depth_area
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind as NameKind};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_refused_draws;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL: host memory, and every stream submitted ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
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
            unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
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

/// The writes of the streams submitted since `kicks0`.
fn writes_since(kicks0: usize) -> Vec<(u32, u32)> {
    with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect())
}

fn kicks() -> usize {
    with_platform(|p| p.kicks.len())
}

fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

fn all(w: &[(u32, u32)], reg: u32) -> Vec<u32> {
    w.iter().filter(|(r, _)| *r == reg).map(|(_, v)| *v).collect()
}

/// Run `case` with the Vivante back end up on the stand-in OSAL, owned
/// storage on, and a fresh 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* owned tiled storage, before any texture has storage */
        owned::set_enabled(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
        owned::set_enabled(false);
    }
    with_platform(|p| {
        /* leaked, not freed, as tests/es3_int_rt_gc.rs: an address a static
         * still names must stay memory */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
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

const VS: &str = "#version 300 es\nin highp vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
const FS: &str = "#version 300 es\nprecision mediump float;\nlayout(location = 0) out vec4 o;\n\
                  void main() { o = vec4(1.0, 0.5, 0.25, 1.0); }\n";

fn program() -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The GPU address of texture `name`'s storage, its size in bytes, and the
/// `GlesDraw::depth_id` of the texture.
fn storage_of(name: GLuint) -> (u64, usize, u32) {
    let ctx = yakogl::gl::context::current().expect("a current context");
    let slot = names::slot_of(ctx, NameKind::Texture, name).expect("a texture");
    let t = ctx.texture_object(slot).expect("a texture object");
    (t.mem.gpu, t.mem.size, yakogl::gl::context::ds_object_id(t.serial, true))
}

/// A framebuffer: a `colour` x `colour` RGBA8 texture and a `depth` x
/// `depth` DEPTH_COMPONENT32F texture; the depth texture's name.
fn framebuffer(colour: u32, depth: u32) -> GLuint {
    let (mut ct, mut dt, mut fb) = (0, 0, 0);
    // SAFETY: plain GL calls; no pixels.
    unsafe {
        glGenTextures(1, &mut ct);
        glBindTexture(GL_TEXTURE_2D, ct);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, colour as GLsizei, colour as GLsizei);
        glGenTextures(1, &mut dt);
        glBindTexture(GL_TEXTURE_2D, dt);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH_COMPONENT32F, depth as GLsizei, depth as GLsizei);
        let px: Vec<f32> = vec![1.0; (depth * depth) as usize];
        glTexSubImage2D(
            GL_TEXTURE_2D,
            0,
            0,
            0,
            depth as GLsizei,
            depth as GLsizei,
            GL_DEPTH_COMPONENT,
            GL_FLOAT,
            px.as_ptr() as *const c_void,
        );
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, ct, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, dt, 0);
        assert_eq!(glGetError(), GL_NO_ERROR, "the attachments");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    dt
}

/// Draw the depth-tested quad with a `view` x `view` viewport and, when
/// `scissor` is set, a scissor box of that size; the writes of the streams.
fn draw(view: u32, scissor: Option<u32>) -> Vec<(u32, u32)> {
    let prog = program();
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, view as GLsizei, view as GLsizei);
        if let Some(s) = scissor {
            glEnable(GL_SCISSOR_TEST);
            glScissor(0, 0, s as GLsizei, s as GLsizei);
        }
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
        glDepthMask(1);
        glUseProgram(prog);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        let kicks0 = kicks();
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        assert_eq!(glGetError(), GL_NO_ERROR, "the draw is taken");
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "glFinish after the draw");
        writes_since(kicks0)
    }
}

/// The windows the pixel engine is given end at `edge` pixels.
fn assert_window(w: &[(u32, u32)], edge: u32, what: &str) {
    let right = last(w, GC_SE_SCISSOR_RIGHT).expect("SE_SCISSOR_RIGHT");
    let bottom = last(w, GC_SE_SCISSOR_BOTTOM).expect("SE_SCISSOR_BOTTOM");
    assert_eq!(right, (edge << 16) + GC_SE_SCISSOR_MARGIN_RIGHT, "{what}: scissor right");
    assert_eq!(bottom, (edge << 16) + GC_SE_SCISSOR_MARGIN_BOTTOM, "{what}: scissor bottom");
    assert_eq!(last(w, GC_SE_CLIP_RIGHT), Some((edge << 16) + GC_SE_CLIP_MARGIN), "{what}: clip right");
    assert_eq!(last(w, GC_SE_CLIP_BOTTOM), Some((edge << 16) + GC_SE_CLIP_MARGIN), "{what}: clip bottom");
}

fn taken_with_depth_in_place(dt: GLuint, w: &[(u32, u32)], what: &str) {
    assert!(!w.is_empty(), "{what}: the draw is recorded and submitted");
    let (base, _, _) = storage_of(dt);
    let l = owned::depth_layout(Kind::Tex2D, 32, 32, 1, 1).expect("an owned depth layout");
    let place = base + l.layer_offset(0, 0) as u64;
    for pipe in 0..2 {
        let addrs = all(w, pe_pipe_depth_addr(pipe));
        assert!(!addrs.is_empty(), "{what}: PE_PIPE_DEPTH_ADDR {pipe} is written");
        assert!(addrs.iter().all(|&v| u64::from(v) == place), "{what}: pipe {pipe}'s depth {addrs:x?}");
    }
    assert_eq!(last(w, GC_PE_DEPTH_STRIDE), Some(l.level[0].pitch), "{what}: the depth image's pitch");
    let config = last(w, GC_PE_DEPTH_CONFIG).expect("PE_DEPTH_CONFIG");
    assert_ne!(config & GC_PE_DEPTH_SUPER_TILED, 0, "{what}: super-tiled");
    assert_ne!(config & GC_PE_DEPTH_WRITE_ENABLE, 0, "{what}: depth is tested and written");
}

/// A 64x64 colour target with a 32x32 owned depth image: the draw is taken
/// and the render area is 32x32, however large the viewport and scissor.
#[test]
fn an_owned_depth_image_smaller_than_the_colour_target_limits_the_render_area() {
    for (view, scissor) in [(64, None), (64, Some(48)), (32, None)] {
        on_gc7000(|| {
            let what = format!("viewport {view}, scissor {scissor:?}");
            let dt = framebuffer(64, 32);
            let refused0 = (gc_refused_draws(), yakogl::backend::draws_refused());
            let w = draw(view, scissor);
            assert_eq!((gc_refused_draws(), yakogl::backend::draws_refused()), refused0, "{what}: nothing refused");
            taken_with_depth_in_place(dt, &w, &what);
            assert_window(&w, 32, &what);
        });
    }
}

/// Control: the same size on both attachments keeps the whole target.
#[test]
fn equal_attachments_keep_the_whole_window() {
    on_gc7000(|| {
        let dt = framebuffer(32, 32);
        let w = draw(32, None);
        taken_with_depth_in_place(dt, &w, "32x32 both");
        assert_window(&w, 32, "32x32 both");
    });
}

/// A smaller depth image under a smaller scissor keeps the scissor.
#[test]
fn a_scissor_inside_the_depth_image_is_kept() {
    on_gc7000(|| {
        let dt = framebuffer(64, 32);
        let w = draw(64, Some(16));
        taken_with_depth_in_place(dt, &w, "scissor 16");
        assert_window(&w, 16, "scissor 16");
    });
}
