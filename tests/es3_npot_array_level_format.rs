// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; host only, not measured on a board): glTexImage3D
//! takes a level of a non-power-of-two 2D array whose internal format is not
//! level 0's (issue #24). OpenGL ES 3.0 has no error for it (3.8.3): the
//! texture is mipmap-incomplete while the level stands (3.8.13). The GL core
//! answered GL_INVALID_VALUE when the base format differed, and called the
//! texture complete when only the sized format did.
//!
//! - A level 1 of another format: no error, level 0's texels as they were,
//!   incomplete with a mipmap filter, complete without one. Then a level 1
//!   of level 0's format: complete again, both levels' texels right.
//! - The same with level 1 given no pixels and filled by glTexSubImage3D,
//!   with a level 2 of another format after a right level 1, over a
//!   compressed level 0 and one that is stored decoded, and on a
//!   power-of-two array.
//! - A level 1 of the wrong size is GL_INVALID_VALUE still, in any format.
//!
//! Each case but the compressed ones runs on storage the back end owns
//! (tiled) and on the GL core's linear chain.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_npot_array_level_format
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
/// Level 0 sizes that are no power of two, in one side or both.
const SIZES: [(u32, u32); 4] = [(26, 22), (27, 23), (32, 20), (5, 64)];

/// An image's internal format, format and type, with the bytes of a texel.
type Format = (GLenum, GLenum, GLenum, u32);

const RGBA8: Format = (GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, 4);
/// Formats that are not GL_RGBA8: another base format, another class, depth,
/// and ones that differ in the sized name alone.
const OTHERS: [Format; 11] = [
    (GL_RGB8, GL_RGB, GL_UNSIGNED_BYTE, 3),
    (GL_R8, GL_RED, GL_UNSIGNED_BYTE, 1),
    (GL_LUMINANCE, GL_LUMINANCE, GL_UNSIGNED_BYTE, 1),
    (GL_R32F, GL_RED, GL_FLOAT, 4),
    (GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT, 16),
    (GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, 4),
    (GL_DEPTH32F_STENCIL8, GL_DEPTH_STENCIL, GL_FLOAT_32_UNSIGNED_INT_24_8_REV, 8),
    (GL_RGB10_A2, GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV, 4),
    (GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, 8),
    (GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE, 4),
    (GL_RGBA4, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4, 2),
];

/// `bytes` bytes that name their image (`seed`) and place.
fn pattern(seed: u32, bytes: u32) -> Vec<u8> {
    (0..bytes).map(|i| (i.wrapping_mul(7).wrapping_add(seed * 53) % 251) as u8 + 1).collect()
}

/// The pixels of an image of `LAYERS` layers of `f`; rows of 4-byte alignment.
fn pixels(f: Format, (w, h): (u32, u32), seed: u32) -> Vec<u8> {
    pattern(seed, (w * f.3).next_multiple_of(4) * h * LAYERS)
}

fn half(size: (u32, u32), level: u32) -> (u32, u32) {
    ((size.0 >> level).max(1), (size.1 >> level).max(1))
}

fn levels_of(size: (u32, u32)) -> u32 {
    u32::from(yakogl::gl::context::gl_mip_levels(size.0, size.1))
}

