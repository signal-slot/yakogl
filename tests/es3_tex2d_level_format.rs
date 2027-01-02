// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP; host only, not measured on a board): glTexImage2D
//! takes a level whose internal format is not level 0's, in a 2D texture and
//! in a cube map, of power-of-two and of other sizes (issue #24). OpenGL ES
//! 3.0 has no error for it (3.8.3): the texture is mipmap-incomplete while
//! the level stands (3.8.13), and the level is an image like any other.
//!
//! - Level 1 in another sized format of level 0's base format (GL_RGBA4,
//!   GL_RGBA16F beside GL_RGBA8), and in another base format: no error, level
//!   0's texels as they were, incomplete with a mipmap filter, complete
//!   without one. The GL core called the first kind complete.
//! - glTexSubImage2D in the level's own format is accepted. In a
//!   non-power-of-two texture it was GL_INVALID_OPERATION for a level of
//!   another base format.
//! - A level of the matching format makes the texture complete again, every
//!   level's texels right.
//! - The same with the level in a whole chain, uploaded before level 0, and
//!   with level 0 changed instead.
//! - GL_RGBA with GL_UNSIGNED_BYTE on every level is one format. Beside
//!   GL_RGBA8 it is another name, and so another format.
//!
//! The cases run on storage the back end owns (tiled) and on the GL core's
//! linear chain.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_tex2d_level_format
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

const CUBE: GLenum = GL_TEXTURE_CUBE_MAP;
/// The shapes: a 2D texture or a cube map, and level 0's size.
const SHAPES: [(GLenum, (u32, u32)); 9] = [
    (GL_TEXTURE_2D, (32, 32)),
    (GL_TEXTURE_2D, (32, 8)),
    (GL_TEXTURE_2D, (26, 22)),
    (GL_TEXTURE_2D, (27, 23)),
    (GL_TEXTURE_2D, (5, 64)),
    (CUBE, (16, 16)),
    (CUBE, (32, 32)),
    (CUBE, (26, 26)),
    (CUBE, (27, 27)),
];

/// An image's internal format, format and type, with the bytes of a texel.
type Format = (GLenum, GLenum, GLenum, u32);

const RGBA8: Format = (GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, 4);
const RGBA4: Format = (GL_RGBA4, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4, 2);
const RGBA: Format = (GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE, 4);
/// GL_RGBA8's base format under another sized name.
const SAME_BASE: [Format; 6] = [
    RGBA4,
    (GL_RGB5_A1, GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1, 2),
    (GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, 8),
    (GL_RGBA32F, GL_RGBA, GL_FLOAT, 16),
    (GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE, 4),
    (GL_RGB10_A2, GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV, 4),
];
/// Another base format, of colour.
const OTHER_BASE: [Format; 6] = [
    (GL_RGB8, GL_RGB, GL_UNSIGNED_BYTE, 3),
    (GL_R8, GL_RED, GL_UNSIGNED_BYTE, 1),
    (GL_LUMINANCE, GL_LUMINANCE, GL_UNSIGNED_BYTE, 1),
    (GL_R32F, GL_RED, GL_FLOAT, 4),
    (GL_R11F_G11F_B10F, GL_RGB, GL_UNSIGNED_INT_10F_11F_11F_REV, 4),
    (GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT, 16),
];
const DEPTH: [Format; 2] = [
    (GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, 4),
    (GL_DEPTH32F_STENCIL8, GL_DEPTH_STENCIL, GL_FLOAT_32_UNSIGNED_INT_24_8_REV, 8),
];

/// The pixels of an image of `f`, which name their image (`seed`) and place;
/// rows of 4-byte alignment.
fn pixels(f: Format, (w, h): (u32, u32), seed: u32) -> Vec<u8> {
    let bytes = (w * f.3).next_multiple_of(4) * h;
    (0..bytes).map(|i| (i.wrapping_mul(7).wrapping_add(seed * 53) % 251) as u8 + 1).collect()
}

fn half(size: (u32, u32), level: u32) -> (u32, u32) {
    ((size.0 >> level).max(1), (size.1 >> level).max(1))
}

fn levels_of(size: (u32, u32)) -> u32 {
    u32::from(yakogl::gl::context::gl_mip_levels(size.0, size.1))
}

/// The image targets of texture target `target`.
fn faces(target: GLenum) -> core::ops::Range<GLenum> {
    if target == CUBE {
        GL_TEXTURE_CUBE_MAP_POSITIVE_X..GL_TEXTURE_CUBE_MAP_POSITIVE_X + 6
    } else {
        target..target + 1
    }
}

