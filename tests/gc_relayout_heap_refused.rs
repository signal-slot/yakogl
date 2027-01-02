// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; host only, not measured on a board): a texture that is
//! laid out again copies the levels it keeps through a small buffer on the C
//! heap, four rows (a row of tiles) of the widest kept level. When the heap
//! refuses that buffer the call gives GL_OUT_OF_MEMORY and the texture stays
//! as it was: its shape, its storage, its record and every level's texels
//! (issue #24). It used to carry on with no level kept and no error.
//! gc_relayout_bounce.rs has the heap that refuses anything larger. The four
//! ways in are here:
//!
//! - a 2D level 1 uploaded before level 0, then a level 0 of another chain
//!   (`relayout_keeping_levels`);
//! - the same of a 3D texture (`relayout_3d_keeping_levels`), not in a
//!   `report-es2` build: 3D textures are ES 3.0, and that build refuses
//!   GL_TEXTURE_3D with GL_INVALID_ENUM;
//! - glTexImage2D(level 1) of a non-power-of-two texture, which grows its
//!   chain (`grow_npot_chain`);
//! - glGenerateMipmap of one, which grows it too.
//!
//! The stand-in OSAL gives the GPU memory. The C heap is the platform's, so
//! this binary defines `malloc` itself (glibc: `__libc_malloc` does the work)
//! and refuses the one request of the copy buffer's size.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_relayout_heap_refused
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    target_os = "linux",
    target_env = "gnu"
))]

use core::cell::Cell;
use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
#[cfg(not(feature = "report-es2"))] // only the 3D case uses it
use yakogl::backend::GLES_TEXTYPE_3D;
use yakogl::backend::{read_texels, GlesTextureBind, TexelRect, GLES_TEXTYPE_2D};
use yakogl::gl::{consts::*, state::glGetError, texture::*, types::*};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::owned;

/* ---- the C heap: refuse one request --------------------------------------- */

/// The header `yakogl::util::malloc` puts before the caller's bytes.
const HEAP_HEADER: usize = 16;

thread_local! {
    /// The size of the request to refuse on this thread; 0: none.
    static REFUSE: Cell<usize> = const { Cell::new(0) };
    static REFUSED: Cell<u32> = const { Cell::new(0) };
}

extern "C" {
    fn __libc_malloc(size: usize) -> *mut c_void;
}

/// The process's `malloc`: the C library's, but for the armed request.
///
/// # Safety
/// As the C library's `malloc`.
#[no_mangle]
pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
    if size != 0 && REFUSE.try_with(Cell::get) == Ok(size) {
        REFUSED.with(|n| n.set(n.get() + 1));
        return core::ptr::null_mut();
    }
    // SAFETY: a plain call of the C library's allocator.
    unsafe { __libc_malloc(size) }
}

/// The copy buffer of a kept RGBA8 level `w` texels wide: four rows.
const fn copy_buffer(w: usize) -> usize {
    w * 4 * 4
}

/// Run `f` with the heap refusing the request of a `bytes` buffer; the buffer
/// must have been asked for, once.
fn refusing(bytes: usize, f: impl FnOnce()) {
    REFUSED.with(|n| n.set(0));
    REFUSE.with(|r| r.set(bytes + HEAP_HEADER));
    f();
    REFUSE.with(|r| r.set(0));
    assert_eq!(REFUSED.with(Cell::get), 1, "the copy buffer of {bytes} bytes was asked for once");
}

/* ---- the stand-in OSAL: host memory, and streams that do nothing ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: u64,
    fence: i64,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer and the back end are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

fn live_allocations() -> usize {
    with_platform(|p| p.allocs.len())
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        /* addresses only count up, across heaps too */
        p.bump += (size as u64).div_ceil(4096) * 4096;
        let gpu = heap_base + p.bump;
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
    /* kept, not dropped: a late reader sees the old bytes, not another's */
    if let Some(old) = with_platform(|p| p.allocs.remove(&m.gpu)) {
        core::mem::forget(old);
    }
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_ptr: *mut c_void, _len: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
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

