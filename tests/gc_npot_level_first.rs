// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; host only, not measured on a board): a level of a
//! non-power-of-two texture uploaded before level 0 is kept (issue #24).
//! OpenGL ES 3.0 lets the levels come in any order (3.8.3). The GL core laid
//! out the level 0 that such a level implies (13x11 doubled is 26x22) with
//! one level, so the level had no place: its texels were dropped and it was
//! marked bad, and the texture stayed incomplete without an error.
//!
//! - Level 1 at 13x11 then level 0 at 26x22, 27x23 or a mix (13 is half of
//!   both), the remaining levels after them: complete, every level's texels
//!   read back. Nothing larger than a few rows is asked of the C heap.
//! - The same chains uploaded from the smallest level up, each level
//!   implying another level 0, in 2D and as a cube map.
//! - A level 1 that does not fit the later level 0, in size or in internal
//!   format: no error, and the texture is incomplete.
//!
//! Each case runs on storage the back end owns (tiled) and on the GL core's
//! linear chain.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_npot_level_first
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
use core::sync::atomic::Ordering;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{gles_texfmt_bit, read_texels, TexelRect, YakoglBackend};
use yakogl::backend::{GLES_TEXFMT_RGB10A2, TEST_HIDDEN_SAMPLED};
use yakogl::gl::{consts::*, context::GlTexture, draw::texture_bind_2d, state::glGetError, texture::*, types::*};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- the C heap: the largest request -------------------------------------- */

thread_local! {
    /// The largest request of this thread since it was last set to 0.
    static LARGEST: Cell<usize> = const { Cell::new(0) };
}

extern "C" {
    fn __libc_malloc(size: usize) -> *mut c_void;
}

/// The process's `malloc`: the C library's, noting the largest request.
///
/// # Safety
/// As the C library's `malloc`.
#[no_mangle]
pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
    let _ = LARGEST.try_with(|n| n.set(n.get().max(size)));
    // SAFETY: a plain call of the C library's allocator.
    unsafe { __libc_malloc(size) }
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
    TEST_HIDDEN_SAMPLED.store(0, Ordering::Relaxed);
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

/// RGBA8 texels that name their image (`seed`) and place.
fn texels(seed: u32, w: u32, h: u32) -> Vec<u8> {
    (0..w * h * 4).map(|i| (i.wrapping_mul(7).wrapping_add(seed * 53) % 251) as u8 + 1).collect()
}

/// A new texture, sampled with a mipmap filter: complete with its whole chain.
fn new_texture(target: GLenum) -> GLuint {
    let mut name = 0;
    // SAFETY: plain GL calls; one writable name.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
        glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    name
}

/// glTexImage2D of one image of GL_RGBA `internal`, which raises no error.
fn image(target: GLenum, level: u32, internal: GLenum, type_: GLenum, (w, h): (u32, u32), pixels: &[u8]) {
    let (l, wi, hi, p) = (level as GLint, w as GLsizei, h as GLsizei, pixels.as_ptr().cast());
    // SAFETY: `pixels` holds the w x h image.
    let e = unsafe {
        glTexImage2D(target, l, internal as GLint, wi, hi, 0, GL_RGBA, type_, p);
        glGetError()
    };
    assert_eq!(e, GL_NO_ERROR, "level {level} {w}x{h}");
}

/// [`image`] of the RGBA8 [`texels`] of `seed`.
fn rgba8(target: GLenum, level: u32, (w, h): (u32, u32), seed: u32) {
    image(target, level, GL_RGBA8, GL_UNSIGNED_BYTE, (w, h), &texels(seed, w, h));
}

fn texture(name: GLuint) -> &'static GlTexture {
    &yakogl::gl::context::current().expect("the context").objs_ref().textures[name as usize]
}

/// Would a draw sample the texture, and not (0, 0, 0, 1) for an incomplete one?
fn complete(name: GLuint) -> bool {
    texture_bind_2d(texture(name)).incomplete == 0
}

fn half(size: (u32, u32), level: u32) -> (u32, u32) {
    ((size.0 >> level).max(1), (size.1 >> level).max(1))
}

