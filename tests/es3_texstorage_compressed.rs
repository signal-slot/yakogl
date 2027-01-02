// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! glTexStorage2D and glTexStorage3D take the ten ETC2 and EAC formats of
//! ES 3.0 (ES 3.0.6 3.8.4 and table 3.19) on 2D, cube map and 2D array
//! textures (issue #24, docs/notes/etc2-eac.md section 4).
//!
//! Each immutable texture is filled with glCompressedTexSubImage* (every
//! level whole, then a box inside level 0) and compared with a mutable one
//! that glCompressedTexImage* and the same box filled: the same class, level
//! offsets, level records and storage bytes. What those bytes are is checked
//! by tests/es3_etc2_upload_forms.rs, and in the GC7000's tiles by
//! tests/gc_tiled_storage_format_sweep.rs.
//!
//! Errors: GL_TEXTURE_3D is GL_INVALID_OPERATION (3.8.4: a compressed format
//! for which no CompressedTexImage* call is valid; 3.8.6: ETC2/EAC only on
//! TEXTURE_2D_ARRAY), and so is respecifying the immutable texture. ETC1, no
//! ES 3.0 format, stays GL_INVALID_ENUM.
//!
//! The back end is a stand-in that draws nothing; the build's GPU decides
//! which formats are stored. No GPU runs.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-powervr,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_texstorage_compressed
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_texstorage_compressed
//! ```
#![cfg(all(feature = "host-test", any(feature = "gpu-powervr", feature = "gpu-vivante"), not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlTexture};
use yakogl::gl::names::{self, Kind};
use yakogl::gl::state::{glGetError, glPixelStorei};
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and back end that make one */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_draw(_d: *const GlesDraw) -> i32 {
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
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

/// A stand-in back end; the build's GPU mask (`backend::sampled_texfmts`)
/// decides which classes the GL core stores.
static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-texstorage-compressed".as_ptr() as *const c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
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
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the table is a static; the lock serialises the tests.
    unsafe {
        ONCE.call_once(|| {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            assert!(!context::gl_context_create(8, 8).is_null());
        });
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn error() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/* ---- the textures --------------------------------------------------------- */

/// The formats and their bytes per 4x4 block (ES 3.0 table 3.19).
const TEN: [(&str, GLenum, usize); 10] = [
    ("R11_EAC", GL_COMPRESSED_R11_EAC, 8),
    ("SIGNED_R11_EAC", GL_COMPRESSED_SIGNED_R11_EAC, 8),
    ("RG11_EAC", GL_COMPRESSED_RG11_EAC, 16),
    ("SIGNED_RG11_EAC", GL_COMPRESSED_SIGNED_RG11_EAC, 16),
    ("RGB8_ETC2", GL_COMPRESSED_RGB8_ETC2, 8),
    ("SRGB8_ETC2", GL_COMPRESSED_SRGB8_ETC2, 8),
    ("RGB8_PUNCHTHROUGH_ALPHA1_ETC2", GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2, 8),
    ("SRGB8_PUNCHTHROUGH_ALPHA1_ETC2", GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2, 8),
    ("RGBA8_ETC2_EAC", GL_COMPRESSED_RGBA8_ETC2_EAC, 16),
    ("SRGB8_ALPHA8_ETC2_EAC", GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC, 16),
];

/// Target, width, height and images (array layers; a cube map's faces).
type Shape = (GLenum, usize, usize, usize);

/// On and off the 4x4 block grid, power of two or not.
const SHAPES: [Shape; 6] = [
    (GL_TEXTURE_2D, 16, 8, 1),
    (GL_TEXTURE_2D, 21, 11, 1),
    (GL_TEXTURE_CUBE_MAP, 16, 16, 6),
    (GL_TEXTURE_CUBE_MAP, 13, 13, 6),
    (GL_TEXTURE_2D_ARRAY, 16, 8, 3),
    (GL_TEXTURE_2D_ARRAY, 21, 11, 3),
];

/// `n` bytes from a seed.
fn bytes(seed: usize, n: usize) -> Vec<u8> {
    let mut s = (seed as u32).wrapping_mul(2_654_435_761).wrapping_add(0x9e37_79b9) | 1;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 11) as u8
        })
        .collect()
}

fn full_chain((_, w, h, _): Shape) -> usize {
    w.max(h).ilog2() as usize + 1
}

fn level_size((_, w, h, _): Shape, level: usize) -> (usize, usize) {
    ((w >> level).max(1), (h >> level).max(1))
}

fn new_texture(target: GLenum) -> GLuint {
    let mut name = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
    }
    name
}

fn delete(name: GLuint) {
    // SAFETY: one name this test made.
    unsafe { glDeleteTextures(1, &name) };
}

fn object(name: GLuint) -> &'static GlTexture {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Texture, name).expect("a texture name");
    c.texture_object(slot).expect("a texture object")
}

/// A GL_TEXTURE_IMMUTABLE_* value of the texture bound to `target`.
fn parameter(target: GLenum, pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one writable value.
    unsafe { glGetTexParameteriv(target, pname, &mut v) };
    v
}

