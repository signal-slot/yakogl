// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; host only, not measured on a board): a level of a 2D
//! array uploaded before level 0 is kept (issue #24). OpenGL ES 3.0 lets the
//! levels come in any order (3.8.3); glTexImage3D compared such a level with
//! a level 0 that was not there and answered GL_INVALID_VALUE.
//!
//! - Level 1 then level 0, and whole chains in other orders, from the
//!   smallest level up among them, for power-of-two and other sizes: no
//!   error, complete, and every layer of every level has its texels.
//! - Level 1 with no pixels, filled by glTexSubImage3D before level 0 comes.
//! - A level 1 that does not fit the later level 0, in size, layers or
//!   internal format: no error, incomplete until the right one replaces it.
//! - A level that implies a level 0 larger than GL has, or has a zero side:
//!   no error, and it is held nowhere.
//!
//! Each case runs on storage the back end owns (tiled) and on the GL core's
//! linear chain.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_array_level_first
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

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{read_texels, TexelRect, YakoglBackend};
use yakogl::gl::{consts::*, context::GlTexture, draw::texture_bind_2d, state::glGetError, texture::*, types::*};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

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

const ARRAY: GLenum = GL_TEXTURE_2D_ARRAY;
const LAYERS: u32 = 3;
/// Level 0 sizes: powers of two, then others. Odd sides, and sides that
/// reach 1 before the last level, imply another level 0 at several levels.
const SIZES: [(u32, u32); 7] = [(32, 32), (32, 8), (64, 4), (26, 22), (27, 23), (31, 17), (48, 5)];

/// RGBA8 texels of `layers` layers that name their image (`seed`) and place.
fn texels(seed: u32, (w, h): (u32, u32), layers: u32) -> Vec<u8> {
    (0..w * h * 4 * layers).map(|i| (i.wrapping_mul(7).wrapping_add(seed * 53) % 251) as u8 + 1).collect()
}

fn half(size: (u32, u32), level: u32) -> (u32, u32) {
    ((size.0 >> level).max(1), (size.1 >> level).max(1))
}

fn levels_of(size: (u32, u32)) -> u32 {
    u32::from(yakogl::gl::context::gl_mip_levels(size.0, size.1))
}

