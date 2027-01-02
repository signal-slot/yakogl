// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; host only, not measured on a board): a texture that is
//! laid out again needs the C heap for a few rows only, never for a level
//! (issue #24). gl_test 216 and 250 failed on the Armadillo-X2 because the
//! first glGenerateMipmap of an 800x600 RGBA8 texture asked a 524,288-byte
//! heap for all 1,920,000 bytes of level 0, which nothing had written yet.
//!
//! - With every request of 16 KiB or more refused (levels 0 to 3 are larger,
//!   the copy buffer is 12,800 bytes), three glGenerateMipmap calls give no
//!   error and written level-0 texels are kept, for storage the back end
//!   owns (tiled) and for the GL core's linear chain.
//! - Texels nothing wrote are not copied: no copy buffer is asked for.
//! - A refused copy buffer, and refused GPU memory, give GL_OUT_OF_MEMORY and
//!   leave the texture as it was. A 3D texture's old storage used to go
//!   before the new one was there, and every level with it.
//!
//! The C heap is the platform's, so this binary defines `malloc` itself
//! (glibc: `__libc_malloc` does the work).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_relayout_bounce
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    not(feature = "report-es2"),
    target_os = "linux",
    target_env = "gnu"
))]

use core::cell::Cell;
use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{read_texels, GlesTextureBind, TexelRect, YakoglBackend, GLES_TEXTYPE_2D, GLES_TEXTYPE_3D};
use yakogl::gl::{consts::*, context::GlTexture, state::glGetError, texture::*, types::*};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::owned;

/* ---- the C heap: refuse some requests ------------------------------------- */

/// The header `yakogl::util::malloc` puts before the caller's bytes.
const HEAP_HEADER: usize = 16;

/// A heap too small for a level: requests from here up are refused.
const SMALL_HEAP: usize = 16 * 1024;

/// The copy buffer of an RGBA8 level `w` texels wide: four rows.
const fn copy_buffer(w: u32) -> usize {
    w as usize * 4 * 4
}

thread_local! {
    /// The sizes this thread's requests are refused at: from, up to (not
    /// included). Empty: none.
    static REFUSE: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
    static REFUSED: Cell<u32> = const { Cell::new(0) };
}

extern "C" {
    fn __libc_malloc(size: usize) -> *mut c_void;
}

/// The process's `malloc`: the C library's, but for the refused sizes.
///
/// # Safety
/// As the C library's `malloc`.
#[no_mangle]
pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
    if REFUSE.try_with(Cell::get).is_ok_and(|(from, to)| (from..to).contains(&size)) {
        REFUSED.with(|n| n.set(n.get() + 1));
        return core::ptr::null_mut();
    }
    // SAFETY: a plain call of the C library's allocator.
    unsafe { __libc_malloc(size) }
}

/// Run `f` with the heap refusing requests of `from..to` bytes; how many it
/// refused.
fn refusing(from: usize, to: usize, f: impl FnOnce()) -> u32 {
    REFUSED.with(|n| n.set(0));
    REFUSE.with(|r| r.set((from, to)));
    f();
    REFUSE.with(|r| r.set((0, 0)));
    REFUSED.with(Cell::get)
}

/// [`refusing`] the copy buffer of a `w` texels wide level alone.
fn refusing_the_copy_buffer(w: u32, f: impl FnOnce()) -> u32 {
    let bytes = copy_buffer(w) + HEAP_HEADER;
    refusing(bytes, bytes + 1, f)
}

