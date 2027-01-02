// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! The mipmaps one context of a share group generates are what the other one
//! reads through its framebuffer (ES 3.0.6 appendix D.3.3 rule 2): context A
//! has level 1 of a texture attached, context B uploads level 0, calls
//! glGenerateMipmap and glFinish, A binds the objects again and reads.
//!
//! The stand-in back end keeps every chain it is offered in an image of its
//! own (`YakoglBackend::generate_mipmap` answers 1, as the V3D's does) until
//! the GL core asks for it: a chain nobody asks back leaves the old level in
//! the storage that glReadPixels reads.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_mipmap_share_group
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-bifrost

#![cfg(all(feature = "host-test", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::{GlesDraw, GlesHeap, GlesTextureBind, YakoglBackend, GLES_SURF_RGBA8888};
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext, GROUP_NONE};
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/// Every byte of the texels before the change, and after it.
const OLD: u8 = 0x40;
const NEW: u8 = 0xa0;

/* ---- the platform ----------------------------------------------------------- */

/// The storages in use: (address, bytes).
static LIVE: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());
/// The chains the back end kept since the test began.
static KEPT: AtomicU32 = AtomicU32::new(0);

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe extern "C" fn o_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    /* on a page, as a back end that lays storage out itself asks */
    let words = vec![0u64; (size + 4096).div_ceil(8)];
    let base = Box::leak(words.into_boxed_slice()).as_mut_ptr() as usize;
    let cpu = base.next_multiple_of(4096) as *mut c_void;
    lock(&LIVE).push((cpu as u64, size));
    // SAFETY: `out` is the core's.
    unsafe { *out = OsalGpuMem { cpu, gpu: cpu as u64, phys: cpu as u64, size, impl_: cpu } };
    0
}
unsafe extern "C" fn o_gpu_free(m: *mut OsalGpuMem) -> i32 {
    // SAFETY: a live allocation of `o_gpu_alloc`, whose block is leaked.
    unsafe {
        core::ptr::write_bytes((*m).cpu as *mut u8, 0xee, (*m).size);
        lock(&LIVE).retain(|s| s.0 != (*m).gpu);
    }
    0
}
unsafe extern "C" fn o_cache(_cpu: *mut c_void, _n: usize) {}

const OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(o_gpu_alloc),
    gpu_free: Some(o_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(o_cache),
    cache_invd: Some(o_cache),
    submit: None,
    wait: None,
    completed: None,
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

unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_h: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_draw(_d: *const GlesDraw) -> i32 {
    0
}

/// The chain is made and kept in this back end: the storage is not written.
unsafe extern "C" fn b_generate_mipmap(_b: *const GlesTextureBind, _levels: u32) -> i32 {
    KEPT.fetch_add(1, Ordering::Relaxed);
    1
}
/// The kept chain goes into the storage: every byte past level 0 is [`NEW`],
/// what a filter makes of the level 0 these tests upload.
unsafe extern "C" fn b_return_mipmap_chain(b: *const GlesTextureBind, _levels: u32) {
    // SAFETY: the core's live binding, whose storage is `size` bytes.
    unsafe {
        let (base, pitch) = ((*b).base_gpu, (*b).stride_texels.max((*b).width));
        let level0 = (pitch * (*b).height * 4) as usize;
        let size = lock(&LIVE).iter().find(|s| s.0 == base).expect("a storage in use").1;
        core::ptr::write_bytes((base as *mut u8).add(level0), NEW, size - level0);
    }
}

static OPS: OsalOps = OSAL;
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-mipmap-share-group".as_ptr(),
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_ok),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_ok),
    finish: Some(b_ok),
    finish_previous: None,
    kick_id: None,
    kick_pending: None,
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: Some(b_generate_mipmap),
    return_mipmap_chain: Some(b_return_mipmap_chain),
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

/* ---- contexts --------------------------------------------------------------- */

/// A context, destroyed when the value goes.
struct Ctx(*mut GlContext);

impl Ctx {
    /// A new context in share group `group` (`GROUP_NONE`: its own), current.
    fn new(group: u8) -> Ctx {
        const SIDE: u32 = 16;
        let mut m = OsalGpuMem::ZERO;
        // SAFETY: a live descriptor of a surface of SIDE x SIDE RGBA8888
        // texels, never freed.
        let c = unsafe {
            assert_eq!(o_gpu_alloc(0, (SIDE * SIDE * 4) as usize, 0, &mut m), 0);
            context::gl_context_create_for_surface(&mut m, SIDE, SIDE, GLES_SURF_RGBA8888, 1, group)
        };
        assert!(!c.is_null(), "no context");
        Ctx(c)
    }

    fn current(&self) {
        // SAFETY: live until the drop.
        unsafe { context::gl_context_set_current(self.0) };
    }
}

