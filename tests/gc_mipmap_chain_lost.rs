// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (Vivante), issue #24: a mipmap chain that the GPU was to draw and
//! that was lost is reported to the next CPU reader of its levels.
//!
//! glGenerateMipmap of an RGBA8 texture is one kick that nobody waits for. A
//! second glGenerateMipmap with GL_TEXTURE_BASE_LEVEL 1 filters on the CPU,
//! from level 1, which only that kick writes. The stand-in OSAL runs no stream
//! and loses the kick in one of two ways:
//!
//! - `Hang`: every wait for it fails and its fence never completes;
//! - `Reset`: the wait fails once, and the driver's reset marks the fence as
//!   done (driver/src/vivante/gc_render.c `gc_render_recover`).
//!
//! Either way the second call must raise GL_OUT_OF_MEMORY, write no level and
//! leave the loss in `backend::gpu_work_lost`. The same call with nothing lost
//! filters level 1 into level 2 (the control). Two more paths follow: a
//! compressed image that would reuse the storage of a lost chain gets storage
//! of its own, and the back end leaves a chain the GPU does not draw to the GL
//! core without a wait, so it takes no loss from a later reader.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_mipmap_chain_lost
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::sync::Mutex;
use yakogl::backend::{gpu_work_lost, owned_layout, GlesTextureBind, GLES_TEXFMT_L8, GLES_TEXTYPE_CUBE};
use yakogl::gl::consts::*;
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
    Hang,
    Reset,
}

#[derive(Default)]
struct Platform {
    bump: u64,
    fence: i64,
    /// The newest fence that reads as complete.
    done: i64,
    /// What becomes of the kicks not complete yet.
    loss: Loss,
    /// Waits that failed.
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
        p.fence += 1;
        p.fence
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| match p.loss {
        Loss::None => {
            p.done = p.done.max(fence);
            0
        }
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

/* ---- GL helpers ---------------------------------------------------------- */

const SIDE: GLsizei = 16;
const LEVELS: usize = 5;

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn gpu_chains() -> u32 {
    let mut made = 0;
    // SAFETY: one writable counter, one null.
    unsafe { gc_backend_mip_chains(&mut made, core::ptr::null_mut()) };
    made
}

/// What the texture stores: its GPU address and every byte of it.
fn stored(tex: GLuint) -> (u64, Vec<u8>) {
    let c = yakogl::gl::context::current().expect("the context");
    let m = &c.objs_ref().textures[tex as usize].mem;
    // SAFETY: the storage's CPU view; nothing writes it during the copy.
    (m.gpu, unsafe { core::slice::from_raw_parts(m.cpu as *const u8, m.size) }.to_vec())
}

/// A bound 16x16 RGBA8 texture with a colour of its own in every level,
/// whose chain is then asked of the GPU: one kick, not waited for.
/// The stand-in draws nothing, so levels 1.. keep their colours.
fn texture_with_a_gpu_chain() -> GLuint {
    let mut tex = 0;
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
        let made = gpu_chains();
        glGenerateMipmap(GL_TEXTURE_2D);
        assert_eq!(gpu_chains(), made + 1, "the GPU was asked for the chain");
    }
    assert_eq!(err(), GL_NO_ERROR);
    with_platform(|p| assert!(p.done < p.fence, "the chain's kick is in flight"));
    tex
}

/// glGenerateMipmap from level 1: the CPU's filter.
fn generate_from_level_1() -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, 1);
        assert_eq!(err(), GL_NO_ERROR);
        glGenerateMipmap(GL_TEXTURE_2D);
    }
    err()
}

/* ---- the cases ------------------------------------------------------------ */

fn second_chain_after(loss: Loss) {
    on_gc7000(|| {
        let tex = texture_with_a_gpu_chain();
        let before = stored(tex);
        let lost = gpu_work_lost();
        with_platform(|p| p.loss = loss);
        let e = generate_from_level_1();
        assert!(stored(tex) == before, "{loss:?}: a level was written from a chain that was never drawn");
        assert_eq!(e, GL_OUT_OF_MEMORY, "{loss:?}");
        assert_eq!(with_platform(|p| p.failed), 1, "{loss:?}: one wait met the loss");
        assert_eq!(gpu_work_lost().wrapping_sub(lost), 1, "{loss:?}: counted once");
    });
}

#[test]
fn a_chain_whose_kick_never_completes_is_not_filtered() {
    second_chain_after(Loss::Hang);
}

#[test]
fn a_chain_a_reset_threw_away_is_not_filtered() {
    second_chain_after(Loss::Reset);
}

