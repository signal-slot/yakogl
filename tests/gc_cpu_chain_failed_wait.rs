// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (Vivante), issue #24: the CPU mipmap filter does not run on a
//! level whose render was lost.
//!
//! A glClear is still unsubmitted when the filter is to run. The stand-in OSAL
//! runs no stream and loses that kick in one of three ways:
//!
//! - `Refused`: the submit fails;
//! - `Hang`: every wait fails and the fence never completes;
//! - `Reset`: the wait fails once, and the fence then reads as complete.
//!
//! glGenerateMipmap of an owned RGBA8 texture must then raise
//! GL_OUT_OF_MEMORY, write no level and count the loss once in
//! `backend::gpu_work_lost`, wherever the loss is met:
//!
//! - the GPU refuses the chain before it starts (its address is off its
//!   layout's alignment): by the GL core's own wait before its filter;
//! - the GPU starts the chain and gives it up: by the submit before the chain,
//!   by the wait for every kick after the chain's refused kick, or by the wait
//!   for a stream slot under a refused level. No later wait fails for it.
//!
//! The controls lose nothing, and the CPU filters the levels. The back end
//! has no filter of its own: asked through its hook for a tiled L8 cube, whose
//! chain the GPU does not draw, it answers 0 and touches nothing.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_cpu_chain_failed_wait
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::sync::Mutex;
use yakogl::backend::{gpu_work_lost, owned_layout, GlesTextureBind, GLES_TEXFMT_L8, GLES_TEXTYPE_CUBE};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_init, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::mipmap::{gc_backend_mip_chains, gc_generate_mipmap};

/* ---- the stand-in OSAL --------------------------------------------------- */

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Loss {
    #[default]
    None,
    Refused,
    Hang,
    Reset,
    /// This many more submits go through, and the ones after fail.
    RefusedAfter(usize),
    /// As `RefusedAfter`, and the first wait then fails as `Reset`'s does.
    RefusedAfterAndReset(usize),
}