/// A fresh back end and context per case.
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
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- the texture as it is ------------------------------------------------- */

fn error() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn new_texture(target: GLenum) -> GLuint {
    let mut name = 0;
    // SAFETY: plain GL calls; one writable name.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
    }
    name
}

/// RGBA8 texels that name their image (`seed`) and place.
fn texels(seed: u32, n: u32) -> Vec<u8> {
    (0..n * 4).map(|i| (i.wrapping_mul(7).wrapping_add(seed * 53) % 251) as u8 + 1).collect()
}

fn image_2d(level: GLint, w: u32, h: u32, pixels: &[u8]) {
    assert_eq!(pixels.len(), (w * h * 4) as usize);
    let (w, h, p) = (w as GLsizei, h as GLsizei, pixels.as_ptr() as *const c_void);
    // SAFETY: `pixels` holds the w x h image.
    unsafe { glTexImage2D(GL_TEXTURE_2D, level, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, p) };
}

#[cfg(not(feature = "report-es2"))] // only the 3D case uses it
fn image_3d(level: GLint, (w, h, d): (u32, u32, u32), pixels: &[u8]) {
    assert_eq!(pixels.len(), (w * h * d * 4) as usize);
    let (w, h, d, p) = (w as GLsizei, h as GLsizei, d as GLsizei, pixels.as_ptr() as *const c_void);
    let ifmt = GL_RGBA as GLint;
    // SAFETY: `pixels` holds the w x h x d image.
    unsafe { glTexImage3D(GL_TEXTURE_3D, level, ifmt, w, h, d, 0, GL_RGBA, GL_UNSIGNED_BYTE, p) };
}

/// Everything the GL core records of the texture's shape, storage and levels.
#[derive(Debug, PartialEq)]
struct Record {
    size: (u32, u32, u16),
    gpu: u64,
    level_off: Vec<u32>,
    chain_levels: u8,
    levels: (u8, u8),
    level_defined: u16,
    level_bad: u16,
}

fn record(name: GLuint) -> Record {
    let c = yakogl::gl::context::current().expect("the context");
    let t = &c.objs_ref().textures[name as usize];
    Record {
        size: (t.width, t.height, t.layers),
        gpu: t.mem.gpu,
        level_off: t.level_off.to_vec(),
        chain_levels: t.chain_levels,
        levels: (t.levels, t.levels_written),
        level_defined: t.level_defined,
        level_bad: t.level_bad,
    }
}

/// Level `level` of texture `name` (a 2D one, or 3D), every slice of it,
/// untiled through the back end.
fn level_texels(name: GLuint, type_: u8, level: u8) -> Vec<u8> {
    let c = yakogl::gl::context::current().expect("the context");
    let t = &c.objs_ref().textures[name as usize];
    let layers = u32::from(t.layers);
    let layout = owned::layout_of(type_, t.texfmt, t.width, t.height, layers, t.chain_levels).expect("an owned class");
    let bind = GlesTextureBind {
        type_,
        layers: t.layers,
        mip_levels: t.chain_levels,
        bytes: layout.bytes,
        ..yakogl::gl::draw::texture_bind_2d(t)
    };
    assert_eq!(bind.owned, 1, "the back end owns the storage");
    let lv = &layout.level[level as usize];
    let mut out = Vec::new();
    for layer in 0..lv.layers {
        let mut one = vec![0u8; (lv.width * lv.height * 4) as usize];
        let r = TexelRect { level, layer, x: 0, y: 0, w: lv.width, h: lv.height, ..Default::default() };
        // SAFETY: `one` holds the level's rows; the binding's CPU view is the storage.
        unsafe { read_texels(&bind, &r, one.as_mut_ptr(), lv.width * 4) };
        out.extend(one);
    }
    out
}

