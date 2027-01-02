// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only, not measured on a board):
//! blits and glReadPixels that read a cube face, a 2D array layer or a 3D
//! slice of owned tiled storage take the right texels, for every ES 3.0
//! colour-renderable format (issue #24, docs/notes/gc-tiled-storage.md).
//! The source side of tests/gc_tiled_storage_copy_sweep.rs, whose helpers
//! are copied here.
//!
//! For each format a cube, a 2D array and a 3D texture are filled with
//! texels that differ by position, layer and level. One face, layer or
//! slice of level 0 and one of level 1 is the read framebuffer, and
//!
//! - glBlitFramebuffer (NEAREST) copies the whole level, then a rectangle
//!   off a tile boundary in source and destination, into a 2D texture of the
//!   same format that already holds other texels;
//! - glReadPixels reads the whole level and an off-tile rectangle, in the
//!   pairs ES 3.0 4.3.2 allows: RGBA/UNSIGNED_BYTE, and for RGB10_A2 also
//!   the packed word; RGBA_INTEGER with INT or UNSIGNED_INT for integers.
//!
//! Both textures' storage is checked texel by texel at positions this file
//! computes (Mesa's `setup_miptree` with 16x4 padding, 4x4 tiles, 128-bit
//! texels in two planes); no layout code of the library is called. The source
//! is checked after its upload and again after the blits.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_blit_source_sweep
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};

/* ---- the stand-in OSAL ---------------------------------------------------- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    faults: Vec<String>,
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
        p.allocs.insert(gpu, Alloc { mem });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            p.faults.push(format!("submit with magic 0x{:x}", k.magic));
            return -22;
        }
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
fn on_gc7000<R>(case: impl FnOnce() -> R) -> R {
    // SAFETY: the caller holds SERIAL; the tables are statics.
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
    let faults = with_platform(|p| {
        /* leaked, not freed: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    let r = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
    r
}

/* ---- the formats ---------------------------------------------------------- */

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Unorm,
    Int,
    Uint,
}

/// One colour-renderable format: its upload pair, the channels it has and
/// their widths.
#[derive(Clone, Copy)]
struct Fmt {
    name: &'static str,
    internal: GLenum,
    format: GLenum,
    type_: GLenum,
    class: Class,
    bits: [u32; 4],
    srgb: bool,
}

const fn fm(name: &'static str, internal: GLenum, format: GLenum, type_: GLenum, class: Class, bits: [u32; 4]) -> Fmt {
    Fmt { name, internal, format, type_, class, bits, srgb: matches!(internal, GL_SRGB8_ALPHA8) }
}