/* ---- the stand-in OSAL: host memory, and streams that do nothing ---------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: u64,
    fence: i64,
    /// Refuse every allocation.
    full: bool,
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
        if p.full {
            return -12;
        }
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

/// Who lays the texture out: the back end, in tiles, or the GL core, in rows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Storage {
    Owned,
    Linear,
}

/// The Vivante table under another name: the back end owns no layout then
/// (`vivante_table_installed`), and every texture is the GL core's linear
/// chain.
static LINEAR_TABLE: YakoglBackend =
    YakoglBackend { name: c"vivante, linear textures".as_ptr(), ..yakogl::vivante::backend::yakogl_backend_vivante };

/// A fresh back end and context per case.
fn on_gc7000(storage: Storage, case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    with_platform(|p| p.full = false);
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = match storage {
            Storage::Owned => &yakogl::vivante::backend::yakogl_backend_vivante,
            Storage::Linear => &LINEAR_TABLE,
        };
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

/* ---- the texture ---------------------------------------------------------- */

const W: u32 = 800;
const H: u32 = 600;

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

/// glTexImage2D of RGBA8 `pixels`, or of none.
fn image_2d(level: GLint, w: u32, h: u32, pixels: Option<&[u8]>) {
    assert!(pixels.is_none_or(|p| p.len() == (w * h * 4) as usize));
    let (w, h, p) = (w as GLsizei, h as GLsizei, pixels.map_or(core::ptr::null(), |p| p.as_ptr().cast()));
    // SAFETY: `pixels` holds the w x h image, or is null.
    unsafe { glTexImage2D(GL_TEXTURE_2D, level, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, p) };
}

fn image_3d(level: GLint, (w, h, d): (u32, u32, u32), pixels: &[u8]) {
    assert_eq!(pixels.len(), (w * h * d * 4) as usize);
    let (w, h, d, p) = (w as GLsizei, h as GLsizei, d as GLsizei, pixels.as_ptr().cast());
    let ifmt = GL_RGBA as GLint;
    // SAFETY: `pixels` holds the w x h x d image.
    unsafe { glTexImage3D(GL_TEXTURE_3D, level, ifmt, w, h, d, 0, GL_RGBA, GL_UNSIGNED_BYTE, p) };
}

fn generate_mipmap() {
    // SAFETY: a plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
}

fn texture(name: GLuint) -> &'static GlTexture {
    &yakogl::gl::context::current().expect("the context").objs_ref().textures[name as usize]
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
    level_faces: Vec<u8>,
    pe_order: bool,
}

fn record(name: GLuint) -> Record {
    let t = texture(name);
    Record {
        size: (t.width, t.height, t.layers),
        gpu: t.mem.gpu,
        level_off: t.level_off.to_vec(),
        chain_levels: t.chain_levels,
        levels: (t.levels, t.levels_written),
        level_defined: t.level_defined,
        level_bad: t.level_bad,
        level_faces: t.level_faces.to_vec(),
        pe_order: t.pe_order,
    }
}

/// Level `level` of 2D or 3D texture `name`, every slice of it, as rows.
fn level_texels(storage: Storage, name: GLuint, level: u8) -> Vec<u8> {
    let t = texture(name);
    let three_d = t.target == GL_TEXTURE_3D;
    let (w, h) = ((t.width >> level).max(1), (t.height >> level).max(1));
    let slices = if three_d { (u32::from(t.layers) >> level).max(1) } else { 1 };
    let row = (w * 4) as usize;
    let mut out = vec![0u8; row * (h * slices) as usize];
    if storage == Storage::Linear {
        let pitch = t.level_pitch_at(u32::from(level)) as usize * 4;
        for (y, line) in out.chunks_exact_mut(row).enumerate() {
            let at = t.level_off[level as usize] as usize + y * pitch;
            assert!(at + row <= t.mem.size, "the row lies in the storage");
            // SAFETY: inside the allocation, checked above.
            unsafe { core::ptr::copy_nonoverlapping((t.mem.cpu as *const u8).add(at), line.as_mut_ptr(), row) };
        }
        return out;
    }
    let type_ = if three_d { GLES_TEXTYPE_3D } else { GLES_TEXTYPE_2D };
    let layout = owned::layout_of(type_, t.texfmt, t.width, t.height, u32::from(t.layers), t.chain_levels)
        .expect("an owned class");
    let bind = GlesTextureBind {
        type_,
        layers: t.layers,
        mip_levels: t.chain_levels,
        bytes: layout.bytes,
        ..yakogl::gl::draw::texture_bind_2d(t)
    };
    assert_eq!(bind.owned, 1, "the back end owns the storage");
    for (layer, slice) in out.chunks_exact_mut(row * h as usize).enumerate() {
        let r = TexelRect { level, layer: layer as u32, x: 0, y: 0, w, h, ..Default::default() };
        // SAFETY: `slice` holds the level's rows; the binding's CPU view is the storage.
        assert!(unsafe { read_texels(&bind, &r, slice.as_mut_ptr(), w * 4) });
    }
    out
}

