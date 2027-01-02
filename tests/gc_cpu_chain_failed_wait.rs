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
//! Two callers are checked, each with a control that loses nothing.
//!
//! - The back end's filter, asked through its hook for a tiled L8 cube, whose
//!   chain the GPU does not draw: it answers 0, writes no level and counts the
//!   loss once in `backend::gpu_work_lost`.
//! - glGenerateMipmap of an owned RGBA8 texture whose chain the GPU refuses
//!   (its address is off its layout's alignment): GL_OUT_OF_MEMORY, no level
//!   written, the loss counted once. Here the back end's filter turns the
//!   binding down before it waits (the binding's `bytes` is level 0's alone),
//!   and the GL core's own wait before its filter meets the loss.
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
        if p.loss == Loss::Refused {
            p.failed += 1;
            return -5;
        }
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| match p.loss {
        Loss::Hang => {
            p.failed += 1;
            -110
        }
        Loss::Reset => {
            /* every kick submitted so far is thrown away and reads as done */
            (p.done, p.loss) = (p.fence, Loss::None);
            p.failed += 1;
            -125
        }
        Loss::None | Loss::Refused => {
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
/// glClear of its level 0 not submitted yet.
fn texture_with_an_unsubmitted_clear() -> GLuint {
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
    tex
}

/* ---- the back end's filter ------------------------------------------------ */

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
        if loss == Loss::None {
            assert_eq!(answer, 1, "the control");
            assert!(bytes() != before, "the levels follow level 0");
            assert_eq!(gpu_work_lost(), lost);
            return;
        }
        assert_eq!(with_platform(|p| p.failed), 1, "{loss:?}: the filter's finish met the loss");
        assert_eq!(answer, 0, "{loss:?}");
        assert!(bytes() == before, "{loss:?}: a level was written");
        assert_eq!(gpu_work_lost().wrapping_sub(lost), 1, "{loss:?}: counted once");
    });
}

#[test]
fn the_back_end_s_filter_stops_after_a_refused_submit() {
    hook_after(Loss::Refused);
}

#[test]
fn the_back_end_s_filter_stops_after_a_failed_wait() {
    hook_after(Loss::Hang);
    hook_after(Loss::Reset);
}

#[test]
fn the_back_end_s_filter_runs_when_nothing_is_lost() {
    hook_after(Loss::None);
}

/* ---- glGenerateMipmap ------------------------------------------------------ */

/// [`texture_with_an_unsubmitted_clear`], its address then moved off what the
/// pixel engine renders a level from: the GPU refuses the chain.
fn texture_the_gpu_refuses() -> GLuint {
    let tex = texture_with_an_unsubmitted_clear();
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