/// The seed of the image of face number `face` in an upload of seed `seed`.
fn face_seed(seed: u32, face: usize) -> u32 {
    seed * 6 + face as u32
}

fn min_filter(target: GLenum, filter: GLenum) {
    // SAFETY: a plain GL call.
    unsafe { glTexParameteri(target, GL_TEXTURE_MIN_FILTER, filter as GLint) };
}

/// A new bound texture, sampled with a mipmap filter.
fn new_texture(target: GLenum) -> GLuint {
    let mut name = 0;
    // SAFETY: plain GL calls; one writable name.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
        glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    min_filter(target, GL_NEAREST_MIPMAP_NEAREST);
    name
}

/// glTexImage2D of one image; the error it raised. `data`: null without.
fn tex_image(image: GLenum, level: u32, f: Format, (w, h): (u32, u32), data: Option<&[u8]>) -> GLenum {
    let p = data.map_or(core::ptr::null(), |d| d.as_ptr().cast());
    // SAFETY: `data` holds the image.
    unsafe {
        glTexImage2D(image, level as GLint, f.0 as GLint, w as GLsizei, h as GLsizei, 0, f.1, f.2, p);
        glGetError()
    }
}

/// [`tex_image`] of level `level` of a `size` level 0, in every face, which
/// raises no error.
fn upload(target: GLenum, level: u32, f: Format, size: (u32, u32), seed: u32, what: &str) {
    for (i, image) in faces(target).enumerate() {
        let data = pixels(f, half(size, level), face_seed(seed, i));
        let e = tex_image(image, level, f, half(size, level), Some(&data));
        assert_eq!(e, GL_NO_ERROR, "{what}: glTexImage2D of level {level}, face {i}, 0x{:x}", f.0);
    }
}

fn texture(name: GLuint) -> &'static GlTexture {
    &yakogl::gl::context::current().expect("the context").objs_ref().textures[name as usize]
}

/// Would a draw sample the texture, and not (0, 0, 0, 1) for an incomplete one?
fn complete(name: GLuint) -> bool {
    texture_bind_2d(texture(name)).incomplete == 0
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
    bind.type_ = if t.target == CUBE { yakogl::backend::GLES_TEXTYPE_CUBE } else { yakogl::backend::GLES_TEXTYPE_2D };
    (bind.layers, bind.mip_levels, bind.bytes) = (t.layers, t.chain_levels, t.mem.size as u32);
    let r = TexelRect { level: level as u8, layer, x: 0, y: 0, w, h, ..Default::default() };
    // SAFETY: `out` holds the level's rows; the binding's CPU view is the storage.
    assert!(unsafe { read_texels(&bind, &r, out.as_mut_ptr(), w * 4) });
    out
}

/// Level `level` of RGBA8 texture `name` holds [`upload`]'s texels of `seed`.
fn assert_texels(storage: Storage, name: GLuint, level: u32, seed: u32, what: &str) {
    let t = texture(name);
    for (i, _) in faces(t.target).enumerate() {
        let want = pixels(RGBA8, half((t.width, t.height), level), face_seed(seed, i));
        assert!(level_texels(storage, name, level, i as u32) == want, "{what}: the texels of level {level}, face {i}");
    }
}

/// Incomplete with a mipmap filter, complete without one.
fn assert_base_only(name: GLuint, what: &str) {
    let target = texture(name).target;
    assert!(!complete(name), "{what}: incomplete with a mipmap filter");
    min_filter(target, GL_NEAREST);
    assert!(complete(name), "{what}: usable without a mipmap filter");
    min_filter(target, GL_NEAREST_MIPMAP_NEAREST);
}

/// The case on both kinds of storage and every shape.
fn on_all(case: impl Fn(Storage, GLenum, (u32, u32), &str)) {
    for storage in [Storage::Owned, Storage::Linear] {
        on_gc7000(storage, || {
            for (target, size) in SHAPES {
                let kind = if target == CUBE { "cube" } else { "2D" };
                case(storage, target, size, &format!("{storage:?}, {kind} {size:?}"));
            }
        });
    }
}

/* ---- the cases ------------------------------------------------------------ */