/// glTexStorage* of the shape (a depth only for the 3D entry point).
fn tex_storage(id: GLenum, (target, w, h, d): Shape, levels: usize) {
    let (levels, w, h, d) = (levels as GLsizei, w as GLsizei, h as GLsizei, d as GLsizei);
    // SAFETY: plain GL calls.
    unsafe {
        if target == GL_TEXTURE_2D_ARRAY || target == GL_TEXTURE_3D {
            glTexStorage3D(target, levels, id, w, h, d);
        } else {
            glTexStorage2D(target, levels, id, w, h);
        }
    }
}

/// The 2D target image `z` of a 2D texture or a cube map is uploaded to.
fn face(target: GLenum, z: usize) -> GLenum {
    if target == GL_TEXTURE_CUBE_MAP {
        GL_TEXTURE_CUBE_MAP_POSITIVE_X + z as GLenum
    } else {
        target
    }
}

/// glCompressedTexImage* of every image of level `level`.
fn image(id: GLenum, block: usize, s: Shape, level: usize) {
    let (w, h) = level_size(s, level);
    let n = w.div_ceil(4) * h.div_ceil(4) * block;
    let data = bytes(level, n * s.3);
    let (l, gw, gh) = (level as GLint, w as GLsizei, h as GLsizei);
    // SAFETY: `data` holds the images, imageSize bytes each call.
    unsafe {
        if s.0 == GL_TEXTURE_2D_ARRAY {
            let size = data.len() as GLsizei;
            glCompressedTexImage3D(s.0, l, id, gw, gh, s.3 as GLsizei, 0, size, data.as_ptr().cast());
            return;
        }
        for (z, d) in data.chunks_exact(n).enumerate() {
            glCompressedTexImage2D(face(s.0, z), l, id, gw, gh, 0, n as GLsizei, d.as_ptr().cast());
        }
    }
}

/// glCompressedTexSubImage* of the box from (x, y) to the far edges of level
/// `level`, over the images from `z` on; `seed` gives the blocks.
fn sub_image(id: GLenum, block: usize, s: Shape, level: usize, (x, y, z): (usize, usize, usize), seed: usize) {
    let (w, h) = level_size(s, level);
    let (w, h, d) = (w - x, h - y, s.3 - z);
    let n = w.div_ceil(4) * h.div_ceil(4) * block;
    let data = bytes(seed, n * d);
    let (l, x, y, w, h) = (level as GLint, x as GLint, y as GLint, w as GLsizei, h as GLsizei);
    // SAFETY: as in `image`.
    unsafe {
        if s.0 == GL_TEXTURE_2D_ARRAY {
            let size = data.len() as GLsizei;
            let (z, d) = (z as GLint, d as GLsizei);
            glCompressedTexSubImage3D(s.0, l, x, y, z, w, h, d, id, size, data.as_ptr().cast());
            return;
        }
        for (i, b) in data.chunks_exact(n).enumerate() {
            glCompressedTexSubImage2D(face(s.0, z + i), l, x, y, w, h, id, n as GLsizei, b.as_ptr().cast());
        }
    }
}

/// The images of level 0 the box of the second upload starts at: the last.
fn inner(s: Shape) -> (usize, usize, usize) {
    (4, 4, s.3 - 1)
}

fn stored(name: GLuint) -> Vec<u8> {
    let m = &object(name).mem;
    assert!(!m.cpu.is_null(), "the texture has no storage");
    // SAFETY: the stand-in OSAL's allocation of that size.
    unsafe { core::slice::from_raw_parts(m.cpu as *const u8, m.size) }.to_vec()
}

/// What the GL core records of the storage's layout and of its levels.
fn record(name: GLuint) -> String {
    let t = object(name);
    let chain = t.chain_levels as usize;
    format!(
        "{}x{}x{} class {} format 0x{:x} decoded from 0x{:x} blocks {} {}x{} levels {} of {} written {} \
         defined {:x} bad {:x} offsets {:?} pitch {}",
        t.width,
        t.height,
        t.layers,
        t.texfmt,
        t.format,
        t.decoded_from,
        t.block_bytes,
        t.block_w,
        t.block_h,
        t.levels,
        t.chain_levels,
        t.levels_written,
        t.level_defined,
        t.level_bad,
        &t.level_off[..chain],
        t.chain_pitch,
    )
}

/* ---- the tests ------------------------------------------------------------ */

