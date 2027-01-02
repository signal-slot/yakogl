// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): glTexImage into storage it keeps waits
//! for a draw that sampled the texture after it was rendered into (issue
//! #24). The texture is rendered, a later draw samples it, and level 1 is
//! specified again at the same size: the upload must not reach the storage
//! before the sampling kick has completed, or the draw reads the new texels.
//! The call folds the render's kick into the texture's last use, and that
//! must not hide the newer sampling kick, submitted or still recorded.
//!
//! The stand-in OSAL completes a kick only when something waits for it. The
//! sampling "job" reads level 1's storage at that moment, so it sees what the
//! GPU would have seen. glTexSubImage2D in the same sequence is the control.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_respecify_keeps_sampling_stamp
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context::GlTexture;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};

/// The bytes level 1 holds while the draw samples it, and the ones uploaded
/// after the draw.
const OLD: u8 = 33;
const NEW: u8 = 99;

/* ---- the stand-in OSAL -------------------------------------------------- */

/// A sampling draw the GPU has not run yet: it reads `len` bytes at
/// `gpu + off` when the CPU waits for `fence` (0: not submitted yet).
struct Sample {
    fence: i64,
    gpu: u64,
    off: usize,
    len: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    submitted: i64,
    completed: i64,
    sample: Option<Sample>,
    /// What the sampling draw read.
    seen: Option<Vec<u8>>,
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
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    if !m.impl_.is_null() {
        with_platform(|p| p.allocs.remove(&m.gpu));
    }
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    if unsafe { (*(kick as *const GcKick)).magic } != GC_KICK_MAGIC {
        return -22;
    }
    with_platform(|p| {
        p.submitted += 1;
        let fence = p.submitted;
        if let Some(s) = p.sample.as_mut().filter(|s| s.fence == 0) {
            s.fence = fence;
        }
        fence
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.completed = p.completed.max(fence);
        let done = p.completed;
        if let Some(s) = p.sample.take_if(|s| s.fence != 0 && s.fence <= done) {
            let mem = p.allocs.get(&s.gpu).expect("the sampled storage is still there");
            assert!(s.off + s.len <= mem.len() * 8, "the level lies in its storage");
            // SAFETY: inside the allocation, checked above.
            let read = unsafe { core::slice::from_raw_parts((mem.as_ptr() as *const u8).add(s.off), s.len) };
            p.seen = Some(read.to_vec());
        }
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.completed)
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
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| (p.sample, p.seen) = (None, None));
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
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/* ---- the texture and the draw ------------------------------------------- */

/// Level 0 is `SIDE` square, level 1 half of it; an array has `LAYERS`.
const SIDE: GLsizei = 16;
const LAYERS: GLsizei = 2;

/// glTexImage2D / glTexImage3D of level `l`, every byte `value`.
fn specify(target: GLenum, l: GLint, value: u8) {
    let side = SIDE >> l;
    let img = vec![value; (side * side * LAYERS * 4) as usize];
    let (internal, p) = (GL_RGBA8 as GLint, img.as_ptr().cast());
    // SAFETY: plain GL calls; `img` holds the level's texels.
    unsafe {
        if target == GL_TEXTURE_2D_ARRAY {
            glTexImage3D(target, l, internal, side, side, LAYERS, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        } else {
            glTexImage2D(target, l, internal, side, side, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        }
    }
    no_error("glTexImage");
}

fn shader(kind: GLenum, source: &str) -> GLuint {
    let source = CString::new(source).unwrap();
    let strings = [source.as_ptr() as *const c_char];
    // SAFETY: plain GL calls; one NUL-terminated string.
    unsafe {
        let s = glCreateShader(kind);
        glShaderSource(s, 1, strings.as_ptr(), core::ptr::null());
        glCompileShader(s);
        s
    }
}

/// A program that fills the target from the texture bound at unit 0.
fn sampling_program(target: GLenum) -> GLuint {
    let (sampler, at) =
        if target == GL_TEXTURE_2D_ARRAY { ("sampler2DArray", "vec3(0.5)") } else { ("sampler2D", "vec2(0.5)") };
    let vs = "#version 300 es\nvoid main() {\n\
        vec2 p = vec2(gl_VertexID & 1, gl_VertexID >> 1);\n\
        gl_Position = vec4(p * 4.0 - 1.0, 0.0, 1.0);\n}\n";
    let fs = format!(
        "#version 300 es\nprecision mediump float;\nuniform mediump {sampler} s;\nout vec4 o;\n\
         void main() {{ o = texture(s, {at}); }}\n"
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

/// Render into level 0 (layer 0) of the texture and glFlush.
fn render_and_flush(target: GLenum, name: GLuint) {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        if target == GL_TEXTURE_2D_ARRAY {
            glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, name, 0, 0);
        } else {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, target, name, 0);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glClearColor(0.5, 0.5, 0.5, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
    }
    no_error("render");
}

fn live(target: GLenum) -> &'static GlTexture {
    let c = yakogl::gl::context::current().expect("a current context");
    c.objs_ref().textures.iter().find(|t| t.used && t.target == target).expect("the texture")
}

#[derive(Clone, Copy, PartialEq)]
enum Sampler {
    /// The sampling draw is flushed before the upload.
    Submitted,
    /// It is still in the frame being recorded.
    Recorded,
}

/// Render into the texture, sample it in a later draw, `upload` level 1:
/// the draw read the old texels, and the storage stayed and took the new.
fn upload_after_sampling(target: GLenum, sampler: Sampler, upload: impl FnOnce()) {
    on_gc7000(|| {
        let mut name = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenTextures(1, &mut name);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(target, name);
            glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        }
        specify(target, 0, OLD);
        specify(target, 1, OLD);
        let program = sampling_program(target);
        render_and_flush(target, name);

        let before = with_platform(|p| p.submitted);
        // SAFETY: plain GL calls; the vertex shader needs no attribute.
        unsafe {
            glUseProgram(program);
            glDrawArrays(GL_TRIANGLES, 0, 3);
        }
        no_error("the sampling draw");
        assert_eq!(with_platform(|p| p.submitted), before, "the draw is recorded");
        let t = live(target);
        let (gpu, off) = (t.mem.gpu, t.level_off[1] as usize);
        let len = t.mem.size - off;
        /* fence 0: the next submit is the draw's */
        with_platform(|p| p.sample = Some(Sample { fence: 0, gpu, off, len }));
        if sampler == Sampler::Submitted {
            // SAFETY: a plain GL call.
            unsafe { glFlush() };
            with_platform(|p| {
                assert!(p.submitted > before, "glFlush submitted the draw");
                assert!(p.completed < p.submitted, "the draw is pending");
            });
        }

        upload();
        no_error("the upload");
        assert_eq!(live(target).mem.gpu, gpu, "the storage is kept");
        // SAFETY: a plain GL call; whatever was not waited for runs now.
        unsafe { glFinish() };

        let seen = with_platform(|p| p.seen.take()).expect("the sampling draw ran");
        assert!(!seen.contains(&NEW), "the draw read texels uploaded after it");
        assert!(seen.contains(&OLD), "the draw read level 1");
        with_platform(|p| {
            let mem = &p.allocs[&gpu];
            // SAFETY: inside the allocation, as the sample above was.
            let now = unsafe { core::slice::from_raw_parts((mem.as_ptr() as *const u8).add(off), len) };
            assert!(now.contains(&NEW), "the upload reached level 1");
        });
    });
}

fn respecify(target: GLenum, sampler: Sampler) {
    upload_after_sampling(target, sampler, || specify(target, 1, NEW));
}

#[test]
fn tex_image_2d_waits_for_a_submitted_sampler() {
    respecify(GL_TEXTURE_2D, Sampler::Submitted);
}

#[test]
fn tex_image_2d_waits_for_a_recorded_sampler() {
    respecify(GL_TEXTURE_2D, Sampler::Recorded);
}

#[test]
fn tex_image_3d_waits_for_a_submitted_sampler() {
    respecify(GL_TEXTURE_2D_ARRAY, Sampler::Submitted);
}

#[test]
fn tex_image_3d_waits_for_a_recorded_sampler() {
    respecify(GL_TEXTURE_2D_ARRAY, Sampler::Recorded);
}

/// The control: glTexSubImage2D in the same sequence.
fn sub_image(sampler: Sampler) {
    upload_after_sampling(GL_TEXTURE_2D, sampler, || {
        let side = SIDE >> 1;
        let img = vec![NEW; (side * side * 4) as usize];
        let p = img.as_ptr().cast();
        // SAFETY: plain GL calls; `img` holds the level's texels.
        unsafe { glTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, side, side, GL_RGBA, GL_UNSIGNED_BYTE, p) };
    });
}

#[test]
fn tex_sub_image_2d_waits_for_a_submitted_sampler() {
    sub_image(Sampler::Submitted);
}

#[test]
fn tex_sub_image_2d_waits_for_a_recorded_sampler() {
    sub_image(Sampler::Recorded);
}