#[derive(Default)]
struct Platform {
    bump: u64,
    fence: i64,
    /// The newest fence that reads as complete.
    done: i64,
    /// What becomes of the next kick and the waits.
    loss: Loss,
    /// Submits and waits that failed.
    failed: usize,
    /// The fences a reset threw away: after the first, up to the second.
    /// Each reads as complete, and every wait for it fails, as the driver's.
    thrown: (i64, i64),
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL, the back end and the count are
/// process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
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
        match &mut p.loss {
            Loss::Refused | Loss::RefusedAfter(0) | Loss::RefusedAfterAndReset(0) => {
                p.failed += 1;
                return -5;
            }
            Loss::RefusedAfter(n) | Loss::RefusedAfterAndReset(n) => *n -= 1,
            Loss::None | Loss::Hang | Loss::Reset => {}
        }
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| match p.loss {
        _ if p.thrown.0 < fence && fence <= p.thrown.1 => -125,
        Loss::Hang => {
            p.failed += 1;
            -110
        }
        Loss::Reset | Loss::RefusedAfterAndReset(_) => {
            /* every kick in flight is thrown away and reads as done */
            p.thrown = (p.done, p.fence);
            (p.done, p.loss) = (p.fence, Loss::None);
            p.failed += 1;
            -125
        }
        Loss::None | Loss::Refused | Loss::RefusedAfter(_) => {
            p.done = p.done.max(fence);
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

/// `case` on a fresh back end and platform, with a context current.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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
    with_platform(|p| p.loss = Loss::None);
    // SAFETY: the context made above.
    unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
    gc_shutdown();
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- the cases ------------------------------------------------------------ */

const SIDE: GLsizei = 16;
const LEVELS: usize = 5;

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// (chains the GPU made, chains it left to the CPU)
fn chains() -> (u32, u32) {
    let (mut made, mut refused) = (0, 0);
    // SAFETY: two writable counters.
    unsafe { gc_backend_mip_chains(&mut made, &mut refused) };
    (made, refused)
}

/// Every byte the texture stores.
fn stored(tex: GLuint) -> Vec<u8> {
    let c = yakogl::gl::context::current().expect("the context");
    let m = &c.objs_ref().textures[tex as usize].mem;
    // SAFETY: the storage's CPU view; nothing writes it during the copy.
    unsafe { core::slice::from_raw_parts(m.cpu as *const u8, m.size) }.to_vec()
}

/// A bound 16x16 RGBA8 texture with a colour of its own in every level, and a
/// glClear of its level 0 not submitted yet; and the framebuffer it is in.
fn texture_with_an_unsubmitted_clear() -> (GLuint, GLuint) {
    let (mut tex, mut fb) = (0, 0);
    // SAFETY: plain GL calls; each upload's texels outlive it.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        for l in 0..LEVELS {
            let w = SIDE >> l;
            let texels = [40 + 40 * l as u8, 7, 200 - 30 * l as u8, 255].repeat((w * w) as usize);
            let (l, p) = (l as GLint, texels.as_ptr().cast());
            glTexImage2D(GL_TEXTURE_2D, l, GL_RGBA as GLint, w, w, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        }
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        /* the first render puts the texels in the pixel engine's channel
         * order, so it is over before the one that is lost */
        glFinish();
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert_eq!(err(), GL_NO_ERROR);
    (tex, fb)
}

/* ---- the back end's hook -------------------------------------------------- */

/// Records the pending glClear in the open kick without submitting it: a clear
/// of another framebuffer takes its place as the pending one.
fn record_the_clear() {
    let (mut tex, mut fb) = (0, 0);
    // SAFETY: plain GL calls; no texels are passed.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, SIDE, SIDE, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert_eq!(err(), GL_NO_ERROR);
}

fn hook_after(loss: Loss) {
    on_gc7000(|| {
        let l = owned_layout(GLES_TEXTYPE_CUBE, GLES_TEXFMT_L8, 8, 8, 6, 4).expect("a tiled cube");
        let mut mem = OsalGpuMem::ZERO;
        // SAFETY: a writable descriptor.
        assert_eq!(unsafe { p_gpu_alloc(0x1000_0000, l.bytes as usize, 0, &mut mem) }, 0);
        // SAFETY: the block just allocated.
        unsafe { core::ptr::write_bytes(mem.cpu as *mut u8, 0x77, 64) };
        // SAFETY: as above.
        let bytes = || unsafe { core::slice::from_raw_parts(mem.cpu as *const u8, mem.size) }.to_vec();
        let b = GlesTextureBind {
            format: GLES_TEXFMT_L8,
            type_: GLES_TEXTYPE_CUBE,
            layers: 6,
            base_gpu: mem.gpu,
            cpu: mem.cpu,
            width: 8,
            height: 8,
            bytes: l.bytes,
            mip_levels: 4,
            owned: 1,
            ..GlesTextureBind::ZERO
        };
        texture_with_an_unsubmitted_clear();
        record_the_clear();
        let (before, lost) = (bytes(), gpu_work_lost());
        with_platform(|p| p.loss = loss);
        // SAFETY: a live binding.
        let answer = unsafe { gc_generate_mipmap(&b, 4) };
        assert_eq!(answer, 0, "{loss:?}");
        assert!(bytes() == before, "{loss:?}: a level was written");
        assert_eq!(with_platform(|p| p.failed), 0, "{loss:?}: a submit or a wait was made");
        assert_eq!(gpu_work_lost(), lost, "{loss:?}");
    });
}

/// The back end filters no level on the CPU: a chain the GPU does not draw is
/// the GL core's, asked with a render still unsubmitted or not.
#[test]
fn the_back_end_leaves_a_chain_the_gpu_does_not_draw_alone() {
    for loss in [Loss::None, Loss::Refused, Loss::Hang, Loss::Reset] {
        hook_after(loss);
    }
}

/* ---- glGenerateMipmap ------------------------------------------------------ */

/// [`texture_with_an_unsubmitted_clear`], its address then moved off what the
/// pixel engine renders a level from: the GPU refuses the chain.
fn texture_the_gpu_refuses() -> GLuint {
    let (tex, _) = texture_with_an_unsubmitted_clear();
    let c = yakogl::gl::context::current().expect("the context");
    c.objs().textures[tex as usize].mem.gpu += 32;
    tex
}

fn generate() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    err()
}

fn generate_after(loss: Loss) {
    on_gc7000(|| {
        let tex = texture_the_gpu_refuses();
        let (before, lost, (made, refused)) = (stored(tex), gpu_work_lost(), chains());
        with_platform(|p| p.loss = loss);
        let e = generate();
        assert_eq!(chains(), (made, refused + 1), "{loss:?}: the GPU made no chain");
        assert_eq!(with_platform(|p| p.failed), 1, "{loss:?}: one call met the loss");
        assert!(stored(tex) == before, "{loss:?}: a level was filtered from a level 0 never drawn");
        assert_eq!(e, GL_OUT_OF_MEMORY, "{loss:?}");
        assert_eq!(gpu_work_lost().wrapping_sub(lost), 1, "{loss:?}: counted once");
    });
}

#[test]
fn generate_mipmap_after_a_refused_submit_is_out_of_memory() {
    generate_after(Loss::Refused);
}

#[test]
fn generate_mipmap_after_a_failed_wait_is_out_of_memory() {
    generate_after(Loss::Hang);
    generate_after(Loss::Reset);
}

/// The control: nothing lost, and the CPU filters every level after level 0.
#[test]
fn generate_mipmap_of_a_completed_clear_filters_the_chain() {
    on_gc7000(|| {
        let tex = texture_the_gpu_refuses();
        let (before, lost, (made, refused)) = (stored(tex), gpu_work_lost(), chains());
        assert_eq!(generate(), GL_NO_ERROR);
        assert_eq!(chains(), (made, refused + 1), "the GPU made no chain");
        assert!(with_platform(|p| p.fence == 2 && p.done == p.fence), "the second clear was submitted and waited for");
        assert!(stored(tex) != before, "the levels follow level 0");
        assert_eq!(gpu_work_lost(), lost);
    });
}

/* ---- a chain the GPU gives up part of the way ------------------------------- */

/// glGenerateMipmap of `tex`, whose chain the GPU starts and gives up. A loss
/// met on the way: GL_OUT_OF_MEMORY, no level written, one loss counted.
fn generate_gives_up(tex: GLuint, loss: Loss) {
    let (before, lost, (made, refused)) = (stored(tex), gpu_work_lost(), chains());
    with_platform(|p| p.loss = loss);
    let e = generate();
    assert_eq!(chains(), (made, refused + 1), "{loss:?}: the GPU made no chain");
    assert!(stored(tex) == before, "{loss:?}: a level was filtered from a level 0 never drawn");
    assert_eq!(e, GL_OUT_OF_MEMORY, "{loss:?}");
    assert_eq!(gpu_work_lost().wrapping_sub(lost), 1, "{loss:?}: counted once");
}

/// The submit before the chain, which holds level 0's render, is refused, and
/// so is the chain's own. The waits after them find nothing wrong.
#[test]
fn a_render_lost_by_the_submit_before_a_refused_chain_is_out_of_memory() {
    on_gc7000(|| {
        let (tex, _) = texture_with_an_unsubmitted_clear();
        generate_gives_up(tex, Loss::Refused);
    });
}

/// Level 0's render is submitted, the chain's kick is refused, and the wait
/// for every kick then finds the render thrown away by a reset.
#[test]
fn a_render_lost_by_the_wait_after_a_refused_chain_kick_is_out_of_memory() {
    on_gc7000(|| {
        let (tex, _) = texture_with_an_unsubmitted_clear();
        generate_gives_up(tex, Loss::RefusedAfterAndReset(1));
    });
}

/// Every stream slot holds a kick in flight, level 0's render in the newest:
/// the chain's first draw waits for a slot, the wait fails and the draw is
/// refused. The wait for every kick after it meets the same loss again.
#[test]
fn a_render_lost_under_a_refused_level_is_out_of_memory() {
    for loss in [Loss::Reset, Loss::Hang] {
        on_gc7000(|| {
            let (tex, fb) = texture_with_an_unsubmitted_clear();
            record_the_clear();
            // SAFETY: plain GL calls.
            unsafe {
                let mut other = 0;
                glGetIntegerv(GL_FRAMEBUFFER_BINDING, &mut other);
                for _ in 0..8 {
                    glClear(GL_COLOR_BUFFER_BIT);
                    glFlush();
                }
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glClear(GL_COLOR_BUFFER_BIT);
                /* recorded, as in `record_the_clear` */
                glBindFramebuffer(GL_FRAMEBUFFER, other as GLuint);
                glClear(GL_COLOR_BUFFER_BIT);
                glBindTexture(GL_TEXTURE_2D, tex);
            }
            assert_eq!(err(), GL_NO_ERROR);
            generate_gives_up(tex, loss);
        });
    }
}

/// The control: the chain's kick alone is refused. Level 0's render is
/// complete, nothing is lost, and the CPU filters the levels from it.
#[test]
fn a_refused_chain_kick_alone_loses_nothing() {
    on_gc7000(|| {
        let (tex, _) = texture_with_an_unsubmitted_clear();
        let (before, lost, (made, refused)) = (stored(tex), gpu_work_lost(), chains());
        with_platform(|p| p.loss = Loss::RefusedAfter(1));
        assert_eq!(generate(), GL_NO_ERROR);
        assert_eq!(chains(), (made, refused + 1), "the GPU made no chain");
        assert_eq!(with_platform(|p| p.failed), 1, "the chain's submit");
        assert!(stored(tex) != before, "the levels follow level 0");
        assert_eq!(gpu_work_lost(), lost);
    });
}
