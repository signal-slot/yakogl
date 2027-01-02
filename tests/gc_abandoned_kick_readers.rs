// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! GC7000UL (Vivante), issue #24: a CPU reader of a texture notices that the
//! render it relies on was thrown away by a GPU reset.
//!
//! The driver's recovery marks the fences it abandons as done, so the back end
//! no longer calls such a kick pending, and the GL core used to skip the wait
//! that alone says -ECANCELED (tests/gc_reset_loss_seen.rs). A relayout, the
//! CPU mipmap filter and a transform feedback capture then took texels that
//! were never drawn for the picture.
//!
//! The stand-in OSAL answers `completed` and `wait` as the driver does and
//! draws nothing. A test renders into a texture, flushes, resets the "GPU"
//! and runs one reader: it must not succeed, must leave the texels alone, and
//! the loss is counted once. The controls complete the kick instead: the
//! reader succeeds without a wait, and asks about a fence at most once.
//!
//! HOST-ONLY: not a board result.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_abandoned_kick_readers
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::gpu_work_lost;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_counters, gc_init, gc_shutdown, yakogl_backend_vivante};

/* ---- the stand-in OSAL ------------------------------------------------------------- */

const ECANCELED: i32 = 125;

#[derive(Default)]
struct Platform {
    bump: u64,
    /// The last fence handed out.
    fence: i64,
    /// Every fence up to this one reads as complete.
    done: i64,
    /// The fences a reset abandoned: after the first, up to the second.
    lost: (i64, i64),
    /// The fence and the timeout of every wait.
    waits: Vec<(i64, i64)>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and the count are
/// process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// `gc_render_recover`: every kick still running is abandoned and reads as done.
fn reset() {
    with_platform(|p| {
        assert!(p.done < p.fence, "the scenario: a kick is running");
        p.lost = (p.done, p.fence);
        p.done = p.fence;
    });
}

/// Every kick finishes, and nobody waited.
fn complete() {
    with_platform(|p| {
        assert!(p.done < p.fence, "the scenario: a kick is running");
        p.done = p.fence;
    });
}

/// Memory is never given back: a static of the library that still names a
/// block must find memory.
unsafe extern "C" fn p_gpu_alloc(heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 28 {
        return -12;
    }
    let cpu = Vec::leak(vec![0u64; size.div_ceil(8)]).as_mut_ptr() as *mut c_void;
    let gpu = with_platform(|p| {
        /* one bump over every heap: no two blocks share an address */
        let at = p.bump;
        p.bump += (size as u64).next_multiple_of(4096);
        heap + 0x1000 + at
    });
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
    0
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; a freed one is cleared.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
        p.fence += 1;
        p.fence
    })
}

/// `gc_render_wait`: a running kick completes; an abandoned one is an error
/// every time.
unsafe extern "C" fn p_wait(fence: i64, timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.waits.push((fence, timeout_us));
        p.done = p.done.max(fence);
        if fence > p.lost.0 && fence <= p.lost.1 {
            -ECANCELED
        } else {
            0
        }
    })
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.done)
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
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// `case` on a fresh back end and platform, with a 64x64 context current.
fn on_gc7000(case: impl FnOnce()) {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| *p = Platform { bump: p.bump, ..Platform::default() });
    // SAFETY: SERIAL is held; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        yakogl::gl::context::gl_context_create(64, 64)
    };
    assert!(!ctx.is_null(), "a context");
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
    gc_shutdown();
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- GL helpers -------------------------------------------------------------------- */

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// How many losses `f` adds to the count.
fn losses(f: impl FnOnce()) -> u32 {
    let before = gpu_work_lost();
    f();
    gpu_work_lost().wrapping_sub(before)
}

fn finish() {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
}

/// What texture `tex` stores: its GPU address and every byte of it.
fn stored(tex: GLuint) -> (u64, Vec<u8>) {
    let c = yakogl::gl::context::current().expect("the context");
    let m = &c.objs_ref().textures[tex as usize].mem;
    // SAFETY: the storage's CPU view; nothing writes it during the copy.
    (m.gpu, unsafe { core::slice::from_raw_parts(m.cpu as *const u8, m.size) }.to_vec())
}

fn texture(target: GLenum) -> GLuint {
    let mut name = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
        glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    name
}

