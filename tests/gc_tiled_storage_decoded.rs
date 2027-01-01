// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the six formats the GL core decodes at
//! upload (R11, SIGNED_R11, RG11 and SIGNED_RG11 EAC; RGB8 and SRGB8
//! punch-through-alpha ETC2, docs/notes/etc2-eac.md) land in owned TILED
//! storage as tiles (issue #24, docs/notes/gc-tiled-storage.md).
//!
//! For each format on a 2D texture, a cube map and a 2D array, whose sizes
//! are not multiples of four, every level of the chain, face and layer is
//! uploaded (glCompressedTexImage2D / 3D), then sub-images are written into
//! level 0 and level 1 of the last face or layer
//! (glCompressedTexSubImage2D / 3D). After each step every texel, read
//! through the owned layout (`read_texels`), is the decoder's output
//! (`yakogl::gl::etc2`).
//!
//! The last case re-specifies a texture that was a render target, whose
//! storage the pixel engine left in B,G,R,A order, as a punch-through one.
//! Two more give a level of RGBA32UI storage (16 bytes a texel) an RG11 EAC
//! image (8 a texel), as a whole image and as a sub-image: the storage stays.
//!
//! What it cannot show: what the GPU samples (a board does).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_decoded
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{
    read_texels, GlesTextureBind, TexelRect, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_CUBE,
};
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlTexture};
use yakogl::gl::es3_formats::f32_to_half;
use yakogl::gl::etc2;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::GcKick;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_upload.rs) -------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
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
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    /* leaked, not freed: addresses keep counting up */
    // SAFETY: the caller passes a live descriptor; a freed one is cleared.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(_kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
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

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/* ---- the formats and what the decoder says -------------------------- */

#[derive(Clone, Copy, Debug)]
enum Fmt {
    R11,
    R11S,
    Rg11,
    Rg11S,
    Pt,
    PtSrgb,
}

const FORMATS: [(GLenum, Fmt); 6] = [
    (GL_COMPRESSED_R11_EAC, Fmt::R11),
    (GL_COMPRESSED_SIGNED_R11_EAC, Fmt::R11S),
    (GL_COMPRESSED_RG11_EAC, Fmt::Rg11),
    (GL_COMPRESSED_SIGNED_RG11_EAC, Fmt::Rg11S),
    (GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2, Fmt::Pt),
    (GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2, Fmt::PtSrgb),
];

impl Fmt {
    /// Bytes per 4x4 block, and per stored texel.
    fn block(self) -> usize {
        match self {
            Fmt::Rg11 | Fmt::Rg11S => 16,
            _ => 8,
        }
    }
    fn bpp(self) -> usize {
        match self {
            Fmt::R11 | Fmt::R11S => 2,
            Fmt::Rg11 | Fmt::Rg11S => 8,
            Fmt::Pt | Fmt::PtSrgb => 4,
        }
    }
    /// The w x h image `blocks` as the class stores it, rows back to back.
    fn decode(self, w: usize, h: usize, blocks: &[u8]) -> Vec<u8> {
        let half = |v: f32| f32_to_half(v).to_le_bytes();
        let unorm = |v: u16| half(f32::from(v) / 65535.0);
        let snorm = |v: i16| half((f32::from(v) / 32767.0).max(-1.0));
        let n = w * h;
        match self {
            Fmt::R11 => {
                let mut o = vec![0u16; n];
                assert!(etc2::decode_eac11_unsigned_image(w, h, 1, blocks, &mut o));
                o.iter().flat_map(|&v| unorm(v)).collect()
            }
            Fmt::R11S => {
                let mut o = vec![0i16; n];
                assert!(etc2::decode_eac11_signed_image(w, h, 1, blocks, &mut o));
                o.iter().flat_map(|&v| snorm(v)).collect()
            }
            Fmt::Rg11 => {
                let mut o = vec![0u16; n * 2];
                assert!(etc2::decode_eac11_unsigned_image(w, h, 2, blocks, &mut o));
                o.chunks(2).flat_map(|p| [unorm(p[0]), unorm(p[1]), [0, 0], half(1.0)].concat()).collect()
            }
            Fmt::Rg11S => {
                let mut o = vec![0i16; n * 2];
                assert!(etc2::decode_eac11_signed_image(w, h, 2, blocks, &mut o));
                o.chunks(2).flat_map(|p| [snorm(p[0]), snorm(p[1]), [0, 0], half(1.0)].concat()).collect()
            }
            Fmt::Pt | Fmt::PtSrgb => {
                let mut o = vec![0u8; n * 4];
                assert!(etc2::decode_rgb_image(w, h, blocks, true, &mut o));
                o
            }
        }
    }
}