/// ES 3.0.6 table 3.13's colour-renderable formats.
fn formats() -> Vec<Fmt> {
    use Class::{Int, Uint, Unorm};
    const U8: GLenum = GL_UNSIGNED_BYTE;
    const S8: GLenum = GL_BYTE;
    const U16: GLenum = GL_UNSIGNED_SHORT;
    const S16: GLenum = GL_SHORT;
    const U32: GLenum = GL_UNSIGNED_INT;
    const S32: GLenum = GL_INT;
    const W: GLenum = GL_UNSIGNED_INT_2_10_10_10_REV;
    const RI: GLenum = GL_RED_INTEGER;
    const GI: GLenum = GL_RG_INTEGER;
    const AI: GLenum = GL_RGBA_INTEGER;
    vec![
        fm("R8", GL_R8, GL_RED, U8, Unorm, [8, 0, 0, 0]),
        fm("RG8", GL_RG8, GL_RG, U8, Unorm, [8, 8, 0, 0]),
        fm("RGB8", GL_RGB8, GL_RGB, U8, Unorm, [8, 8, 8, 0]),
        fm("RGB565", GL_RGB565, GL_RGB, GL_UNSIGNED_SHORT_5_6_5, Unorm, [5, 6, 5, 0]),
        fm("RGBA4", GL_RGBA4, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4, Unorm, [4, 4, 4, 4]),
        fm("RGB5_A1", GL_RGB5_A1, GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1, Unorm, [5, 5, 5, 1]),
        fm("RGBA8", GL_RGBA8, GL_RGBA, U8, Unorm, [8, 8, 8, 8]),
        fm("SRGB8_ALPHA8", GL_SRGB8_ALPHA8, GL_RGBA, U8, Unorm, [8, 8, 8, 8]),
        fm("RGB10_A2", GL_RGB10_A2, GL_RGBA, W, Unorm, [10, 10, 10, 2]),
        fm("RGB10_A2UI", GL_RGB10_A2UI, AI, W, Uint, [10, 10, 10, 2]),
        fm("R8UI", GL_R8UI, RI, U8, Uint, [8, 0, 0, 0]),
        fm("R8I", GL_R8I, RI, S8, Int, [8, 0, 0, 0]),
        fm("R16UI", GL_R16UI, RI, U16, Uint, [16, 0, 0, 0]),
        fm("R16I", GL_R16I, RI, S16, Int, [16, 0, 0, 0]),
        fm("R32UI", GL_R32UI, RI, U32, Uint, [32, 0, 0, 0]),
        fm("R32I", GL_R32I, RI, S32, Int, [32, 0, 0, 0]),
        fm("RG8UI", GL_RG8UI, GI, U8, Uint, [8, 8, 0, 0]),
        fm("RG8I", GL_RG8I, GI, S8, Int, [8, 8, 0, 0]),
        fm("RG16UI", GL_RG16UI, GI, U16, Uint, [16, 16, 0, 0]),
        fm("RG16I", GL_RG16I, GI, S16, Int, [16, 16, 0, 0]),
        fm("RG32UI", GL_RG32UI, GI, U32, Uint, [32, 32, 0, 0]),
        fm("RG32I", GL_RG32I, GI, S32, Int, [32, 32, 0, 0]),
        fm("RGBA8UI", GL_RGBA8UI, AI, U8, Uint, [8, 8, 8, 8]),
        fm("RGBA8I", GL_RGBA8I, AI, S8, Int, [8, 8, 8, 8]),
        fm("RGBA16UI", GL_RGBA16UI, AI, U16, Uint, [16, 16, 16, 16]),
        fm("RGBA16I", GL_RGBA16I, AI, S16, Int, [16, 16, 16, 16]),
        fm("RGBA32UI", GL_RGBA32UI, AI, U32, Uint, [32, 32, 32, 32]),
        fm("RGBA32I", GL_RGBA32I, AI, S32, Int, [32, 32, 32, 32]),
    ]
}

impl Fmt {
    fn channels(&self) -> usize {
        self.bits.iter().filter(|&&b| b != 0).count()
    }
}

/// A unorm field of `bits` bits as the byte of an RGBA8 store.
fn expand(v: u32, bits: u32) -> u8 {
    let max = (1u32 << bits) - 1;
    ((v * 255 + max / 2) / max) as u8
}

/// Is `v`'s byte the same by rounding and by bit replication (so that the
/// expected store does not depend on which the upload uses)?
fn exact_field(v: u32, bits: u32) -> bool {
    let mut r = v << (8 - bits);
    let mut s = bits;
    while s < 8 {
        r |= r >> s;
        s *= 2;
    }
    r == u32::from(expand(v, bits))
}

/// A texel's four channel values (a signed one sign-extended), 0 where the
/// format lacks the channel; different for every (salt, level, layer, x, y).
fn logical(f: &Fmt, salt: u32, l: u32, layer: u32, x: u32, y: u32) -> [u32; 4] {
    core::array::from_fn(|ch| {
        let bits = f.bits[ch];
        if bits == 0 {
            return 0;
        }
        let mut h = u64::from(salt) << 40
            | u64::from(l) << 32
            | u64::from(layer) << 24
            | u64::from(y) << 12
            | u64::from(x) << 2
            | ch as u64;
        h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let h = (h ^ (h >> 31)) as u32;
        match f.class {
            Class::Unorm if bits < 8 && !f.srgb => {
                let ok: Vec<u32> = (0..1 << bits).filter(|&v| exact_field(v, bits)).collect();
                ok[h as usize % ok.len()]
            }
            Class::Int if bits < 32 => (((h << (32 - bits)) as i32) >> (32 - bits)) as u32,
            _ if bits < 32 => h & ((1 << bits) - 1),
            _ => h,
        }
    })
}