/// Level `level`, face `layer`, of RGBA8 texture `name`, as rows.
fn level_texels(storage: Storage, name: GLuint, level: u32, layer: u32) -> Vec<u8> {
    let t = texture(name);
    let (w, h) = half((t.width, t.height), level);
    let row = (w * 4) as usize;
    let mut out = vec![0u8; row * h as usize];
    if storage == Storage::Linear {
        let pitch = t.level_pitch_at(level) as usize * 4;
        for (y, line) in out.chunks_exact_mut(row).enumerate() {
            let at = t.level_off[level as usize] as usize + ((layer * h) as usize + y) * pitch;
            assert!(at + row <= t.mem.size, "the row lies in the storage");
            // SAFETY: inside the allocation, checked above.
            unsafe { core::ptr::copy_nonoverlapping((t.mem.cpu as *const u8).add(at), line.as_mut_ptr(), row) };
        }
        return out;
    }
    let mut bind = texture_bind_2d(t);
    assert_eq!(bind.owned, 1, "the back end owns the storage");
    bind.type_ = if t.target == GL_TEXTURE_CUBE_MAP {
        yakogl::backend::GLES_TEXTYPE_CUBE
    } else {
        yakogl::backend::GLES_TEXTYPE_2D
    };
    (bind.layers, bind.mip_levels, bind.bytes) = (t.layers, t.chain_levels, t.mem.size as u32);
    let r = TexelRect { level: level as u8, layer, x: 0, y: 0, w, h, ..Default::default() };
    // SAFETY: `out` holds the level's rows; the binding's CPU view is the storage.
    assert!(unsafe { read_texels(&bind, &r, out.as_mut_ptr(), w * 4) });
    out
}

/// A case on both kinds of storage; it is told which.
fn on_both(case: impl Fn(Storage)) {
    for storage in [Storage::Owned, Storage::Linear] {
        on_gc7000(storage, || case(storage));
    }
}

/// Upload the chain of a `size` level 0 in `order`, then check that the
/// texture is complete and holds every level's texels.
fn upload_and_check(storage: Storage, target: GLenum, size: (u32, u32), order: &[u32]) {
    let what = format!("{storage:?}, {size:?}, levels {order:?}");
    let faces = if target == GL_TEXTURE_CUBE_MAP { 6 } else { 1 };
    let first = if faces == 6 { GL_TEXTURE_CUBE_MAP_POSITIVE_X } else { target };
    let seed = |level: u32, face: u32| 1 + level * 6 + face;
    let name = new_texture(target);
    for (i, &level) in order.iter().enumerate() {
        assert!(!complete(name), "{what}: incomplete before upload {i}");
        for face in 0..faces {
            rgba8(first + face, level, half(size, level), seed(level, face));
        }
    }
    let t = texture(name);
    assert_eq!((t.width, t.height), size, "{what}");
    assert_eq!((t.level_defined, t.level_bad), ((1 << order.len()) - 1, 0), "{what}: every level, none bad");
    assert!(complete(name), "{what}: complete");
    for &level in order {
        let (w, h) = half(size, level);
        for face in 0..faces {
            let got = level_texels(storage, name, level, face);
            assert!(got == texels(seed(level, face), w, h), "{what}: level {level} face {face}");
        }
    }
}

/* ---- the cases ------------------------------------------------------------ */

#[test]
fn level_1_then_level_0_keeps_both() {
    on_both(|storage| {
        for size in [(26, 22), (27, 23), (27, 22), (26, 23)] {
            /* the two levels alone, which GL_TEXTURE_MAX_LEVEL 1 makes whole */
            let name = new_texture(GL_TEXTURE_2D);
            rgba8(GL_TEXTURE_2D, 1, (13, 11), 1);
            rgba8(GL_TEXTURE_2D, 0, size, 2);
            // SAFETY: a plain GL call.
            unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, 1) };
            assert!(complete(name), "{storage:?}, {size:?}");
            assert!(level_texels(storage, name, 0, 0) == texels(2, size.0, size.1), "{storage:?}, {size:?}: level 0");
            assert!(level_texels(storage, name, 1, 0) == texels(1, 13, 11), "{storage:?}, {size:?}: level 1");

            upload_and_check(storage, GL_TEXTURE_2D, size, &[1, 0, 2, 3, 4]);
        }
    });
}