/// The blocks of a w x h image from a seed: every bit pattern turns up.
fn blocks(f: Fmt, w: usize, h: usize, seed: u32) -> Vec<u8> {
    let mut s = seed.wrapping_mul(2_654_435_761).wrapping_add(0x9e37_79b9) | 1;
    (0..w.div_ceil(4) * h.div_ceil(4) * f.block())
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 11) as u8
        })
        .collect()
}

/* ---- the texture as GL core and back end know it --------------------- */

fn texture_object(name: GLuint) -> &'static GlTexture {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Texture, name).expect("a texture name");
    c.texture_object(slot).expect("a texture object")
}

fn gen_bind(target: GLenum) -> GLuint {
    let mut name = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(target, name);
    }
    name
}

/// Level `level`, layer `layer` of texture `name`, `w` x `h` texels of `bpp`
/// bytes, read through the owned layout.
fn read_back(name: GLuint, type_: u8, level: u32, layer: u32, (w, h): (usize, usize), bpp: usize) -> Vec<u8> {
    let t = texture_object(name);
    assert!(!t.mem.cpu.is_null(), "storage with a CPU view");
    let b = GlesTextureBind {
        format: t.texfmt,
        type_,
        layers: t.layers.max(1),
        base_gpu: t.mem.gpu,
        cpu: t.mem.cpu as *const c_void,
        width: t.width,
        height: t.height,
        bytes: t.mem.size as u32,
        mip_levels: t.chain_levels,
        owned: 1,
        ..GlesTextureBind::ZERO
    };
    let r = TexelRect { level: level as u8, layer, w: w as u32, h: h as u32, ..Default::default() };
    let mut out = vec![0u8; w * h * bpp];
    // SAFETY: room for the rectangle's rows.
    unsafe { read_texels(&b, &r, out.as_mut_ptr(), (w * bpp) as u32) };
    out
}

/* ---- the case -------------------------------------------------------- */

#[derive(Clone, Copy, Debug)]
enum Shape {
    /// 13x11.
    Flat,
    /// 13x13, six faces.
    Cube,
    /// 13x11, three layers.
    Array,
}

impl Shape {
    fn target(self) -> GLenum {
        match self {
            Shape::Flat => GL_TEXTURE_2D,
            Shape::Cube => GL_TEXTURE_CUBE_MAP,
            Shape::Array => GL_TEXTURE_2D_ARRAY,
        }
    }
    fn type_(self) -> u8 {
        match self {
            Shape::Flat => GLES_TEXTYPE_2D,
            Shape::Cube => GLES_TEXTYPE_CUBE,
            Shape::Array => GLES_TEXTYPE_2D_ARRAY,
        }
    }
    fn layers(self) -> u32 {
        match self {
            Shape::Flat => 1,
            Shape::Cube => 6,
            Shape::Array => 3,
        }
    }
    fn size(self, level: u32) -> (usize, usize) {
        let (w, h): (usize, usize) = match self {
            Shape::Cube => (13, 13),
            _ => (13, 11),
        };
        ((w >> level).max(1), (h >> level).max(1))
    }
}

/// Levels of a 13-texel chain.
const LEVELS: u32 = 4;

/// glCompressedTexImage of level `level`: one face, or every layer.
fn image(s: Shape, internal: GLenum, level: u32, layer: u32, (w, h): (usize, usize), data: &[u8]) {
    let (l, wi, hi, n) = (level as GLint, w as GLsizei, h as GLsizei, data.len() as GLsizei);
    // SAFETY: plain GL calls; `data` holds the images' blocks.
    unsafe {
        match s {
            Shape::Array => {
                let d = s.layers() as GLsizei;
                glCompressedTexImage3D(s.target(), l, internal, wi, hi, d, 0, n, data.as_ptr().cast());
            }
            Shape::Flat => glCompressedTexImage2D(s.target(), l, internal, wi, hi, 0, n, data.as_ptr().cast()),
            Shape::Cube => {
                let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer;
                glCompressedTexImage2D(face, l, internal, wi, hi, 0, n, data.as_ptr().cast());
            }
        }
    }
    no_error(&format!("{s:?} image of level {level}"));
}