/// The bytes the application uploads for a texel.
fn client(f: &Fmt, v: [u32; 4]) -> Vec<u8> {
    let packed = |w: u32, n: usize| w.to_le_bytes()[..n].to_vec();
    match f.type_ {
        GL_UNSIGNED_SHORT_5_6_5 => packed(v[0] << 11 | v[1] << 5 | v[2], 2),
        GL_UNSIGNED_SHORT_4_4_4_4 => packed(v[0] << 12 | v[1] << 8 | v[2] << 4 | v[3], 2),
        GL_UNSIGNED_SHORT_5_5_5_1 => packed(v[0] << 11 | v[1] << 6 | v[2] << 1 | v[3], 2),
        GL_UNSIGNED_INT_2_10_10_10_REV => packed(v[0] | v[1] << 10 | v[2] << 20 | v[3] << 30, 4),
        _ => (0..f.channels()).flat_map(|c| packed(v[c], f.bits[c] as usize / 8)).collect(),
    }
}

/// How a storage class keeps a texel.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Store {
    /// R, G, B, A bytes.
    Rgba8,
    /// The 10/10/10/2 word.
    Word1010102,
    /// `n` integer channels of `bytes` bytes.
    Int(usize, usize),
}

impl Store {
    fn of(texfmt: u8) -> Option<Store> {
        Some(match texfmt {
            GLES_TEXFMT_RGBA8 | GLES_TEXFMT_SRGB8_A8 => Store::Rgba8,
            GLES_TEXFMT_RGB10A2 | GLES_TEXFMT_RGB10A2UI => Store::Word1010102,
            GLES_TEXFMT_R8UI | GLES_TEXFMT_R8I => Store::Int(1, 1),
            GLES_TEXFMT_RG8UI | GLES_TEXFMT_RG8I => Store::Int(2, 1),
            GLES_TEXFMT_RGBA8UI | GLES_TEXFMT_RGBA8I => Store::Int(4, 1),
            GLES_TEXFMT_R16UI | GLES_TEXFMT_R16I => Store::Int(1, 2),
            GLES_TEXFMT_RG16UI | GLES_TEXFMT_RG16I => Store::Int(2, 2),
            GLES_TEXFMT_RGBA16UI | GLES_TEXFMT_RGBA16I => Store::Int(4, 2),
            GLES_TEXFMT_R32UI | GLES_TEXFMT_R32I => Store::Int(1, 4),
            GLES_TEXFMT_RG32UI | GLES_TEXFMT_RG32I => Store::Int(2, 4),
            GLES_TEXFMT_RGBA32UI | GLES_TEXFMT_RGBA32I => Store::Int(4, 4),
            _ => return None,
        })
    }

    fn bpp(self) -> usize {
        match self {
            Store::Rgba8 | Store::Word1010102 => 4,
            Store::Int(n, b) => n * b,
        }
    }

    /// The bytes that keep the texel `v` of format `f`: the channels the
    /// format lacks read 0, 0, 1 (ES 3.0 table 3.11).
    fn bytes(self, f: &Fmt, v: [u32; 4]) -> Vec<u8> {
        let v: [u32; 4] = core::array::from_fn(|c| if f.bits[c] != 0 { v[c] } else { u32::from(c == 3) });
        match self {
            Store::Rgba8 => (0..4)
                .map(|c| match f.bits[c] {
                    0 => v[c] as u8 * 255,
                    b => expand(v[c], b),
                })
                .collect(),
            Store::Word1010102 => (v[0] | v[1] << 10 | v[2] << 20 | v[3] << 30).to_le_bytes().to_vec(),
            Store::Int(n, b) => (0..n).flat_map(|c| v[c].to_le_bytes()[..b].to_vec()).collect(),
        }
    }
}
/* ---- textures and their storage ------------------------------------------- */

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Flat,
    Cube,
    Array,
    Volume,
}

/// The kinds a blit or read takes its source from.
const SOURCES: [Kind; 3] = [Kind::Cube, Kind::Array, Kind::Volume];