#[test]
fn immutable_storage_is_what_the_image_calls_make() {
    let _g = context();
    for (fmt, id, block) in TEN {
        for s in SHAPES {
            let what = format!("{fmt} target 0x{:x} {}x{}x{}", s.0, s.1, s.2, s.3);
            let levels = full_chain(s);

            let fixed = new_texture(s.0);
            tex_storage(id, s, levels);
            assert_eq!(error(), GL_NO_ERROR, "{what}: glTexStorage");
            assert_eq!(parameter(s.0, GL_TEXTURE_IMMUTABLE_FORMAT), 1, "{what}");
            assert_eq!(parameter(s.0, GL_TEXTURE_IMMUTABLE_LEVELS), levels as GLint, "{what}");
            for level in 0..levels {
                sub_image(id, block, s, level, (0, 0, 0), level);
                assert_eq!(error(), GL_NO_ERROR, "{what}: level {level}");
            }
            let whole = stored(fixed);
            sub_image(id, block, s, 0, inner(s), 99);
            assert_eq!(error(), GL_NO_ERROR, "{what}: the box");
            assert_ne!(stored(fixed), whole, "{what}: the box left no trace");

            let mutable = new_texture(s.0);
            for level in 0..levels {
                image(id, block, s, level);
            }
            sub_image(id, block, s, 0, inner(s), 99);
            assert_eq!(error(), GL_NO_ERROR, "{what}: the mutable texture");
            assert_eq!(record(fixed), record(mutable), "{what}");
            assert!(stored(fixed) == stored(mutable), "{what}: the stored bytes differ");

            delete(fixed);
            delete(mutable);
            assert_eq!(error(), GL_NO_ERROR, "{what}: delete");
        }
    }
}

#[test]
fn fewer_levels_than_the_chain_are_all_that_exist() {
    let _g = context();
    for (fmt, id, block) in TEN {
        for s in SHAPES {
            let what = format!("{fmt} target 0x{:x} {}x{}x{}", s.0, s.1, s.2, s.3);
            let name = new_texture(s.0);
            tex_storage(id, s, 2);
            assert_eq!(error(), GL_NO_ERROR, "{what}");
            assert_eq!(parameter(s.0, GL_TEXTURE_IMMUTABLE_LEVELS), 2, "{what}");
            sub_image(id, block, s, 1, (0, 0, 0), 1);
            assert_eq!(error(), GL_NO_ERROR, "{what}: level 1");
            sub_image(id, block, s, 2, (0, 0, 0), 2);
            assert_eq!(error(), GL_INVALID_OPERATION, "{what}: level 2");
            delete(name);

            let name = new_texture(s.0);
            tex_storage(id, s, full_chain(s) + 1);
            assert_eq!(error(), GL_INVALID_OPERATION, "{what}: a level too many");
            assert_eq!(parameter(s.0, GL_TEXTURE_IMMUTABLE_FORMAT), 0, "{what}: a level too many");
            delete(name);
        }
    }
}

#[test]
fn an_immutable_texture_is_not_respecified() {
    let _g = context();
    for (fmt, id, block) in TEN {
        for s in SHAPES {
            let what = format!("{fmt} target 0x{:x} {}x{}x{}", s.0, s.1, s.2, s.3);
            let name = new_texture(s.0);
            tex_storage(id, s, 1);
            assert_eq!(error(), GL_NO_ERROR, "{what}");
            let before = (record(name), object(name).mem.gpu);
            image(id, block, s, 0);
            assert_eq!(error(), GL_INVALID_OPERATION, "{what}: glCompressedTexImage");
            tex_storage(id, s, 1);
            assert_eq!(error(), GL_INVALID_OPERATION, "{what}: glTexStorage again");
            /* a sub-image of another format of the same block size */
            let other = TEN.iter().find(|o| o.1 != id && o.2 == block).unwrap().1;
            sub_image(other, block, s, 0, (0, 0, 0), 5);
            assert_eq!(error(), GL_INVALID_OPERATION, "{what}: another format");
            assert_eq!((record(name), object(name).mem.gpu), before, "{what}: the texture changed");
            delete(name);
        }
    }
}

#[test]
fn a_3d_texture_takes_none_of_them() {
    let _g = context();
    for (fmt, id, _) in TEN {
        let name = new_texture(GL_TEXTURE_3D);
        tex_storage(id, (GL_TEXTURE_3D, 8, 8, 4), 1);
        assert_eq!(error(), GL_INVALID_OPERATION, "{fmt}");
        assert_eq!(parameter(GL_TEXTURE_3D, GL_TEXTURE_IMMUTABLE_FORMAT), 0, "{fmt}");
        assert!(object(name).mem.impl_.is_null(), "{fmt}: the refusal allocated");
        /* still mutable */
        tex_storage(GL_RGBA8, (GL_TEXTURE_3D, 8, 8, 4), 1);
        assert_eq!(error(), GL_NO_ERROR, "{fmt}: GL_RGBA8 after the refusal");
        delete(name);
    }
}

#[test]
fn etc1_has_no_immutable_storage() {
    let _g = context();
    for s in SHAPES {
        let name = new_texture(s.0);
        tex_storage(GL_ETC1_RGB8_OES, s, 1);
        assert_eq!(error(), GL_INVALID_ENUM, "target 0x{:x}", s.0);
        assert_eq!(parameter(s.0, GL_TEXTURE_IMMUTABLE_FORMAT), 0, "target 0x{:x}", s.0);
        delete(name);
    }
}