/// A case on both kinds of storage; it is told which.
fn on_both(case: impl Fn(Storage)) {
    for storage in [Storage::Owned, Storage::Linear] {
        on_gc7000(storage, || case(storage));
    }
}

/// An 800x600 texture of level 0 alone, in the storage the case asks for.
fn base_image(storage: Storage, pixels: Option<&[u8]>) -> GLuint {
    let name = new_texture(GL_TEXTURE_2D);
    image_2d(0, W, H, pixels);
    assert_eq!(error(), GL_NO_ERROR, "the setup");
    let t = texture(name);
    assert_eq!(t.chain_levels, 1, "no chain until it is asked for");
    let bind = yakogl::gl::draw::texture_bind_2d(t);
    assert_eq!(bind.owned != 0, storage == Storage::Owned, "{storage:?}");
    name
}

/* ---- the cases ------------------------------------------------------------ */

/// gl_test 216 and 250's first calls: no texel is written yet.
#[test]
fn an_unwritten_texture_gets_its_chain_from_a_small_heap() {
    on_both(|storage| {
        let name = base_image(storage, None);
        /* nothing is copied, so the copy buffer is not asked for either */
        assert_eq!(refusing_the_copy_buffer(W, generate_mipmap), 0, "{storage:?}: no copy");
        assert_eq!((error(), texture(name).chain_levels), (GL_NO_ERROR, 10), "{storage:?}");
        assert!(level_texels(storage, name, 0).iter().all(|&b| b == 0), "{storage:?}: cleared texels");

        let name = base_image(storage, None);
        refusing(SMALL_HEAP, usize::MAX, || {
            for call in 0..3 {
                generate_mipmap();
                assert_eq!(error(), GL_NO_ERROR, "{storage:?}, call {call}");
            }
        });
        assert_eq!((texture(name).chain_levels, texture(name).level_defined), (10, 0x3ff), "{storage:?}");
    });
}

#[test]
fn a_written_level_0_is_kept_from_a_small_heap() {
    let zero = texels(1, W * H);
    on_both(|storage| {
        let name = base_image(storage, Some(&zero));
        refusing(SMALL_HEAP, usize::MAX, || {
            for call in 0..3 {
                generate_mipmap();
                assert_eq!(error(), GL_NO_ERROR, "{storage:?}, call {call}");
            }
        });
        assert_eq!((texture(name).chain_levels, texture(name).level_defined), (10, 0x3ff), "{storage:?}");
        assert!(level_texels(storage, name, 0) == zero, "{storage:?}: level 0's texels");
    });
}

#[test]
fn a_refused_copy_buffer_or_gpu_memory_leaves_the_texture_as_it_was() {
    let zero = texels(2, W * H);
    on_both(|storage| {
        let name = base_image(storage, Some(&zero));
        let (before, allocations) = (record(name), live_allocations());
        let unchanged = |what: &str| {
            assert_eq!(error(), GL_OUT_OF_MEMORY, "{storage:?}, {what}");
            assert_eq!(record(name), before, "{storage:?}, {what}");
            assert!(level_texels(storage, name, 0) == zero, "{storage:?}, {what}: level 0's texels");
            assert_eq!(live_allocations(), allocations, "{storage:?}, {what}: nothing left behind");
        };
        assert_eq!(refusing_the_copy_buffer(W, generate_mipmap), 1);
        unchanged("the copy buffer refused");
        with_platform(|p| p.full = true);
        generate_mipmap();
        with_platform(|p| p.full = false);
        unchanged("GPU memory refused");
    });
}