impl Kind {
    fn target(self) -> GLenum {
        match self {
            Kind::Flat => GL_TEXTURE_2D,
            Kind::Cube => GL_TEXTURE_CUBE_MAP,
            Kind::Array => GL_TEXTURE_2D_ARRAY,
            Kind::Volume => GL_TEXTURE_3D,
        }
    }

    /// Level 0's width, height and faces, layers or slices. The 2D one is
    /// the destination, larger than every source.
    fn size(self) -> (u32, u32, u32) {
        match self {
            Kind::Flat => (37, 27, 1),
            Kind::Cube => (21, 21, 6),
            Kind::Array => (19, 13, 3),
            Kind::Volume => (19, 13, 5),
        }
    }

    /// The face, layer or slice read at level 0 and at level 1.
    fn layers_read(self) -> [u32; 2] {
        match self {
            Kind::Flat => [0, 0],
            Kind::Cube => [3, 4],
            Kind::Array => [1, 2],
            Kind::Volume => [3, 1],
        }
    }

    fn levels(self) -> u32 {
        let (w, h, d) = self.size();
        w.max(h).max(if self == Kind::Volume { d } else { 1 }).ilog2() + 1
    }

    /// Width, height and layers of level `l`.
    fn level(self, l: u32) -> (u32, u32, u32) {
        let (w, h, d) = self.size();
        let half = |v: u32| (v >> l).max(1);
        (half(w), half(h), if self == Kind::Volume { half(d) } else { d })
    }
}

/// The logical texels every (level, layer) must hold, rows packed.
type Want = BTreeMap<(u32, u32), Vec<[u32; 4]>>;

/// A texture under test and what it must hold.
struct Tex {
    f: Fmt,
    d: Kind,
    name: GLuint,
    want: Want,
}

fn gl_error() -> Result<(), String> {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    if e == GL_NO_ERROR {
        Ok(())
    } else {
        // SAFETY: as above; the rest of the queue is dropped.
        while unsafe { glGetError() } != GL_NO_ERROR {}
        Err(format!("GL error 0x{e:x}"))
    }
}

fn level_texels(f: &Fmt, salt: u32, l: u32, layer: u32, w: u32, h: u32) -> Vec<[u32; 4]> {
    (0..h).flat_map(|y| (0..w).map(move |x| logical(f, salt, l, layer, x, y))).collect()
}

fn client_image(f: &Fmt, texels: &[[u32; 4]]) -> Vec<u8> {
    texels.iter().flat_map(|&v| client(f, v)).collect()
}

/// A new texture of `f` and `d` with every level uploaded from images of
/// `salt`.
fn texture(f: Fmt, d: Kind, salt: u32) -> Result<Tex, String> {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(d.target(), name);
    }
    let mut want = Want::new();
    for l in 0..d.levels() {
        let (w, h, layers) = d.level(l);
        let images: Vec<Vec<[u32; 4]>> = (0..layers).map(|k| level_texels(&f, salt, l, k, w, h)).collect();
        let (li, wi, hi, internal) = (l as GLint, w as GLsizei, h as GLsizei, f.internal as GLint);
        // SAFETY: plain GL calls; each buffer holds its image's texels.
        unsafe {
            match d {
                Kind::Flat | Kind::Cube => {
                    for (k, image) in images.iter().enumerate() {
                        let target =
                            if d == Kind::Flat { GL_TEXTURE_2D } else { GL_TEXTURE_CUBE_MAP_POSITIVE_X + k as GLenum };
                        let px = client_image(&f, image);
                        glTexImage2D(target, li, internal, wi, hi, 0, f.format, f.type_, px.as_ptr().cast());
                    }
                }
                Kind::Array | Kind::Volume => {
                    let px: Vec<u8> = images.iter().flat_map(|i| client_image(&f, i)).collect();
                    let n = layers as GLsizei;
                    glTexImage3D(d.target(), li, internal, wi, hi, n, 0, f.format, f.type_, px.as_ptr().cast());
                }
            }
        }
        gl_error().map_err(|e| format!("upload of level {l}: {e}"))?;
        for (k, image) in images.into_iter().enumerate() {
            want.insert((l, k as u32), image);
        }
    }
    Ok(Tex { f, d, name, want })
}