/// A level 1 of each of `others` beside a GL_RGBA8 level 0, then the right one.
fn level_1_of(others: &[Format]) {
    on_all(|storage, target, size, shape| {
        for &other in others {
            let what = format!("{shape}, level 1 of 0x{:x}", other.0);
            let name = new_texture(target);
            upload(target, 0, RGBA8, size, 1, &what);
            upload(target, 1, other, size, 2, &what);
            assert_texels(storage, name, 0, 1, &what);
            assert_base_only(name, &what);
            /* the levels below it are right: level 1 alone is wrong */
            for l in 2..levels_of(size) {
                upload(target, l, RGBA8, size, 1 + l, &what);
            }
            assert_base_only(name, &what);

            upload(target, 1, RGBA8, size, 9, &what);
            assert!(complete(name), "{what}: complete with the right level 1");
            assert_texels(storage, name, 0, 1, &what);
            assert_texels(storage, name, 1, 9, &what);
            for l in 2..levels_of(size) {
                assert_texels(storage, name, l, 1 + l, &what);
            }
        }
    });
}

#[test]
fn a_level_1_of_another_sized_format_makes_the_texture_incomplete() {
    level_1_of(&SAME_BASE);
}

#[test]
fn a_level_1_of_another_base_format_makes_the_texture_incomplete() {
    level_1_of(&OTHER_BASE);
    level_1_of(&DEPTH);
}

/// The level given no pixels and filled by glTexSubImage2D in its own format.
fn sub_images_of(others: &[Format]) {
    on_all(|storage, target, size, shape| {
        let (w, h) = half(size, 1);
        for &other in others {
            let what = format!("{shape}, level 1 of 0x{:x}", other.0);
            let name = new_texture(target);
            upload(target, 0, RGBA8, size, 1, &what);
            for (i, image) in faces(target).enumerate() {
                assert_eq!(tex_image(image, 1, other, (w, h), None), GL_NO_ERROR, "{what}: face {i}");
                let data = pixels(other, (w, h), 2);
                // SAFETY: `data` holds the level.
                let e = unsafe {
                    let (wi, hi) = (w as GLsizei, h as GLsizei);
                    glTexSubImage2D(image, 1, 0, 0, wi, hi, other.1, other.2, data.as_ptr().cast());
                    glGetError()
                };
                assert_eq!(e, GL_NO_ERROR, "{what}: glTexSubImage2D, face {i}");
            }
            assert_texels(storage, name, 0, 1, &what);
            assert_base_only(name, &what);
        }
    });
}

#[test]
fn a_level_1_of_another_sized_format_takes_its_own_sub_images() {
    sub_images_of(&SAME_BASE);
}

#[test]
fn a_level_1_of_another_base_format_takes_its_own_sub_images() {
    sub_images_of(&OTHER_BASE);
}

#[test]
fn a_depth_level_1_takes_its_own_sub_images() {
    sub_images_of(&DEPTH);
}

/// Level 0 in each other format, whose texels may be wider or narrower than
/// the GL_RGBA8 level 1's.
#[test]
fn an_rgba8_level_1_under_another_level_0_makes_the_texture_incomplete() {
    on_all(|_, target, size, shape| {
        for other in SAME_BASE.into_iter().chain(OTHER_BASE).chain(DEPTH) {
            let what = format!("{shape}, level 0 of 0x{:x}", other.0);
            let name = new_texture(target);
            upload(target, 0, other, size, 1, &what);
            upload(target, 1, RGBA8, size, 2, &what);
            assert_base_only(name, &what);
            for l in 1..levels_of(size) {
                upload(target, l, other, size, 1 + l, &what);
            }
            assert!(complete(name), "{what}: complete with the right levels");
        }
    });
}

/// The chain is laid out and whole when the wrong level comes.
#[test]
fn a_level_of_another_format_in_a_whole_chain_makes_it_incomplete() {
    on_all(|storage, target, size, shape| {
        for other in [RGBA4, SAME_BASE[2], OTHER_BASE[0]] {
            let what = format!("{shape}, level 2 of 0x{:x}", other.0);
            let name = new_texture(target);
            for l in 0..levels_of(size) {
                upload(target, l, RGBA8, size, l, &what);
            }
            assert!(complete(name), "{what}: whole");
            upload(target, 2, other, size, 7, &what);
            assert_base_only(name, &what);
            for l in (0..levels_of(size)).filter(|&l| l != 2) {
                assert_texels(storage, name, l, l, &what);
            }
            upload(target, 2, RGBA8, size, 8, &what);
            assert!(complete(name), "{what}: complete with the right level 2");
            assert_texels(storage, name, 2, 8, &what);
        }
    });
}