/// A level uploaded before level 0 with no pixels: laid out again, its
/// record is kept and nothing is copied. One with pixels is copied.
#[test]
fn a_level_before_level_0_is_copied_only_when_it_was_written() {
    /* a power of two, whose implied chain has a place for level 1 */
    let (w, h) = (512, 256);
    let one = texels(3, w * h);
    on_both(|storage| {
        for pixels in [None, Some(&one[..])] {
            let name = new_texture(GL_TEXTURE_2D);
            image_2d(1, w, h, pixels);
            /* 1024x512 was implied; 1025x512 holds the same level 1 */
            let refused = refusing_the_copy_buffer(w, || image_2d(0, 2 * w + 1, 2 * h, None));
            assert_eq!(refused, u32::from(pixels.is_some()), "{storage:?}");
            if pixels.is_some() {
                assert_eq!(error(), GL_OUT_OF_MEMORY, "{storage:?}");
                image_2d(0, 2 * w + 1, 2 * h, None);
            }
            assert_eq!(error(), GL_NO_ERROR, "{storage:?}");
            assert_eq!(texture(name).level_defined, 0b11, "{storage:?}: level 1's record is kept");
            let got = level_texels(storage, name, 1);
            assert!(pixels.map_or(got.iter().all(|&b| b == 0), |p| got == p), "{storage:?}: level 1's texels");
        }
    });
}

/// 3D: levels 1 and 2 of an implied 22x14x6 chain, then a level 0 whose chain
/// holds both, level 2 alone, or neither. Without GPU memory for it every
/// level stays, kept or not.
#[test]
fn a_3d_relayout_without_gpu_memory_keeps_every_level() {
    let (one, two) = (texels(4, 11 * 7 * 3), texels(5, 5 * 3));
    on_both(|storage| {
        for (size, kept) in [((23, 14, 6), 0b110u16), ((20, 12, 4), 0b100), ((40, 40, 2), 0)] {
            let name = new_texture(GL_TEXTURE_3D);
            image_3d(1, (11, 7, 3), &one);
            image_3d(2, (5, 3, 1), &two);
            assert_eq!(error(), GL_NO_ERROR, "the setup");
            let (before, allocations) = (record(name), live_allocations());
            let zero = texels(6, size.0 * size.1 * size.2);
            with_platform(|p| p.full = true);
            image_3d(0, size, &zero);
            with_platform(|p| p.full = false);
            assert_eq!(error(), GL_OUT_OF_MEMORY, "{storage:?}, {size:?}");
            assert_eq!(record(name), before, "{storage:?}, {size:?}");
            assert_eq!(level_texels(storage, name, 1), one, "{storage:?}, {size:?}: level 1");
            assert_eq!(level_texels(storage, name, 2), two, "{storage:?}, {size:?}: level 2");
            assert_eq!(live_allocations(), allocations, "{storage:?}, {size:?}");

            image_3d(0, size, &zero);
            assert_eq!(error(), GL_NO_ERROR, "{storage:?}, {size:?}: the same call with memory");
            assert_eq!(texture(name).level_defined, kept | 1, "{storage:?}, {size:?}");
            assert_eq!(level_texels(storage, name, 0), zero, "{storage:?}, {size:?}: level 0");
            for (l, want) in [(1, &one), (2, &two)] {
                if kept >> l & 1 != 0 {
                    assert_eq!(&level_texels(storage, name, l), want, "{storage:?}, {size:?}: level {l}");
                }
            }
            assert_eq!(live_allocations(), allocations, "{storage:?}, {size:?}: the old storage went");
        }
    });
}