/// The texture record of `name`: its storage's bytes, GPU address and class.
fn storage(name: GLuint) -> (Vec<u8>, u64, u8) {
    // SAFETY: a plain GL call (the copy below must see finished work).
    unsafe { glFinish() };
    let c = yakogl::gl::context::current().expect("a current context");
    let slot = yakogl::gl::names::slot_of(c, yakogl::gl::names::Kind::Texture, name).expect("a texture name");
    let t = &c.objs_ref().textures[slot as usize];
    assert!(!t.mem.cpu.is_null(), "no CPU view");
    // SAFETY: the allocation holds `mem.size` bytes at `mem.cpu`.
    let bytes = unsafe { core::slice::from_raw_parts(t.mem.cpu as *const u8, t.mem.size) }.to_vec();
    (bytes, t.mem.gpu, t.texfmt)
}

/// One level's place in the tiled resource, computed from the sizes alone:
/// 16x4 padding, 4x4 tiles, a 128-bit level as two 8-byte planes, levels on
/// 64 bytes, a 3D level's slices one after another.
#[derive(Clone, Copy)]
struct Place {
    off: usize,
    /// Padded width in texels.
    pw: usize,
    /// Bytes of one layer of one plane.
    layer: usize,
    layers: usize,
    plane_bpp: usize,
}

fn place(d: Kind, bpp: usize, l: u32) -> Place {
    let plane_bpp = bpp.min(8);
    let mut off = 0usize;
    for i in 0..=l {
        let (w, h, layers) = d.level(i);
        let (pw, ph) = ((w as usize).next_multiple_of(16), (h as usize).next_multiple_of(4));
        let layer = pw * ph * plane_bpp;
        let planes = bpp / plane_bpp;
        if i == l {
            return Place { off, pw, layer, layers: layers as usize, plane_bpp };
        }
        off += if d == Kind::Volume {
            (layer * planes).next_multiple_of(64) * layers as usize
        } else {
            (layer * planes * layers as usize).next_multiple_of(64)
        };
    }
    unreachable!()
}

/// The stored bytes of texel (x, y) of layer `k` of level `l`.
fn stored(bytes: &[u8], d: Kind, bpp: usize, l: u32, k: u32, x: u32, y: u32) -> Vec<u8> {
    let p = place(d, bpp, l);
    let (x, y) = (x as usize, y as usize);
    let at = ((y / 4) * (p.pw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4;
    let first = p.off + k as usize * p.layer + at * p.plane_bpp;
    let mut out = bytes[first..first + p.plane_bpp].to_vec();
    if bpp > p.plane_bpp {
        let second = first + p.layers * p.layer;
        out.extend_from_slice(&bytes[second..second + p.plane_bpp]);
    }
    out
}

/// Every texel of every level and layer in `t.want` against the storage;
/// the first difference and how many there are.
fn verify(t: &Tex) -> Result<(), String> {
    let (bytes, _, texfmt) = storage(t.name);
    let store = Store::of(texfmt).ok_or_else(|| format!("stored in unexpected class {texfmt}"))?;
    let (mut first, mut n) = (None, 0usize);
    for (&(l, k), want) in &t.want {
        let (w, _, _) = t.d.level(l);
        for (i, &v) in want.iter().enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            let got = stored(&bytes, t.d, store.bpp(), l, k, x, y);
            let expected = store.bytes(&t.f, v);
            if got != expected {
                n += 1;
                first.get_or_insert_with(|| {
                    format!("level {l} layer {k} texel ({x}, {y}): got {got:02x?}, want {expected:02x?}")
                });
            }
        }
    }
    match first {
        None => Ok(()),
        Some(s) => Err(format!("{s} ({n} texels differ, stored {store:?})")),
    }
}

/// Attach layer `k` of level `l` of `name` to the framebuffer bound at
/// `point` and check it.
fn attach(point: GLenum, d: Kind, name: GLuint, l: u32, k: u32) -> Result<(), String> {
    let li = l as GLint;
    // SAFETY: plain GL calls.
    let status = unsafe {
        match d {
            Kind::Flat => glFramebufferTexture2D(point, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, li),
            Kind::Cube => {
                glFramebufferTexture2D(point, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP_POSITIVE_X + k, name, li)
            }
            _ => glFramebufferTextureLayer(point, GL_COLOR_ATTACHMENT0, name, li, k as GLint),
        }
        glCheckFramebufferStatus(point)
    };
    gl_error().map_err(|e| format!("attach: {e}"))?;
    if status != GL_FRAMEBUFFER_COMPLETE {
        return Err(format!("framebuffer incomplete 0x{status:x}"));
    }
    Ok(())
}

/* ---- blits and reads ------------------------------------------------------- */

/// `size` texels from `src` of the attached level into `dst` of the
/// destination, or into the client's buffer.
#[derive(Clone, Copy)]
struct Rect {
    src: (u32, u32),
    dst: (u32, u32),
    size: (u32, u32),
}

/// The whole of level `l` of `d`, then a rectangle whose corners are off the
/// 4x4 tiles in source and destination.
fn rects(d: Kind, l: u32) -> [Rect; 2] {
    let (w, h, _) = d.level(l);
    let off = if l == 0 {
        Rect { src: (5, 2), dst: (11, 9), size: (7, 9) }
    } else {
        Rect { src: (1, 3), dst: (18, 6), size: (w - 2, h - 4) }
    };
    [Rect { src: (0, 0), dst: (0, 0), size: (w, h) }, off]
}

/// The source of kind `d`, its upload checked, and a framebuffer bound at
/// GL_READ_FRAMEBUFFER for its attachments.
fn source(f: Fmt, d: Kind) -> Result<Tex, String> {
    let t = texture(f, d, 1)?;
    verify(&t).map_err(|e| format!("source upload: {e}"))?;
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
    }
    Ok(t)
}