/// A new bound array, sampled with a mipmap filter: complete with its whole
/// chain.
fn new_array() -> GLuint {
    let mut name = 0;
    // SAFETY: plain GL calls; one writable name.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(ARRAY, name);
        glTexParameteri(ARRAY, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(ARRAY, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    name
}

/// glTexImage3D of one GL_RGBA level, which raises no error.
fn image(level: u32, (internal, type_): (GLenum, GLenum), (w, h): (u32, u32), layers: u32, data: Option<&[u8]>) {
    let p = data.map_or(core::ptr::null(), |d| d.as_ptr().cast());
    let (l, wi, hi, di) = (level as GLint, w as GLsizei, h as GLsizei, layers as GLsizei);
    // SAFETY: `data` holds the image.
    let e = unsafe {
        glTexImage3D(ARRAY, l, internal as GLint, wi, hi, di, 0, GL_RGBA, type_, p);
        glGetError()
    };
    assert_eq!(e, GL_NO_ERROR, "level {level} {w}x{h}x{layers}");
}

const RGBA8: (GLenum, GLenum) = (GL_RGBA8, GL_UNSIGNED_BYTE);

/// [`image`] of the RGBA8 [`texels`] of `seed` in every layer.
fn rgba8(level: u32, size: (u32, u32), seed: u32) {
    image(level, RGBA8, size, LAYERS, Some(&texels(seed, size, LAYERS)));
}

fn texture(name: GLuint) -> &'static GlTexture {
    &yakogl::gl::context::current().expect("the context").objs_ref().textures[name as usize]
}

/// Would a draw sample the texture, and not (0, 0, 0, 1) for an incomplete one?
fn complete(name: GLuint) -> bool {
    texture_bind_2d(texture(name)).incomplete == 0
}

/// Every layer of level `level` of RGBA8 array `name`, as rows.
fn level_texels(storage: Storage, name: GLuint, level: u32) -> Vec<u8> {
    let t = texture(name);
    let (w, h) = half((t.width, t.height), level);
    let (row, image) = ((w * 4) as usize, (w * h * 4) as usize);
    let mut out = vec![0u8; image * LAYERS as usize];
    if storage == Storage::Linear {
        let pitch = t.level_pitch_at(level) as usize * 4;
        for (y, line) in out.chunks_exact_mut(row).enumerate() {
            let at = t.level_off[level as usize] as usize + y * pitch;
            assert!(at + row <= t.mem.size, "the row lies in the storage");
            // SAFETY: inside the allocation, checked above.
            unsafe { core::ptr::copy_nonoverlapping((t.mem.cpu as *const u8).add(at), line.as_mut_ptr(), row) };
        }
        return out;
    }
    let mut bind = texture_bind_2d(t);
    assert_eq!(bind.owned, 1, "the back end owns the storage");
    bind.type_ = yakogl::backend::GLES_TEXTYPE_2D_ARRAY;
    (bind.layers, bind.mip_levels, bind.bytes) = (t.layers, t.chain_levels, t.mem.size as u32);
    for (layer, to) in out.chunks_exact_mut(image).enumerate() {
        let r = TexelRect { level: level as u8, layer: layer as u32, x: 0, y: 0, w, h, ..Default::default() };
        // SAFETY: `to` holds the layer's rows; the binding's CPU view is the storage.
        assert!(unsafe { read_texels(&bind, &r, to.as_mut_ptr(), w * 4) });
    }
    out
}

/// A case on both kinds of storage; it is told which.
fn on_both(case: impl Fn(Storage)) {
    for storage in [Storage::Owned, Storage::Linear] {
        on_gc7000(storage, || case(storage));
    }
}

/// Level `level` holds the texels of `seed` in every layer.
fn assert_texels(storage: Storage, name: GLuint, level: u32, seed: u32, what: &str) {
    let t = texture(name);
    let want = texels(seed, half((t.width, t.height), level), LAYERS);
    assert!(level_texels(storage, name, level) == want, "{what}: the texels of level {level}");
}

/// Upload the chain of a `size` level 0 in `order`, level `l` of seed
/// `l + 1`: complete with the last upload, every level's texels right.
fn upload_and_check(storage: Storage, size: (u32, u32), order: &[u32]) {
    let what = format!("{storage:?}, {size:?}, levels {order:?}");
    let name = new_array();
    for (i, &level) in order.iter().enumerate() {
        assert!(!complete(name), "{what}: incomplete before upload {i}");
        rgba8(level, half(size, level), level + 1);
    }
    let t = texture(name);
    assert_eq!((t.width, t.height, u32::from(t.layers)), (size.0, size.1, LAYERS), "{what}");
    assert!(complete(name), "{what}: complete");
    for &level in order {
        assert_texels(storage, name, level, level + 1, &what);
    }
}

/* ---- the cases ------------------------------------------------------------ */

#[test]
fn level_1_then_level_0_keeps_both() {
    on_both(|storage| {
        for size in SIZES {
            /* the two levels alone, which GL_TEXTURE_MAX_LEVEL 1 makes whole */
            let what = format!("{storage:?}, {size:?}");
            let name = new_array();
            rgba8(1, half(size, 1), 1);
            rgba8(0, size, 2);
            // SAFETY: a plain GL call.
            unsafe { glTexParameteri(ARRAY, GL_TEXTURE_MAX_LEVEL, 1) };
            assert!(complete(name), "{what}: complete");
            assert_texels(storage, name, 0, 2, &what);
            assert_texels(storage, name, 1, 1, &what);

            let order: Vec<u32> = [1, 0].into_iter().chain(2..levels_of(size)).collect();
            upload_and_check(storage, size, &order);
        }
    });
}

#[test]
fn a_chain_from_the_smallest_level_up_is_kept() {
    on_both(|storage| {
        for size in SIZES {
            let up: Vec<u32> = (0..levels_of(size)).rev().collect();
            upload_and_check(storage, size, &up);
            /* level 0 in the middle, the odd levels before it */
            let (odd, even): (Vec<u32>, Vec<u32>) = up.iter().partition(|&&l| l % 2 == 1);
            let mixed: Vec<u32> = odd.into_iter().chain(even.into_iter().rev()).collect();
            upload_and_check(storage, size, &mixed);
        }
    });
}

#[test]
fn a_level_1_without_pixels_is_filled_before_level_0_comes() {
    on_both(|storage| {
        for size in [(32, 16), (26, 22), (27, 23)] {
            let what = format!("{storage:?}, {size:?}");
            let name = new_array();
            let (w, h) = half(size, 1);
            image(1, RGBA8, (w, h), LAYERS, None);
            let data = texels(5, (w, h), LAYERS);
            let (wi, hi, di) = (w as GLsizei, h as GLsizei, LAYERS as GLsizei);
            // SAFETY: `data` holds the level.
            let e = unsafe {
                glTexSubImage3D(ARRAY, 1, 0, 0, 0, wi, hi, di, GL_RGBA, GL_UNSIGNED_BYTE, data.as_ptr().cast());
                glGetError()
            };
            assert_eq!(e, GL_NO_ERROR, "{what}: glTexSubImage3D");
            rgba8(0, size, 2);
            assert_texels(storage, name, 0, 2, &what);
            assert_texels(storage, name, 1, 5, &what);
        }
    });
}

/// Level 0 and the levels after level 1 of `size`, over a wrong level 1:
/// incomplete; then the right level 1: complete.
fn incomplete_until_level_1_is_right(storage: Storage, name: GLuint, size: (u32, u32), what: &str) {
    for level in (0..levels_of(size)).filter(|&l| l != 1) {
        rgba8(level, half(size, level), level + 1);
    }
    assert!(!complete(name), "{what}: incomplete");
    assert_texels(storage, name, 0, 1, what);
    rgba8(1, half(size, 1), 9);
    assert!(complete(name), "{what}: level 1 replaced");
    assert_texels(storage, name, 0, 1, what);
    assert_texels(storage, name, 1, 9, what);
}

#[test]
fn a_level_1_that_does_not_fit_level_0_leaves_the_array_incomplete() {
    on_both(|storage| {
        for (first, size) in [((13, 11), (28, 22)), ((13, 11), (32, 32)), ((16, 16), (32, 16)), ((16, 16), (26, 22))] {
            let name = new_array();
            rgba8(1, first, 7);
            incomplete_until_level_1_is_right(storage, name, size, &format!("{storage:?}, {first:?}, {size:?}"));
        }
        for size in [(32, 32), (26, 22)] {
            let name = new_array();
            let one = half(size, 1);
            image(1, RGBA8, one, LAYERS + 1, Some(&texels(7, one, LAYERS + 1)));
            incomplete_until_level_1_is_right(storage, name, size, &format!("{storage:?}, {size:?}, a layer more"));
        }
    });
}

/// GL_RGBA4 is stored as GL_RGBA8 is, GL_RGBA16F is not.
#[test]
fn a_level_1_of_another_format_leaves_the_array_incomplete() {
    on_both(|storage| {
        for other in [(GL_RGBA4, GL_UNSIGNED_SHORT_4_4_4_4), (GL_RGBA16F, GL_HALF_FLOAT)] {
            for size in [(32, 32), (26, 22)] {
                let name = new_array();
                /* at least as many bytes as either format reads */
                image(1, other, half(size, 1), LAYERS, Some(&texels(7, size, LAYERS)));
                let what = format!("{storage:?}, {size:?}, level 1 of 0x{:x}", other.0);
                incomplete_until_level_1_is_right(storage, name, size, &what);
            }
        }
    });
}

#[test]
fn a_level_that_implies_no_level_0_is_held_nowhere() {
    on_both(|storage| {
        for (level, first) in [(1, (4096, 1)), (1, (0, 16)), (12, (2, 2))] {
            let what = format!("{storage:?}, level {level} of {first:?}");
            let name = new_array();
            image(level, RGBA8, first, 1, Some(&texels(7, first, 1)));
            assert!(texture(name).mem.impl_.is_null(), "{what}: no storage");
            assert!(!complete(name), "{what}");
            /* and it is not in the way of a right chain */
            for l in (0..levels_of((26, 22))).rev() {
                rgba8(l, half((26, 22), l), l + 1);
            }
            assert!(complete(name), "{what}: complete");
            assert_texels(storage, name, 1, 2, &what);
        }
    });
}