/// glCompressedTexSubImage of the rectangle (x, y, w, h) of one layer.
fn sub_image(s: Shape, internal: GLenum, level: u32, layer: u32, r: (usize, usize, usize, usize), data: &[u8]) {
    let (l, n) = (level as GLint, data.len() as GLsizei);
    let (x, y, w, h) = (r.0 as GLint, r.1 as GLint, r.2 as GLsizei, r.3 as GLsizei);
    // SAFETY: plain GL calls; `data` holds the rectangle's blocks.
    unsafe {
        match s {
            Shape::Array => {
                let z = layer as GLint;
                glCompressedTexSubImage3D(s.target(), l, x, y, z, w, h, 1, internal, n, data.as_ptr().cast());
            }
            Shape::Flat => glCompressedTexSubImage2D(s.target(), l, x, y, w, h, internal, n, data.as_ptr().cast()),
            Shape::Cube => {
                let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer;
                glCompressedTexSubImage2D(face, l, x, y, w, h, internal, n, data.as_ptr().cast());
            }
        }
    }
    no_error(&format!("{s:?} sub-image of level {level} layer {layer}"));
}

/// Every texel of every level and layer is `want`'s.
fn check_all(name: GLuint, s: Shape, f: Fmt, want: &BTreeMap<(u32, u32), Vec<u8>>, what: &str) {
    for (&(level, layer), texels) in want {
        let (w, h) = s.size(level);
        let got = read_back(name, s.type_(), level, layer, (w, h), f.bpp());
        let wrong = got.chunks(f.bpp()).zip(texels.chunks(f.bpp())).position(|(a, b)| a != b);
        if let Some(i) = wrong {
            let (a, b) = (&got[i * f.bpp()..][..f.bpp()], &texels[i * f.bpp()..][..f.bpp()]);
            panic!(
                "{what}: {f:?} {s:?} level {level} layer {layer} texel ({}, {}) is {a:?}, the decoder's {b:?}",
                i % w,
                i / w
            );
        }
    }
}

fn run(s: Shape, internal: GLenum, f: Fmt) {
    let name = gen_bind(s.target());
    let mut want = BTreeMap::new();
    let mut seed = internal;
    for level in 0..LEVELS {
        let (w, h) = s.size(level);
        let mut all = Vec::new();
        for layer in 0..s.layers() {
            seed += 1;
            let data = blocks(f, w, h, seed);
            want.insert((level, layer), f.decode(w, h, &data));
            match s {
                Shape::Array => all.extend(data),
                _ => image(s, internal, level, layer, (w, h), &data),
            }
        }
        if !all.is_empty() {
            image(s, internal, level, 0, (w, h), &all);
        }
    }
    check_all(name, s, f, &want, "after the uploads");

    /* into the last face or layer: level 0 from (4, 4) to both edges, and
     * level 1's blocks right of x = 4 */
    let layer = s.layers() - 1;
    for (level, x, y) in [(0u32, 4usize, 4usize), (1, 4, 0)] {
        let (lw, lh) = s.size(level);
        let (w, h) = (lw - x, lh - y);
        seed += 1;
        let data = blocks(f, w, h, seed);
        let texels = f.decode(w, h, &data);
        let level_texels = want.get_mut(&(level, layer)).expect("an image");
        for row in 0..h {
            let at = ((y + row) * lw + x) * f.bpp();
            level_texels[at..at + w * f.bpp()].copy_from_slice(&texels[row * w * f.bpp()..][..w * f.bpp()]);
        }
        sub_image(s, internal, level, layer, (x, y, w, h), &data);
    }
    check_all(name, s, f, &want, "after the sub-images");
}

#[test]
fn a_2d_texture_holds_the_decoders_texels() {
    on_gc7000(|| {
        for (internal, f) in FORMATS {
            run(Shape::Flat, internal, f);
        }
    });
}

#[test]
fn a_cube_map_holds_the_decoders_texels_on_every_face() {
    on_gc7000(|| {
        for (internal, f) in FORMATS {
            run(Shape::Cube, internal, f);
        }
    });
}

#[test]
fn a_2d_array_holds_the_decoders_texels_in_every_layer() {
    on_gc7000(|| {
        for (internal, f) in FORMATS {
            run(Shape::Array, internal, f);
        }
    });
}