/// One cube map face's level of another format is enough.
#[test]
fn one_face_of_another_format_makes_the_cube_map_incomplete() {
    on_all(|storage, target, size, shape| {
        if target != CUBE {
            return;
        }
        for (i, image) in faces(target).enumerate() {
            let what = format!("{shape}, face {i}");
            let name = new_texture(target);
            for l in 0..levels_of(size) {
                upload(target, l, RGBA8, size, l, &what);
            }
            let (data, right) = (pixels(RGBA4, half(size, 1), 3), pixels(RGBA8, half(size, 1), face_seed(1, i)));
            assert_eq!(tex_image(image, 1, RGBA4, half(size, 1), Some(&data)), GL_NO_ERROR, "{what}");
            assert_base_only(name, &what);
            assert_eq!(tex_image(image, 1, RGBA8, half(size, 1), Some(&right)), GL_NO_ERROR, "{what}");
            assert!(complete(name), "{what}: complete with the right face");
            for l in 0..levels_of(size) {
                assert_texels(storage, name, l, l, &what);
            }
        }
    });
}

/// The wrong level is there before level 0.
#[test]
fn a_level_1_before_a_level_0_of_another_sized_format_is_wrong() {
    on_all(|storage, target, size, shape| {
        let name = new_texture(target);
        upload(target, 1, RGBA4, size, 2, shape);
        for l in (0..levels_of(size)).filter(|&l| l != 1) {
            upload(target, l, RGBA8, size, l, shape);
        }
        assert_base_only(name, shape);
        upload(target, 1, RGBA8, size, 1, shape);
        assert!(complete(name), "{shape}: complete with the right level 1");
        for l in 0..levels_of(size) {
            assert_texels(storage, name, l, l, shape);
        }
    });
}

/// Level 0 changes its sized format under a whole chain.
#[test]
fn a_level_0_of_another_sized_format_leaves_the_chain_wrong() {
    on_all(|storage, target, size, shape| {
        let name = new_texture(target);
        for l in 0..levels_of(size) {
            upload(target, l, RGBA8, size, l, shape);
        }
        upload(target, 0, RGBA4, size, 7, shape);
        assert_base_only(name, shape);
        for l in 1..levels_of(size) {
            upload(target, l, RGBA4, size, l, shape);
        }
        assert!(complete(name), "{shape}: every level GL_RGBA4");
        /* from the smallest level up: each is wrong until level 0 comes */
        if target == GL_TEXTURE_2D {
            for l in (1..levels_of(size)).rev() {
                upload(target, l, RGBA8, size, 1 + l, shape);
                assert_base_only(name, shape);
            }
            upload(target, 0, RGBA8, size, 1, shape);
            assert!(complete(name), "{shape}: every level GL_RGBA8 again");
            for l in 0..levels_of(size) {
                assert_texels(storage, name, l, 1 + l, shape);
            }
        }
    });
}

/// A level of the wrong size stays wrong when level 0 takes its format.
#[test]
fn a_level_0_of_its_format_does_not_mend_a_level_of_the_wrong_size() {
    on_all(|_, target, size, shape| {
        if target == CUBE {
            return;
        }
        let name = new_texture(target);
        for l in 0..levels_of(size) {
            upload(target, l, RGBA8, size, l, shape);
        }
        assert_eq!(tex_image(target, 1, RGBA4, (3, 3), None), GL_NO_ERROR, "{shape}");
        for l in 2..levels_of(size) {
            upload(target, l, RGBA4, size, l, shape);
        }
        upload(target, 0, RGBA4, size, 1, shape);
        assert_base_only(name, shape);
        upload(target, 1, RGBA4, size, 1, shape);
        assert!(complete(name), "{shape}: with a level 1 of the right size");
    });
}

/// The unsized name on every level, as ES 2.0 content has it, is one format;
/// the sized name it stands for is another.
#[test]
fn an_unsized_name_is_one_format_and_not_its_sized_one() {
    on_all(|storage, target, size, shape| {
        let name = new_texture(target);
        for l in 0..levels_of(size) {
            upload(target, l, RGBA, size, l, shape);
        }
        assert!(complete(name), "{shape}: GL_RGBA on every level");
        for l in 0..levels_of(size) {
            assert_texels(storage, name, l, l, shape);
        }
        upload(target, 1, RGBA8, size, 1, shape);
        assert_base_only(name, shape);
        upload(target, 1, RGBA, size, 1, shape);
        assert!(complete(name), "{shape}: GL_RGBA again");
    });
}