/// glTexImage of level `l` of the bound texture, every byte `value`.
fn define(target: GLenum, internal: GLenum, l: GLint, (w, h, d): (GLsizei, GLsizei, GLsizei), value: u8) {
    let texels = vec![value; (w * h * d * 4) as usize];
    let p = texels.as_ptr().cast();
    // SAFETY: `texels` holds the level.
    unsafe {
        if target == GL_TEXTURE_3D {
            glTexImage3D(target, l, internal as GLint, w, h, d, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        } else {
            glTexImage2D(target, l, internal as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        }
    }
}

/// A framebuffer with level `l` of `tex` (layer 0), left bound.
fn attach(target: GLenum, tex: GLuint, l: GLint) {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        if target == GL_TEXTURE_3D {
            glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, l, 0);
        } else {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, target, tex, l);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
}

/// Render into level `l` of `tex` and glFlush: one kick, still running. Its
/// framebuffer stays bound.
fn render(target: GLenum, tex: GLuint, l: GLint) {
    attach(target, tex, l);
    let before = with_platform(|p| p.fence);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.25, 0.5, 0.75, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
    }
    assert_eq!(err(), GL_NO_ERROR, "the render");
    with_platform(|p| assert!(p.fence > before && p.done < p.fence, "the render is running"));
}

fn unbind_framebuffer() {
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
}

fn generate(target: GLenum) {
    // SAFETY: a plain GL call.
    unsafe { glGenerateMipmap(target) };
}

/* ---- the readers ------------------------------------------------------------------- */

/// A call that reads the texels of a texture a kick rendered into.
struct Reader {
    what: &'static str,
    /// The texture, its render flushed and running; the one returned is where
    /// the reader writes.
    setup: fn() -> GLuint,
    read: fn(),
    /// The GL error after a loss.
    error: GLenum,
}

/// Level `l` of a new texture, uploaded and rendered into.
fn rendered(target: GLenum, internal: GLenum, l: GLint, size: (GLsizei, GLsizei, GLsizei)) -> GLuint {
    let tex = texture(target);
    define(target, internal, l, size, 33);
    assert_eq!(err(), GL_NO_ERROR, "the upload");
    render(target, tex, l);
    unbind_framebuffer();
    tex
}

const READERS: [Reader; 6] = [
    Reader {
        what: "a relayout that keeps level 3",
        setup: || rendered(GL_TEXTURE_2D, GL_RGBA8, 3, (4, 1, 1)),
        read: || define(GL_TEXTURE_2D, GL_RGBA8, 0, (32, 4, 1), 7),
        error: GL_OUT_OF_MEMORY,
    },
    Reader {
        what: "a relayout by a level above 0",
        setup: || rendered(GL_TEXTURE_2D, GL_RGBA8, 3, (4, 1, 1)),
        read: || define(GL_TEXTURE_2D, GL_RGBA8, 2, (8, 1, 1), 7),
        error: GL_OUT_OF_MEMORY,
    },
    Reader {
        what: "a 3D relayout that keeps level 1",
        setup: || rendered(GL_TEXTURE_3D, GL_RGBA8, 1, (4, 4, 4)),
        read: || define(GL_TEXTURE_3D, GL_RGBA8, 0, (9, 8, 8), 7),
        error: GL_OUT_OF_MEMORY,
    },
    /* a sized sRGB texture is not offered to the GPU */
    Reader {
        what: "glGenerateMipmap on the CPU",
        setup: || rendered(GL_TEXTURE_2D, GL_SRGB8_ALPHA8, 0, (16, 16, 1)),
        read: || generate(GL_TEXTURE_2D),
        error: GL_OUT_OF_MEMORY,
    },
    Reader {
        what: "glGenerateMipmap of a 3D texture",
        setup: || rendered(GL_TEXTURE_3D, GL_RGBA8, 0, (8, 8, 8)),
        read: || generate(GL_TEXTURE_3D),
        error: GL_OUT_OF_MEMORY,
    },
    /* the copy's source is the render; a loss has no GL error there, as
     * in glReadPixels: the texture keeps its texels and the loss is counted */
    Reader {
        what: "glCopyTexSubImage2D",
        setup: || {
            let source = rendered(GL_TEXTURE_2D, GL_RGBA8, 0, (16, 16, 1));
            attach(GL_TEXTURE_2D, source, 0);
            let tex = texture(GL_TEXTURE_2D);
            define(GL_TEXTURE_2D, GL_RGBA8, 0, (16, 16, 1), 200);
            tex
        },
        // SAFETY: a plain GL call.
        read: || unsafe { glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 16, 16) },
        error: GL_NO_ERROR,
    },
];

#[test]
fn no_reader_takes_texels_that_a_reset_threw_away() {
    for r in &READERS {
        on_gc7000(|| {
            let tex = (r.setup)();
            assert_eq!(err(), GL_NO_ERROR, "{}", r.what);
            let before = stored(tex);
            reset();
            assert_eq!(losses(r.read), 1, "{}: the loss is counted once", r.what);
            assert_eq!(err(), r.error, "{}", r.what);
            assert!(stored(tex) == before, "{}: texels that were never drawn were used", r.what);
            assert_eq!(losses(finish), 0, "{}: the loss is reported already", r.what);
        });
    }
}