/// The control: the same calls with nothing lost write levels 2.. from level 1.
#[test]
fn a_chain_that_completed_is_filtered() {
    on_gc7000(|| {
        let tex = texture_with_a_gpu_chain();
        let (before, lost) = (stored(tex), gpu_work_lost());
        assert_eq!(generate_from_level_1(), GL_NO_ERROR);
        assert!(stored(tex) != before, "levels 2.. follow level 1");
        assert_eq!(gpu_work_lost(), lost);
    });
}

/// While the chain's kick hangs the levels stay the GPU's: a second CPU
/// write is refused as the first was. Once the kick completes, it is done.
#[test]
fn a_hanging_chain_is_asked_for_again() {
    on_gc7000(|| {
        let tex = texture_with_a_gpu_chain();
        let before = stored(tex);
        with_platform(|p| p.loss = Loss::Hang);
        let upload = || {
            let px = [9u8; 4];
            // SAFETY: one RGBA8 texel.
            unsafe { glTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr().cast()) };
            err()
        };
        for _ in 0..2 {
            assert_eq!(upload(), GL_OUT_OF_MEMORY);
            assert!(stored(tex) == before, "a level the GPU may still write was written");
        }
        with_platform(|p| p.loss = Loss::None);
        assert_eq!(upload(), GL_NO_ERROR);
        assert!(stored(tex) != before);
    });
}

/// A compressed level 0 that fits the storage reuses it, unless the chain's
/// kick was lost and may still write there.
#[test]
fn a_compressed_image_does_not_reuse_the_storage_of_a_lost_chain() {
    for loss in [Loss::None, Loss::Hang] {
        on_gc7000(|| {
            let tex = texture_with_a_gpu_chain();
            let before = stored(tex);
            with_platform(|p| p.loss = loss);
            let blocks = [0x5au8; 8 * 16];
            // SAFETY: 4x4 ETC2 blocks of 8 bytes.
            unsafe {
                glCompressedTexImage2D(
                    GL_TEXTURE_2D,
                    0,
                    GL_COMPRESSED_RGB8_ETC2,
                    SIDE,
                    SIDE,
                    0,
                    blocks.len() as GLsizei,
                    blocks.as_ptr().cast(),
                )
            };
            assert_eq!(err(), GL_NO_ERROR, "{loss:?}");
            let now = stored(tex);
            assert_eq!(now.0 == before.0, loss == Loss::None, "{loss:?}: kept storage only when nothing was lost");
            assert!(now.1.windows(blocks.len()).any(|w| w == blocks), "{loss:?}: the blocks are stored");
        });
    }
}

/// A narrow tiled cube, whose chain the GPU does not draw: the back end answers
/// 0 (the GL core filters it), writes nothing and waits for nothing, so the
/// loss of another texture's chain is still there for its own reader.
#[test]
fn a_chain_the_gpu_does_not_draw_is_refused_without_a_wait() {
    for loss in [Loss::Hang, Loss::Reset] {
        on_gc7000(|| {
            let l = owned_layout(GLES_TEXTYPE_CUBE, GLES_TEXFMT_L8, 8, 8, 6, 4).expect("a tiled cube");
            let mut mem = OsalGpuMem::ZERO;
            // SAFETY: a writable descriptor.
            assert_eq!(unsafe { p_gpu_alloc(0x1000_0000, l.bytes as usize, 0, &mut mem) }, 0);
            // SAFETY: the block just allocated.
            let bytes = || unsafe { core::slice::from_raw_parts(mem.cpu as *const u8, mem.size) }.to_vec();
            // SAFETY: as above.
            unsafe { core::ptr::write_bytes(mem.cpu as *mut u8, 0x77, 64) };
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
            /* another texture's chain is the kick in flight */
            texture_with_a_gpu_chain();
            let (before, lost) = (bytes(), gpu_work_lost());
            with_platform(|p| p.loss = loss);
            // SAFETY: a live binding.
            assert_eq!(unsafe { gc_generate_mipmap(&b, 4) }, 0, "{loss:?}");
            assert!(bytes() == before, "{loss:?}: a level was written");
            assert_eq!(with_platform(|p| p.failed), 0, "{loss:?}: a wait was made");
            assert_eq!(gpu_work_lost(), lost, "{loss:?}");
            assert_eq!(generate_from_level_1(), GL_OUT_OF_MEMORY, "{loss:?}: the other texture's reader");
            assert_eq!(gpu_work_lost().wrapping_sub(lost), 1, "{loss:?}: counted once");
        });
    }
}