/// A new bound array, sampled with a mipmap filter.
fn new_array() -> GLuint {
    let mut name = 0;
    // SAFETY: plain GL calls; one writable name.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(ARRAY, name);
        glTexParameteri(ARRAY, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    min_filter(GL_NEAREST_MIPMAP_NEAREST);
    name
}

fn min_filter(filter: GLenum) {
    // SAFETY: a plain GL call.
    unsafe { glTexParameteri(ARRAY, GL_TEXTURE_MIN_FILTER, filter as GLint) };
}

/// glTexImage3D of one level; the error it raised. `data`: null without.
fn tex_image(level: u32, f: Format, (w, h): (u32, u32), data: Option<&[u8]>) -> GLenum {
    let p = data.map_or(core::ptr::null(), |d| d.as_ptr().cast());
    let (l, wi, hi, di) = (level as GLint, w as GLsizei, h as GLsizei, LAYERS as GLsizei);
    // SAFETY: `data` holds the image.
    unsafe {
        glTexImage3D(ARRAY, l, f.0 as GLint, wi, hi, di, 0, f.1, f.2, p);
        glGetError()
    }
}

/// [`tex_image`] of the [`pixels`] of `seed`.
fn upload(level: u32, f: Format, size: (u32, u32), seed: u32) -> GLenum {
    tex_image(level, f, size, Some(&pixels(f, size, seed)))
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

/// Incomplete with a mipmap filter, complete without one.
fn assert_base_only(name: GLuint, what: &str) {
    assert!(!complete(name), "{what}: incomplete with a mipmap filter");
    min_filter(GL_NEAREST);
    assert!(complete(name), "{what}: usable without a mipmap filter");
    min_filter(GL_NEAREST_MIPMAP_NEAREST);
}

/// An RGBA8 array of `size` with its whole chain, level `l` of seed `l`.
fn whole_array(size: (u32, u32), what: &str) -> GLuint {
    let name = new_array();
    for l in 0..levels_of(size) {
        assert_eq!(upload(l, RGBA8, half(size, l), l), GL_NO_ERROR, "{what}: level {l}");
    }
    assert!(complete(name), "{what}: whole");
    name
}

fn assert_texels(storage: Storage, name: GLuint, level: u32, seed: u32, what: &str) {
    let t = texture(name);
    let want = pixels(RGBA8, half((t.width, t.height), level), seed);
    assert!(level_texels(storage, name, level) == want, "{what}: the texels of level {level}");
}

/* ---- the cases ------------------------------------------------------------ */

#[test]
fn a_level_1_of_another_format_makes_the_array_incomplete_until_it_matches() {
    on_both(|storage| {
        for size in SIZES {
            for other in OTHERS {
                let what = format!("{storage:?}, {size:?}, level 1 of 0x{:x}", other.0);
                let name = new_array();
                assert_eq!(upload(0, RGBA8, size, 1), GL_NO_ERROR, "{what}");
                assert_eq!(upload(1, other, half(size, 1), 2), GL_NO_ERROR, "{what}");
                assert_texels(storage, name, 0, 1, &what);
                assert_base_only(name, &what);
                /* the levels below it are right: level 1 alone is wrong */
                for l in 2..levels_of(size) {
                    assert_eq!(upload(l, RGBA8, half(size, l), 1 + l), GL_NO_ERROR, "{what}: level {l}");
                }
                assert_base_only(name, &what);

                assert_eq!(upload(1, RGBA8, half(size, 1), 9), GL_NO_ERROR, "{what}: the right level 1");
                assert!(complete(name), "{what}: complete with the right level 1");
                assert_texels(storage, name, 0, 1, &what);
                assert_texels(storage, name, 1, 9, &what);
                for l in 2..levels_of(size) {
                    assert_texels(storage, name, l, 1 + l, &what);
                }
            }
        }
    });
}

/// The level is there: it takes sub-images of its own format, not level 0's.
#[test]
fn a_level_1_of_another_format_takes_its_own_sub_images() {
    on_both(|storage| {
        for other in OTHERS {
            let what = format!("{storage:?}, level 1 of 0x{:x}", other.0);
            let name = new_array();
            assert_eq!(upload(0, RGBA8, (26, 22), 1), GL_NO_ERROR, "{what}");
            assert_eq!(tex_image(1, other, (13, 11), None), GL_NO_ERROR, "{what}");
            let data = pixels(other, (13, 11), 2);
            // SAFETY: `data` holds the level.
            let e = unsafe {
                glTexSubImage3D(ARRAY, 1, 0, 0, 0, 13, 11, LAYERS as GLsizei, other.1, other.2, data.as_ptr().cast());
                glGetError()
            };
            assert_eq!(e, GL_NO_ERROR, "{what}: glTexSubImage3D");
            assert_texels(storage, name, 0, 1, &what);
            assert_base_only(name, &what);
        }
    });
}

/// The chain is laid out already when the wrong level comes.
#[test]
fn a_level_of_another_format_in_a_whole_chain_makes_it_incomplete() {
    on_both(|storage| {
        for size in [(26, 22), (27, 23), (32, 16)] {
            for other in OTHERS {
                let what = format!("{storage:?}, {size:?}, level 2 of 0x{:x}", other.0);
                let name = whole_array(size, &what);
                assert_eq!(upload(2, other, half(size, 2), 7), GL_NO_ERROR, "{what}");
                assert_base_only(name, &what);
                for l in (0..levels_of(size)).filter(|&l| l != 2) {
                    assert_texels(storage, name, l, l, &what);
                }
                assert_eq!(upload(2, RGBA8, half(size, 2), 8), GL_NO_ERROR, "{what}: the right level 2");
                assert!(complete(name), "{what}: complete with the right level 2");
                assert_texels(storage, name, 2, 8, &what);
            }
        }
    });
}

/// Level 0 in blocks (ETC2), or decoded from blocks (EAC, punch-through):
/// the store has no place for texels of another kind.
#[test]
fn a_level_1_over_a_compressed_level_0_is_recorded() {
    on_gc7000(Storage::Owned, || {
        for (internal, block) in [
            (GL_COMPRESSED_RGBA8_ETC2_EAC, 16),
            (GL_COMPRESSED_RG11_EAC, 16),
            (GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2, 8),
        ] {
            for two_levels in [false, true] {
                let what = format!("level 0 of 0x{internal:x}, two levels {two_levels}");
                let name = new_array();
                let image = |level: u32| {
                    let (w, h) = half((26, 22), level);
                    let data = pattern(level, w.div_ceil(4) * h.div_ceil(4) * block * LAYERS);
                    let (l, wi, hi, di) = (level as GLint, w as GLsizei, h as GLsizei, LAYERS as GLsizei);
                    // SAFETY: `data` holds the blocks of the level's layers.
                    unsafe {
                        glCompressedTexImage3D(
                            ARRAY,
                            l,
                            internal,
                            wi,
                            hi,
                            di,
                            0,
                            data.len() as GLsizei,
                            data.as_ptr().cast(),
                        );
                        assert_eq!(glGetError(), GL_NO_ERROR, "{what}: compressed level {level}");
                    }
                };
                image(0);
                if two_levels {
                    image(1);
                }
                let wrong = (GL_RGB8, GL_RGB, GL_UNSIGNED_BYTE, 3);
                assert_eq!(upload(1, wrong, (13, 11), 2), GL_NO_ERROR, "{what}");
                assert_base_only(name, &what);
                (1..levels_of((26, 22))).for_each(image);
                assert!(complete(name), "{what}: complete with the right levels");
            }
        }
    });
}

#[test]
fn a_level_1_of_the_wrong_size_is_refused_as_before() {
    on_both(|storage| {
        for f in [RGBA8, OTHERS[0]] {
            let what = format!("{storage:?}, level 1 of 0x{:x}", f.0);
            let name = new_array();
            assert_eq!(upload(0, RGBA8, (26, 22), 1), GL_NO_ERROR, "{what}");
            assert_eq!(upload(1, f, (12, 11), 2), GL_INVALID_VALUE, "{what}");
            assert_eq!(texture(name).level_defined, 1, "{what}: no level 1");
            assert_texels(storage, name, 0, 1, &what);
        }
    });
}