#[test]
fn a_chain_from_the_smallest_level_up_is_kept() {
    on_both(|storage| {
        /* 31x17: 31, 15, 7, 3 and 1 wide, each level implies another level 0 */
        for size in [(26, 22), (27, 23), (31, 17)] {
            upload_and_check(storage, GL_TEXTURE_2D, size, &[4, 3, 2, 1, 0]);
            upload_and_check(storage, GL_TEXTURE_2D, size, &[3, 1, 4, 0, 2]);
        }
        /* 1 high from level 2 down */
        upload_and_check(storage, GL_TEXTURE_2D, (48, 5), &[5, 4, 3, 2, 1, 0]);
    });
}

#[test]
fn a_cube_from_the_smallest_level_up_is_kept() {
    on_both(|storage| {
        for side in [26, 27] {
            upload_and_check(storage, GL_TEXTURE_CUBE_MAP, (side, side), &[4, 3, 2, 1, 0]);
            upload_and_check(storage, GL_TEXTURE_CUBE_MAP, (side, side), &[1, 0, 2, 3, 4]);
        }
    });
}

/// The texels wait for level 0 in the texture's storage, not on the heap.
#[test]
fn no_level_is_copied_through_the_heap() {
    let (one, zero) = (texels(1, 201, 151), texels(2, 403, 303));
    on_both(|storage| {
        let name = new_texture(GL_TEXTURE_2D);
        LARGEST.with(|n| n.set(0));
        image(GL_TEXTURE_2D, 1, GL_RGBA8, GL_UNSIGNED_BYTE, (201, 151), &one);
        image(GL_TEXTURE_2D, 0, GL_RGBA8, GL_UNSIGNED_BYTE, (403, 303), &zero);
        let largest = LARGEST.with(Cell::get);
        assert!(largest < one.len() / 4, "{storage:?}: {largest} bytes asked of the heap");
        assert!(level_texels(storage, name, 1, 0) == one, "{storage:?}: level 1");
        assert!(level_texels(storage, name, 0, 0) == zero, "{storage:?}: level 0");
    });
}

#[test]
fn a_level_1_that_does_not_fit_level_0_leaves_the_texture_incomplete() {
    on_both(|storage| {
        for size in [(28, 22), (26, 24), (25, 22), (32, 32), (13, 11)] {
            let name = new_texture(GL_TEXTURE_2D);
            rgba8(GL_TEXTURE_2D, 1, (13, 11), 1);
            rgba8(GL_TEXTURE_2D, 0, size, 2);
            for level in 2..=u32::from(yakogl::gl::context::gl_mip_levels(size.0, size.1)) - 1 {
                rgba8(GL_TEXTURE_2D, level, half(size, level), 2 + level);
            }
            assert!(!complete(name), "{storage:?}, {size:?}");
            assert!(level_texels(storage, name, 0, 0) == texels(2, size.0, size.1), "{storage:?}, {size:?}: level 0");
            /* the right level 1 completes it */
            rgba8(GL_TEXTURE_2D, 1, half(size, 1), 9);
            assert!(complete(name), "{storage:?}, {size:?}: level 1 replaced");
        }
    });
}

/// GL_RGB10_A2 and GL_RGBA8 images are the same texels to a back end that does
/// not sample the first (not the GC7000UL: its class is hidden here).
#[test]
fn a_level_1_of_another_format_leaves_the_texture_incomplete() {
    on_both(|storage| {
        TEST_HIDDEN_SAMPLED.store(gles_texfmt_bit(GLES_TEXFMT_RGB10A2), Ordering::Relaxed);
        for size in [(26, 22), (27, 23)] {
            let name = new_texture(GL_TEXTURE_2D);
            let type_ = GL_UNSIGNED_INT_2_10_10_10_REV;
            image(GL_TEXTURE_2D, 1, GL_RGB10_A2, type_, (13, 11), &texels(1, 13, 11));
            let first = texture(name).texfmt;
            rgba8(GL_TEXTURE_2D, 0, size, 2);
            assert_eq!(texture(name).texfmt, first, "one class of texels, or this case tests nothing");
            // SAFETY: a plain GL call.
            unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, 1) };
            assert!(!complete(name), "{storage:?}, {size:?}");
        }
    });
}