/// The back end's own count of its waits.
fn backend_waits() -> u32 {
    let mut waits = 0;
    // SAFETY: one null, one writable counter.
    unsafe { gc_counters(core::ptr::null_mut(), &mut waits) };
    waits
}

/// `f` neither waits nor asks the OSAL twice about one fence, this time or before.
fn without_a_wait(what: &str, f: impl FnOnce()) {
    let waits = backend_waits();
    assert_eq!(losses(f), 0, "{what}: nothing was lost");
    assert_eq!(backend_waits(), waits, "{what}: the back end waited");
    with_platform(|p| {
        /* a question has a timeout of 0, a wait has none (-1) */
        assert!(p.waits.iter().all(|w| w.1 == 0), "{what}: a wait: {:?}", p.waits);
        let mut asked: Vec<i64> = p.waits.iter().map(|w| w.0).collect();
        asked.sort_unstable();
        let n = asked.len();
        asked.dedup();
        assert_eq!(asked.len(), n, "{what}: a fence was asked about twice: {:?}", p.waits);
    });
}

#[test]
fn a_kick_that_finished_costs_a_reader_no_wait() {
    for r in &READERS {
        on_gc7000(|| {
            let tex = (r.setup)();
            let before = stored(tex);
            complete();
            without_a_wait(r.what, r.read);
            assert_eq!(err(), GL_NO_ERROR, "{}", r.what);
            assert!(stored(tex) != before, "{}: the texels were read and written", r.what);
        });
    }
}

/* ---- the capture ------------------------------------------------------------------- */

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

/// Everything for a capture of a look-up in the bound texture, up to the draw.
/// The feedback buffer holds 0x5a bytes.
fn begin_capture() {
    let vs = "#version 300 es\nprecision highp float;\nuniform highp sampler2D s;\nout vec4 v;\n\
              void main() { v = textureLod(s, vec2(0.5), 0.0); gl_Position = vec4(0.0); }\n";
    let fs = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    let old = [0x5au8; 16];
    // SAFETY: plain GL calls; every pointer outlives its call.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        let names = [c"v".as_ptr()];
        glTransformFeedbackVaryings(p, 1, names.as_ptr(), GL_INTERLEAVED_ATTRIBS);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links");
        glUseProgram(p);
        let mut b = 0;
        glGenBuffers(1, &mut b);
        glBindBuffer(GL_TRANSFORM_FEEDBACK_BUFFER, b);
        glBufferData(GL_TRANSFORM_FEEDBACK_BUFFER, 16, old.as_ptr().cast(), GL_DYNAMIC_READ);
        glBindBufferBase(GL_TRANSFORM_FEEDBACK_BUFFER, 0, b);
        glEnable(GL_RASTERIZER_DISCARD);
        glBeginTransformFeedback(GL_POINTS);
    }
    assert_eq!(err(), GL_NO_ERROR, "the capture begins");
}

fn capture() {
    // SAFETY: a plain GL call.
    unsafe { glDrawArrays(GL_POINTS, 0, 1) };
}

/// The captured bytes.
fn end_capture() -> [u8; 16] {
    let mut out = [0u8; 16];
    // SAFETY: plain GL calls; the mapping holds 16 bytes.
    unsafe {
        glEndTransformFeedback();
        let m = glMapBufferRange(GL_TRANSFORM_FEEDBACK_BUFFER, 0, 16, GL_MAP_READ_BIT) as *const u8;
        assert!(!m.is_null(), "the buffer maps");
        core::ptr::copy_nonoverlapping(m, out.as_mut_ptr(), 16);
        glUnmapBuffer(GL_TRANSFORM_FEEDBACK_BUFFER);
    }
    out
}

#[test]
fn a_capture_of_a_lost_render_is_refused() {
    on_gc7000(|| {
        rendered(GL_TEXTURE_2D, GL_RGBA8, 0, (16, 16, 1));
        begin_capture();
        reset();
        assert_eq!(losses(capture), 1, "the loss is counted once");
        assert_eq!(err(), GL_INVALID_OPERATION, "as after a failed wait");
        assert_eq!(end_capture(), [0x5a; 16], "texels that were never drawn were captured");
        assert_eq!(losses(finish), 0, "the loss is reported already");
    });
}

#[test]
fn a_capture_of_a_finished_render_does_not_wait() {
    on_gc7000(|| {
        rendered(GL_TEXTURE_2D, GL_RGBA8, 0, (16, 16, 1));
        begin_capture();
        complete();
        without_a_wait("a capture", capture);
        assert_eq!(err(), GL_NO_ERROR);
        assert_ne!(end_capture(), [0x5a; 16], "the look-up was captured");
    });
}