impl Drop for Ctx {
    fn drop(&mut self) {
        // SAFETY: made by `new`, destroyed once.
        unsafe { context::gl_context_destroy(self.0) };
    }
}

/// Contexts A and B. The lock goes last, after the contexts.
struct Pair {
    a: Ctx,
    b: Ctx,
    _serial: MutexGuard<'static, ()>,
}

impl Pair {
    /// A and B share objects.
    fn new() -> Pair {
        // SAFETY: A is live.
        Pair::with_group_of_b(|a| unsafe { (*a.0).group })
    }

    /// B is made in the share group `group` says of A.
    fn with_group_of_b(group: impl FnOnce(&Ctx) -> u8) -> Pair {
        static SERIAL: Mutex<()> = Mutex::new(());
        let serial = lock(&SERIAL);
        // SAFETY: statics; the lock serialises the tests.
        unsafe {
            osal_set_ops(&OPS);
            yakogl::backend::g_backend = &BACKEND;
        }
        KEPT.store(0, Ordering::Relaxed);
        let a = Ctx::new(GROUP_NONE);
        let b = Ctx::new(group(&a));
        Pair { a, b, _serial: serial }
    }
}

/* ---- the calls -------------------------------------------------------------- */

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{what}");
}

/// Level `level` of the 8x8 texture bound is `byte` throughout.
fn upload(level: GLint, byte: u8) {
    let side = 8 >> level;
    let texels = [byte; 8 * 8 * 4];
    // SAFETY: the texels of at most 8x8 RGBA8.
    unsafe {
        glTexImage2D(
            GL_TEXTURE_2D,
            level,
            GL_RGBA as GLint,
            side,
            side,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            texels.as_ptr().cast(),
        )
    };
    no_error("an upload");
}

/// A new 8x8 texture whose four levels are [`OLD`].
fn texture() -> GLuint {
    let mut t = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
    }
    (0..4).for_each(|level| upload(level, OLD));
    t
}

/// A new framebuffer of the current context with level 1 of `t`, not bound.
fn framebuffer(t: GLuint) -> GLuint {
    let mut f = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenFramebuffers(1, &mut f);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 1);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    no_error("a framebuffer");
    f
}

/// Level 0 of `t` is [`NEW`] and the chain is made of it, completed.
fn regenerate(t: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t);
        upload(0, NEW);
        glGenerateMipmap(GL_TEXTURE_2D);
        glFinish();
    }
    no_error("glGenerateMipmap");
}

/// `t` and `f` are bound, and the 4x4 texels of `f` read.
fn read(t: GLuint, f: GLuint) -> [u8; 4 * 4 * 4] {
    let mut px = [0; 4 * 4 * 4];
    // SAFETY: room for 4x4 RGBA8 texels.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, t);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
        glReadPixels(0, 0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr().cast());
    }
    no_error("glReadPixels");
    px
}

/* ---- the tests -------------------------------------------------------------- */

/// The control: one context does it all.
#[test]
fn a_context_reads_the_level_it_generated() {
    let p = Pair::new();
    p.a.current();
    let t = texture();
    let f = framebuffer(t);
    assert_eq!(read(t, f), [OLD; 64], "before");
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
    regenerate(t);
    assert_eq!(read(t, f), [NEW; 64]);
}

/// B generates while A's framebuffer, not bound, has level 1.
#[test]
fn a_framebuffer_reads_the_level_another_context_generated() {
    let p = Pair::new();
    p.a.current();
    let t = texture();
    let f = framebuffer(t);
    assert_eq!(read(t, f), [OLD; 64], "before");
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
    p.b.current();
    regenerate(t);
    p.a.current();
    assert_eq!(read(t, f), [NEW; 64]);
}

/// The opposite order: the chain B generated is in the back end when A
/// attaches level 1.
#[test]
fn a_level_attached_after_another_context_generated_it_is_the_new_one() {
    let p = Pair::new();
    p.a.current();
    let t = texture();
    p.b.current();
    regenerate(t);
    assert_eq!(KEPT.load(Ordering::Relaxed), 1, "no level is attached: the back end keeps the chain");
    p.a.current();
    let f = framebuffer(t);
    assert_eq!(read(t, f), [NEW; 64]);
}

/// The framebuffers of another share group are not asked: the texture of the
/// same name there is another one.
#[test]
fn a_framebuffer_of_another_share_group_does_not_count() {
    let p = Pair::with_group_of_b(|_| GROUP_NONE);
    p.a.current();
    let theirs = texture();
    framebuffer(theirs);
    p.b.current();
    let t = texture();
    assert_eq!(t, theirs, "the same name in both groups");
    regenerate(t);
    assert_eq!(KEPT.load(Ordering::Relaxed), 1, "the back end keeps the chain");
}