/// A texture that was rendered to keeps its storage, and its B,G,R,A order,
/// when a compressed image of the same size replaces it: the decoded texels
/// are written in that order, as an uploaded RGBA8 image is. Both classes of
/// RGBA8's bytes: RGBA8 (RGB8 punch-through) and SRGB8_ALPHA8 (its sRGB
/// twin).
#[test]
fn a_punch_through_image_in_a_former_render_target_keeps_the_storage_s_order() {
    former_render_target(GL_RGBA8, GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2, Fmt::Pt);
}

#[test]
fn an_srgb_punch_through_image_in_a_former_render_target_keeps_the_storage_s_order() {
    former_render_target(GL_SRGB8_ALPHA8, GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2, Fmt::PtSrgb);
}

fn former_render_target(target_format: GLenum, internal: GLenum, f: Fmt) {
    on_gc7000(|| {
        let name = gen_bind(GL_TEXTURE_2D);
        // SAFETY: plain GL calls; no texel data.
        unsafe {
            let level0 = target_format as GLint;
            glTexImage2D(GL_TEXTURE_2D, 0, level0, 13, 11, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
            let mut fb = 0;
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
            glClear(GL_COLOR_BUFFER_BIT);
            glFinish();
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
        no_error("render target");
        assert!(texture_object(name).pe_order, "the pixel engine wrote it");
        let data = blocks(f, 13, 11, 7);
        image(Shape::Flat, internal, 0, 0, (13, 11), &data);
        let mut want = f.decode(13, 11, &data);
        assert!(texture_object(name).pe_order, "the storage was kept, its order with it");
        want.chunks_mut(4).for_each(|p| p.swap(0, 2));
        assert_eq!(read_back(name, GLES_TEXTYPE_2D, 0, 0, (13, 11), 4), want);
    });
}

/* ---- storage that is not the class the decode lands in ---------------- */

/// An RGBA32UI image of level `level` of the bound 2D texture, `side` texels
/// square, no two texels alike. Returns its bytes.
fn rgba32ui_image(level: u32, side: usize) -> Vec<u8> {
    let texels: Vec<u32> = (0..side * side * 4).map(|i| 0x0100_0000 * (level + 1) + i as u32).collect();
    let (l, n) = (level as GLint, side as GLsizei);
    let internal = GL_RGBA32UI as GLint;
    // SAFETY: plain GL calls; `texels` holds the image.
    unsafe {
        let data = texels.as_ptr().cast();
        glTexImage2D(GL_TEXTURE_2D, l, internal, n, n, 0, GL_RGBA_INTEGER, GL_UNSIGNED_INT, data);
    }
    no_error("RGBA32UI image");
    texels.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// An RG11 EAC image over level 1 of an RGBA32UI chain.
#[test]
fn an_rg11_image_over_an_rgba32ui_chain_leaves_the_storage() {
    on_gc7000(|| {
        let name = gen_bind(GL_TEXTURE_2D);
        let level0 = rgba32ui_image(0, 16);
        let level1 = rgba32ui_image(1, 8);
        let data = blocks(Fmt::Rg11, 8, 8, 1);
        image(Shape::Flat, GL_COMPRESSED_RG11_EAC, 1, 0, (8, 8), &data);
        assert_eq!(read_back(name, GLES_TEXTYPE_2D, 0, 0, (16, 16), 16), level0, "level 0");
        assert_eq!(read_back(name, GLES_TEXTYPE_2D, 1, 0, (8, 8), 16), level1, "level 1");
    });
}

/// Level 0 is undefined: an RGBA32UI level 1 lays the storage out, an RG11
/// EAC level 2 then names the texture's compressed format, and a sub-image of
/// that format is accepted for level 1.
#[test]
fn an_rg11_sub_image_over_an_rgba32ui_level_leaves_the_storage() {
    on_gc7000(|| {
        let name = gen_bind(GL_TEXTURE_2D);
        let level1 = rgba32ui_image(1, 8);
        image(Shape::Flat, GL_COMPRESSED_RG11_EAC, 2, 0, (4, 4), &blocks(Fmt::Rg11, 4, 4, 2));
        let data = blocks(Fmt::Rg11, 8, 8, 3);
        sub_image(Shape::Flat, GL_COMPRESSED_RG11_EAC, 1, 0, (0, 0, 8, 8), &data);
        assert_eq!(read_back(name, GLES_TEXTYPE_2D, 1, 0, (8, 8), 16), level1);
    });
}