/* ---- a chain the GPU was to draw --------------------------------------------------- */

/// A 16x16 texture whose chain is one kick of the GPU, still running.
fn gpu_chain() -> GLuint {
    let tex = texture(GL_TEXTURE_2D);
    define(GL_TEXTURE_2D, GL_RGBA, 0, (16, 16, 1), 33);
    generate(GL_TEXTURE_2D);
    assert_eq!(err(), GL_NO_ERROR);
    with_platform(|p| assert!(p.done < p.fence, "the scenario: the GPU draws the chain"));
    tex
}

/// glGenerateMipmap from level 1 of the bound texture: the CPU's filter.
fn generate_from_level_1() {
    // SAFETY: a plain GL call.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, 1) };
    generate(GL_TEXTURE_2D);
}

/// Another texture's chain, drawn after the reset or not, does not hide it.
#[test]
fn a_chain_that_a_reset_threw_away_is_not_filtered() {
    for newer in [false, true] {
        on_gc7000(|| {
            let tex = gpu_chain();
            reset();
            if newer {
                gpu_chain();
                // SAFETY: a plain GL call.
                unsafe { glBindTexture(GL_TEXTURE_2D, tex) };
            }
            let before = stored(tex);
            assert_eq!(losses(generate_from_level_1), 1, "newer {newer}: counted once");
            assert_eq!(err(), GL_OUT_OF_MEMORY, "newer {newer}");
            assert!(stored(tex) == before, "newer {newer}: a level that was never drawn was filtered");
            assert_eq!(losses(finish), 0, "newer {newer}: the loss is reported already");
        });
    }
}

#[test]
fn a_finished_chain_is_filtered_without_a_wait() {
    on_gc7000(|| {
        gpu_chain();
        complete();
        without_a_wait("the second chain", generate_from_level_1);
        assert_eq!(err(), GL_NO_ERROR);
    });
}

/* ---- calls that read no lost texel -------------------------------------------------- */

/// An upload over a lost render is not refused, and leaves the loss to be
/// counted by the next wait.
#[test]
fn an_upload_over_a_lost_render_is_kept() {
    on_gc7000(|| {
        let tex = rendered(GL_TEXTURE_2D, GL_RGBA8, 0, (16, 16, 1));
        let before = stored(tex);
        reset();
        let texels = [200u8; 16 * 16 * 4];
        let upload = || {
            let p = texels.as_ptr().cast();
            // SAFETY: `texels` holds the level.
            unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 16, 16, GL_RGBA, GL_UNSIGNED_BYTE, p) };
        };
        assert_eq!(losses(upload), 0);
        assert_eq!(err(), GL_NO_ERROR);
        assert!(stored(tex) != before, "the upload is stored");
        assert_eq!(losses(finish), 1, "glFinish meets the loss");
    });
}

/// New storage owes nothing to a render into the old one.
#[test]
fn a_texture_specified_again_does_not_inherit_the_loss() {
    on_gc7000(|| {
        let tex = rendered(GL_TEXTURE_2D, GL_SRGB8_ALPHA8, 0, (16, 16, 1));
        let old = stored(tex).0;
        reset();
        define(GL_TEXTURE_2D, GL_SRGB8_ALPHA8, 0, (32, 32, 1), 7);
        assert_ne!(stored(tex).0, old, "the scenario: new storage");
        assert_eq!(losses(|| generate(GL_TEXTURE_2D)), 0);
        assert_eq!(err(), GL_NO_ERROR, "the new image was never lost");
        assert_eq!(losses(finish), 1, "glFinish meets the loss");
    });
}

/// Storage that glTexImage2D keeps still has the lost render in its other level.
#[test]
fn a_kept_level_stays_lost_after_another_level_is_uploaded() {
    on_gc7000(|| {
        let tex = texture(GL_TEXTURE_2D);
        for (l, side) in [(0, 16), (1, 8), (2, 4)] {
            define(GL_TEXTURE_2D, GL_SRGB8_ALPHA8, l, (side, side, 1), 33);
        }
        render(GL_TEXTURE_2D, tex, 1);
        unbind_framebuffer();
        reset();
        let old = stored(tex).0;
        define(GL_TEXTURE_2D, GL_SRGB8_ALPHA8, 0, (16, 16, 1), 7);
        assert_eq!(err(), GL_NO_ERROR);
        let before = stored(tex);
        assert_eq!(before.0, old, "the scenario: the storage is kept");
        assert_eq!(losses(generate_from_level_1), 1);
        assert_eq!(err(), GL_OUT_OF_MEMORY);
        assert!(stored(tex) == before, "level 2 was made from a level 1 that was never drawn");
    });
}