/// Both levels' attachments of the source blitted into level 0 of a 2D
/// texture, every texel of which is checked after each blit.
fn blit_case(f: Fmt, d: Kind) -> Result<(), String> {
    let src = source(f, d)?;
    let mut dst = texture(f, Kind::Flat, 2)?;
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fb);
    }
    attach(GL_DRAW_FRAMEBUFFER, Kind::Flat, dst.name, 0, 0).map_err(|e| format!("destination: {e}"))?;
    let (dw, _, _) = Kind::Flat.level(0);
    for (l, k) in [0, 1].into_iter().zip(d.layers_read()) {
        attach(GL_READ_FRAMEBUFFER, d, src.name, l, k)?;
        let (lw, _, _) = d.level(l);
        for r in rects(d, l) {
            let (sx, sy, dx, dy) = (r.src.0 as GLint, r.src.1 as GLint, r.dst.0 as GLint, r.dst.1 as GLint);
            let (w, h) = (r.size.0 as GLint, r.size.1 as GLint);
            let what = format!("level {l} layer {k}, {w}x{h} from ({sx}, {sy}) to ({dx}, {dy})");
            // SAFETY: a plain GL call.
            unsafe {
                glBlitFramebuffer(sx, sy, sx + w, sy + h, dx, dy, dx + w, dy + h, GL_COLOR_BUFFER_BIT, GL_NEAREST);
            }
            gl_error().map_err(|e| format!("{what}: {e}"))?;
            let from = &src.want[&(l, k)];
            let to = dst.want.get_mut(&(0, 0)).expect("level 0");
            for j in 0..r.size.1 {
                for i in 0..r.size.0 {
                    to[((r.dst.1 + j) * dw + r.dst.0 + i) as usize] = from[((r.src.1 + j) * lw + r.src.0 + i) as usize];
                }
            }
            verify(&dst).map_err(|e| format!("{what}: destination: {e}"))?;
        }
    }
    verify(&src).map_err(|e| format!("the blits changed the source: {e}"))
}