/// `call` with the copy buffer of `bytes` refused: GL_OUT_OF_MEMORY, the
/// record and level `kept` (holding `want`) as before, and no GPU memory
/// left behind.
fn refused(name: GLuint, type_: u8, bytes: usize, kept: u8, want: &[u8], call: impl FnOnce()) {
    assert_eq!(error(), GL_NO_ERROR, "the setup");
    assert_eq!(level_texels(name, type_, kept), want, "level {kept} before");
    let (before, allocations) = (record(name), live_allocations());
    refusing(bytes, call);
    assert_eq!(error(), GL_OUT_OF_MEMORY);
    assert_eq!(record(name), before, "the texture is as it was");
    assert_eq!(level_texels(name, type_, kept), want, "level {kept} is intact");
    assert_eq!(live_allocations(), allocations, "the new storage was freed or never made");
}

/// The call went through: no error, and level `kept` still holds `want`.
fn carried(name: GLuint, type_: u8, kept: u8, want: &[u8]) {
    assert_eq!(error(), GL_NO_ERROR, "the same call with the heap back");
    assert_eq!(level_texels(name, type_, kept), want, "level {kept} was kept");
}

/* ---- the cases ------------------------------------------------------------ */

#[test]
fn a_2d_relayout() {
    on_gc7000(|| {
        let name = new_texture(GL_TEXTURE_2D);
        /* 16x8 at level 1 is a 32x16 chain; a 33x17 level 0 is another that
         * holds it */
        let (one, zero) = (texels(1, 16 * 8), texels(2, 33 * 17));
        image_2d(1, 16, 8, &one);
        refused(name, GLES_TEXTYPE_2D, copy_buffer(16), 1, &one, || image_2d(0, 33, 17, &zero));
        image_2d(0, 33, 17, &zero);
        carried(name, GLES_TEXTYPE_2D, 1, &one);
        assert_eq!(level_texels(name, GLES_TEXTYPE_2D, 0), zero);
    });
}

/* GL_TEXTURE_3D and glTexImage3D are ES 3.0: a report-es2 build answers them
 * with GL_INVALID_ENUM, so the texture cannot be set up there */
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_3d_relayout() {
    on_gc7000(|| {
        let name = new_texture(GL_TEXTURE_3D);
        /* 11x7x3 at level 1 is a 22x14x6 chain; a 23x14x6 level 0 holds it */
        let (one, zero) = (texels(3, 11 * 7 * 3), texels(4, 23 * 14 * 6));
        image_3d(1, (11, 7, 3), &one);
        refused(name, GLES_TEXTYPE_3D, copy_buffer(11), 1, &one, || image_3d(0, (23, 14, 6), &zero));
        image_3d(0, (23, 14, 6), &zero);
        carried(name, GLES_TEXTYPE_3D, 1, &one);
        assert_eq!(level_texels(name, GLES_TEXTYPE_3D, 0), zero);
    });
}

#[test]
fn an_npot_upload_of_a_level_above_0() {
    on_gc7000(|| {
        let name = new_texture(GL_TEXTURE_2D);
        let (zero, one) = (texels(5, 13 * 9), texels(6, 6 * 4));
        image_2d(0, 13, 9, &zero);
        refused(name, GLES_TEXTYPE_2D, copy_buffer(13), 0, &zero, || image_2d(1, 6, 4, &one));
        image_2d(1, 6, 4, &one);
        carried(name, GLES_TEXTYPE_2D, 0, &zero);
        assert_eq!(level_texels(name, GLES_TEXTYPE_2D, 1), one);
    });
}

#[test]
fn an_npot_generate_mipmap() {
    on_gc7000(|| {
        let name = new_texture(GL_TEXTURE_2D);
        let zero = texels(7, 13 * 9);
        image_2d(0, 13, 9, &zero);
        // SAFETY: plain GL calls.
        let generate = || unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
        refused(name, GLES_TEXTYPE_2D, copy_buffer(13), 0, &zero, generate);
        generate();
        carried(name, GLES_TEXTYPE_2D, 0, &zero);
        assert_eq!(record(name).chain_levels, 4, "13x9 has its chain now");
    });
}