/// The glReadPixels pairs ES 3.0 4.3.2 allows for a buffer of `f`.
fn read_pairs(f: &Fmt) -> Vec<(GLenum, GLenum)> {
    match f.class {
        Class::Int => vec![(GL_RGBA_INTEGER, GL_INT)],
        Class::Uint => vec![(GL_RGBA_INTEGER, GL_UNSIGNED_INT)],
        Class::Unorm if f.internal == GL_RGB10_A2 => {
            vec![(GL_RGBA, GL_UNSIGNED_BYTE), (GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV)]
        }
        Class::Unorm => vec![(GL_RGBA, GL_UNSIGNED_BYTE)],
    }
}

/// The bytes glReadPixels hands out for the texel `v` of format `f`: a
/// channel the format lacks is 0, 0, 1 (an sRGB texel's bytes as stored).
fn read_back(f: &Fmt, type_: GLenum, v: [u32; 4]) -> Vec<u8> {
    let full = |c: usize| if f.bits[c] != 0 { v[c] } else { u32::from(c == 3) };
    match type_ {
        GL_INT | GL_UNSIGNED_INT => (0..4).flat_map(|c| full(c).to_le_bytes()).collect(),
        GL_UNSIGNED_INT_2_10_10_10_REV => client(f, v),
        _ => (0..4)
            .map(|c| match f.bits[c] {
                0 => u8::from(c == 3) * 255,
                b => expand(v[c], b),
            })
            .collect(),
    }
}

/// Both levels' attachments of the source read by glReadPixels.
fn read_case(f: Fmt, d: Kind) -> Result<(), String> {
    const FILL: u8 = 0x9c;
    let src = source(f, d)?;
    for (l, k) in [0, 1].into_iter().zip(d.layers_read()) {
        attach(GL_READ_FRAMEBUFFER, d, src.name, l, k)?;
        let (lw, _, _) = d.level(l);
        for r in rects(d, l) {
            for (format, type_) in read_pairs(&f) {
                let (x, y) = (r.src.0 as GLint, r.src.1 as GLint);
                let (w, h) = (r.size.0, r.size.1);
                let what = format!("level {l} layer {k}, {w}x{h} at ({x}, {y}) as 0x{type_:x}");
                let bpp = if matches!(type_, GL_INT | GL_UNSIGNED_INT) { 16 } else { 4 };
                let len = (w * h) as usize * bpp;
                /* 16 bytes past the rows, which must stay as they are */
                let mut got = vec![FILL; len + 16];
                // SAFETY: `got` holds h rows of w pixels of `bpp` bytes.
                unsafe { glReadPixels(x, y, w as GLsizei, h as GLsizei, format, type_, got.as_mut_ptr().cast()) };
                gl_error().map_err(|e| format!("{what}: {e}"))?;
                if got[len..].iter().any(|&b| b != FILL) {
                    return Err(format!("{what}: wrote past the rectangle's rows"));
                }
                for (i, px) in got[..len].chunks_exact(bpp).enumerate() {
                    let (i, j) = (i as u32 % w, i as u32 / w);
                    let v = src.want[&(l, k)][((r.src.1 + j) * lw + r.src.0 + i) as usize];
                    let expected = read_back(&f, type_, v);
                    if px != expected {
                        return Err(format!("{what}: pixel ({i}, {j}): got {px:02x?}, want {expected:02x?}"));
                    }
                }
            }
        }
    }
    Ok(())
}

/* ---- running the table ----------------------------------------------------- */

/// Run `case` for every (format, source kind); every failure is listed.
fn sweep(path: &str, case: impl Fn(Fmt, Kind) -> Result<(), String>) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut failed = Vec::new();
    for (f, d) in table() {
        if let Err(e) = on_gc7000(|| case(f, d)) {
            failed.push(format!("{path} / {} / {d:?}: {e}", f.name));
        }
    }
    assert!(failed.is_empty(), "{} cases failed:\n{}", failed.len(), failed.join("\n"));
}

fn table() -> Vec<(Fmt, Kind)> {
    formats().into_iter().flat_map(|f| SOURCES.into_iter().map(move |d| (f, d))).collect()
}

#[test]
fn blit_from_a_face_layer_or_slice() {
    sweep("glBlitFramebuffer", blit_case);
}

#[test]
fn read_pixels_of_a_face_layer_or_slice() {
    sweep("glReadPixels", read_case);
}
