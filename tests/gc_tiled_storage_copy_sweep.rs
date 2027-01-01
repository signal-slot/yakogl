// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only, not measured on a board):
//! copies, blits and generated mipmaps land in the right tile positions of
//! owned tiled storage, for every ES 3.0 colour-renderable format (issue #24,
//! docs/notes/gc-tiled-storage.md).
//!
//! A table of formats crossed with destinations (a 2D level, a cube face, a
//! 2D array layer, a 3D slice):
//!
//! - glCopyTexImage2D (2D, cube face; levels 0 and 1, a source rectangle off
//!   a tile boundary);
//! - glCopyTexSubImage2D and glCopyTexSubImage3D: a whole level, then
//!   rectangles off a tile boundary in source and destination at levels 0
//!   and 1;
//! - glBlitFramebuffer, single-sampled colour, NEAREST, the same rectangles;
//! - glGenerateMipmap (the filterable formats; non-power-of-two sizes).
//!
//! Every path but one runs on the CPU and is checked texel by texel: every
//! texel of every level and layer is read out of the storage's bytes at
//! positions this file computes (Mesa's `setup_miptree` with 16x4 padding,
//! 4x4 tiles, 128-bit texels in two planes); no layout code of the library is
//! called. The exception is glGenerateMipmap of a 2D texture held as RGBA8,
//! whose chain the GPU draws and the host does not execute: that one is
//! checked by the STATE WORDS of each level's draw only (target address,
//! PE_COLOR_STRIDE, tiled SINGLE_BUFFER, viewport, the source descriptor's
//! address, TILED addressing and stride), with level 0's texels unchanged.
//!
//! A case that fails for a recorded reason is in [`KNOWN`]: it is reported,
//! not asserted; once it passes, the test fails until the entry is removed.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_copy_sweep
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
use yakogl::vivante::regs::*;

/* ---- known failures ------------------------------------------------------ */

struct Known {
    name: &'static str,
    paths: &'static [&'static str],
    formats: &'static [&'static str],
    /// What the failure must say: any other failure of the same case is not
    /// this one.
    error: &'static str,
    cause: &'static str,
}

const KNOWN: &[Known] = &[Known {
    name: "int-copy-refused",
    paths: &["glCopyTexImage2D", "glCopyTexSubImage2D", "glCopyTexSubImage3D"],
    formats: &[
        "RGB10_A2UI",
        "R8UI",
        "R8I",
        "R16UI",
        "R16I",
        "R32UI",
        "R32I",
        "RG8UI",
        "RG8I",
        "RG16UI",
        "RG16I",
        "RG32UI",
        "RG32I",
        "RGBA8UI",
        "RGBA8I",
        "RGBA16UI",
        "RGBA16I",
        "RGBA32UI",
        "RGBA32I",
    ],
    error: "GL error 0x502",
    cause: "gl/texture.rs es3_copy_compatible answers false for every integer format",
}];

/* ---- the stand-in OSAL ---------------------------------------------------- */

/// The registers a submitted draw had, and slot 0's descriptor at submit.
struct Draw {
    state: BTreeMap<u32, u32>,
    desc0: Option<Vec<u32>>,
}

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    draws: Vec<Draw>,
    faults: Vec<String>,
}

impl Platform {
    /// `n` bytes at GPU address `gpu`, if one live allocation holds them all.
    fn words(&self, gpu: u64, n: usize) -> Option<Vec<u32>> {
        let (base, a) = self.allocs.range(..=gpu).next_back()?;
        let off = (gpu - base) as usize;
        if off + n > a.size || !off.is_multiple_of(4) {
            return None;
        }
        // SAFETY: inside the allocation (checked just above).
        Some(unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u32).add(off / 4), n / 4) }.to_vec())
    }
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
        p.allocs.insert(gpu, Alloc { mem, size });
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

/// Every DRAW_INSTANCED of a stream with the registers written before it.
fn draws_of(p: &Platform, words: &[u32]) -> Vec<Draw> {
    let mut state = BTreeMap::new();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for n in 0..count {
                    if let Some(v) = words.get(i + 1 + n) {
                        state.insert(base + 4 * n as u32, *v);
                    }
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => {
                let desc0 = state.get(&nte_descriptor_addr(0)).and_then(|&a| p.words(u64::from(a), GC_TEXDESC_BYTES));
                out.push(Draw { state: state.clone(), desc0 });
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    out
}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        let stream = p.words(k.stream_gpu, k.stream_bytes as usize);
        let Some(stream) = stream.filter(|_| k.magic == GC_KICK_MAGIC) else {
            p.faults.push("a kick with no stream or a wrong magic".to_string());
            return -22;
        };
        let draws = draws_of(p, &stream);
        p.draws.extend(draws);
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
        p.draws.clear();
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
    /// Colour-renderable and filterable: glGenerateMipmap takes it.
    filterable: bool,
}

const fn fm(name: &'static str, internal: GLenum, format: GLenum, type_: GLenum, class: Class, bits: [u32; 4]) -> Fmt {
    let filterable = matches!(class, Class::Unorm) && !matches!(internal, GL_RGB10_A2UI);
    Fmt { name, internal, format, type_, class, bits, srgb: matches!(internal, GL_SRGB8_ALPHA8), filterable }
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
enum Dest {
    Flat,
    Cube,
    Array,
    Volume,
}

const DESTS: [Dest; 4] = [Dest::Flat, Dest::Cube, Dest::Array, Dest::Volume];

impl Dest {
    fn target(self) -> GLenum {
        match self {
            Dest::Flat => GL_TEXTURE_2D,
            Dest::Cube => GL_TEXTURE_CUBE_MAP,
            Dest::Array => GL_TEXTURE_2D_ARRAY,
            Dest::Volume => GL_TEXTURE_3D,
        }
    }

    /// Level 0's width, height and faces, layers or slices.
    fn size(self) -> (u32, u32, u32) {
        match self {
            Dest::Flat => (19, 13, 1),
            Dest::Cube => (13, 13, 6),
            Dest::Array => (19, 13, 3),
            Dest::Volume => (19, 13, 5),
        }
    }

    /// The layer the copies and blits write at level 0 and level 1.
    fn layers_written(self) -> [u32; 2] {
        match self {
            Dest::Flat => [0, 0],
            Dest::Cube => [3, 4],
            Dest::Array => [1, 2],
            Dest::Volume => [3, 1],
        }
    }

    fn levels(self) -> u32 {
        let (w, h, d) = self.size();
        w.max(h).max(if self == Dest::Volume { d } else { 1 }).ilog2() + 1
    }

    /// Width, height and layers of level `l`.
    fn level(self, l: u32) -> (u32, u32, u32) {
        let (w, h, d) = self.size();
        let half = |v: u32| (v >> l).max(1);
        (half(w), half(h), if self == Dest::Volume { half(d) } else { d })
    }
}

/// The logical texels every (level, layer) must hold, rows packed.
type Want = BTreeMap<(u32, u32), Vec<[u32; 4]>>;

/// A texture under test and what it must hold.
struct Tex {
    f: Fmt,
    d: Dest,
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

/// A new texture of `f` and `d` with `levels` levels uploaded from images of
/// `salt` (levels above them are left undefined).
fn texture(f: Fmt, d: Dest, salt: u32, levels: u32) -> Result<Tex, String> {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(d.target(), name);
    }
    let mut want = Want::new();
    for l in 0..levels {
        let (w, h, layers) = d.level(l);
        let images: Vec<Vec<[u32; 4]>> = (0..layers).map(|k| level_texels(&f, salt, l, k, w, h)).collect();
        let (li, wi, hi, internal) = (l as GLint, w as GLsizei, h as GLsizei, f.internal as GLint);
        // SAFETY: plain GL calls; each buffer holds its image's texels.
        unsafe {
            match d {
                Dest::Flat | Dest::Cube => {
                    for (k, image) in images.iter().enumerate() {
                        let target =
                            if d == Dest::Flat { GL_TEXTURE_2D } else { GL_TEXTURE_CUBE_MAP_POSITIVE_X + k as GLenum };
                        let px = client_image(&f, image);
                        glTexImage2D(target, li, internal, wi, hi, 0, f.format, f.type_, px.as_ptr().cast());
                    }
                }
                Dest::Array | Dest::Volume => {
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

fn place(d: Dest, bpp: usize, l: u32) -> Place {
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
        off += if d == Dest::Volume {
            (layer * planes).next_multiple_of(64) * layers as usize
        } else {
            (layer * planes * layers as usize).next_multiple_of(64)
        };
    }
    unreachable!()
}

/// The stored bytes of texel (x, y) of layer `k` of level `l`.
fn stored(bytes: &[u8], d: Dest, bpp: usize, l: u32, k: u32, x: u32, y: u32) -> Vec<u8> {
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

/* ---- copies and blits ------------------------------------------------------ */

/// `w` x `h` from `src` of the source image into `dst` of (`level`, `layer`).
#[derive(Clone, Copy)]
struct Rect {
    level: u32,
    layer: u32,
    dst: (u32, u32),
    src: (u32, u32),
    size: (u32, u32),
}

const SRC_W: u32 = 29;
const SRC_H: u32 = 23;
const SRC_SALT: u32 = 7;

/// A whole level, then a rectangle off a tile boundary on both sides at
/// level 0 and one at level 1.
fn rects(d: Dest) -> [Rect; 3] {
    let [k0, k1] = d.layers_written();
    let (w, h, _) = d.level(0);
    let (w1, h1, _) = d.level(1);
    [
        Rect { level: 0, layer: k0, dst: (0, 0), src: (1, 3), size: (w, h) },
        Rect { level: 0, layer: k0, dst: (5, 2), src: (11, 9), size: (7, 9) },
        Rect { level: 1, layer: k1, dst: (1, 1), src: (6, 3), size: (w1 - 2, h1 - 2) },
    ]
}

impl Tex {
    /// The model of a copy or blit of `r` from the source image.
    fn expect(&mut self, r: Rect) {
        let (lw, _, _) = self.d.level(r.level);
        let img = self.want.get_mut(&(r.level, r.layer)).expect("a defined level");
        for j in 0..r.size.1 {
            for i in 0..r.size.0 {
                img[((r.dst.1 + j) * lw + r.dst.0 + i) as usize] =
                    logical(&self.f, SRC_SALT, 0, 0, r.src.0 + i, r.src.1 + j);
            }
        }
    }
}

/// Attach layer `k` of level `l` of `name` to the framebuffer bound at
/// `point` and check it.
fn attach(point: GLenum, d: Dest, name: GLuint, l: u32, k: u32) -> Result<(), String> {
    let li = l as GLint;
    // SAFETY: plain GL calls.
    let status = unsafe {
        match d {
            Dest::Flat => glFramebufferTexture2D(point, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, li),
            Dest::Cube => {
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

/// The source: a 2D texture of `f` holding image `SRC_SALT`, attached to a
/// framebuffer left bound at `point`.
fn source(f: Fmt, point: GLenum) -> Result<(GLuint, GLuint), String> {
    let texels = level_texels(&f, SRC_SALT, 0, 0, SRC_W, SRC_H);
    let px = client_image(&f, &texels);
    let (mut name, mut fb) = (0, 0);
    // SAFETY: plain GL calls; `px` holds the image.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        let (w, h) = (SRC_W as GLsizei, SRC_H as GLsizei);
        glTexImage2D(GL_TEXTURE_2D, 0, f.internal as GLint, w, h, 0, f.format, f.type_, px.as_ptr().cast());
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(point, fb);
    }
    gl_error().map_err(|e| format!("source: {e}"))?;
    attach(point, Dest::Flat, name, 0, 0).map_err(|e| format!("source: {e}"))?;
    Ok((name, fb))
}

#[derive(Clone, Copy, PartialEq)]
enum CopyPath {
    Image2D,
    SubImage2D,
    SubImage3D,
    Blit,
}

/// One format into one destination by `path`: each rectangle in turn, every
/// texel checked after each.
fn copy_case(path: CopyPath, f: Fmt, d: Dest) -> Result<(), String> {
    let mut t = texture(f, d, 1, d.levels())?;
    let point = if path == CopyPath::Blit { GL_READ_FRAMEBUFFER } else { GL_FRAMEBUFFER };
    source(f, point)?;
    let mut list = rects(d).to_vec();
    if path == CopyPath::Image2D {
        /* glCopyTexImage2D defines a whole level: levels 0 and 1, the
         * source rectangle off a tile boundary */
        list = [0, 1]
            .map(|l| {
                let (w, h, _) = d.level(l);
                let layer = d.layers_written()[l as usize];
                Rect { level: l, layer, dst: (0, 0), src: (5 - 2 * l, 3 + 4 * l), size: (w, h) }
            })
            .to_vec();
    }
    let mut draw_fb = 0;
    if path == CopyPath::Blit {
        // SAFETY: plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut draw_fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw_fb);
        }
    }
    for r in list {
        let (li, k) = (r.level as GLint, r.layer);
        let (dx, dy, sx, sy) = (r.dst.0 as GLint, r.dst.1 as GLint, r.src.0 as GLint, r.src.1 as GLint);
        let (w, h) = (r.size.0 as GLsizei, r.size.1 as GLsizei);
        let face = if d == Dest::Cube { GL_TEXTURE_CUBE_MAP_POSITIVE_X + k } else { GL_TEXTURE_2D };
        if path == CopyPath::Blit {
            attach(GL_DRAW_FRAMEBUFFER, d, t.name, r.level, k)?;
        }
        // SAFETY: plain GL calls.
        unsafe {
            if path != CopyPath::Blit {
                glBindTexture(d.target(), t.name);
            }
            match path {
                CopyPath::Image2D => glCopyTexImage2D(face, li, f.internal, sx, sy, w, h, 0),
                CopyPath::SubImage2D => glCopyTexSubImage2D(face, li, dx, dy, sx, sy, w, h),
                CopyPath::SubImage3D => glCopyTexSubImage3D(d.target(), li, dx, dy, k as GLint, sx, sy, w, h),
                CopyPath::Blit => {
                    glBlitFramebuffer(sx, sy, sx + w, sy + h, dx, dy, dx + w, dy + h, GL_COLOR_BUFFER_BIT, GL_NEAREST)
                }
            }
        }
        gl_error().map_err(|e| format!("level {} layer {k}: {e}", r.level))?;
        t.expect(r);
        verify(&t).map_err(|e| format!("after the {}x{} rectangle at ({dx}, {dy}): {e}", w, h))?;
    }
    Ok(())
}

/* ---- running the table ----------------------------------------------------- */

/// Run `case` for every (format, destination) of the table and hold the
/// outcome against [`KNOWN`].
fn sweep(path: &str, table: &[(Fmt, Dest)], case: impl Fn(Fmt, Dest) -> Result<(), String>) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut unexpected = Vec::new();
    let mut failed = Vec::new();
    for &(f, d) in table {
        let Err(e) = on_gc7000(|| case(f, d)) else { continue };
        let line = format!("{path} / {} / {d:?}: {e}", f.name);
        match KNOWN.iter().find(|k| k.paths.contains(&path) && k.formats.contains(&f.name) && e.contains(k.error)) {
            Some(k) => {
                eprintln!("KNOWN FAILURE {} ({}): {line}", k.name, k.cause);
                failed.push((f.name, d));
            }
            None => unexpected.push(line),
        }
    }
    for k in KNOWN.iter().filter(|k| k.paths.contains(&path)) {
        for &(f, d) in table.iter().filter(|(f, _)| k.formats.contains(&f.name)) {
            if !failed.contains(&(f.name, d)) {
                unexpected.push(format!("{path} / {} / {d:?}: no longer fails as {}; update KNOWN", f.name, k.name));
            }
        }
    }
    assert!(unexpected.is_empty(), "{} unexpected results:\n{}", unexpected.len(), unexpected.join("\n"));
}

fn table(dests: &[Dest]) -> Vec<(Fmt, Dest)> {
    formats().into_iter().flat_map(|f| dests.iter().map(move |&d| (f, d))).collect()
}

#[test]
fn copy_tex_image_2d() {
    sweep("glCopyTexImage2D", &table(&[Dest::Flat, Dest::Cube]), |f, d| copy_case(CopyPath::Image2D, f, d));
}

#[test]
fn copy_tex_sub_image_2d() {
    sweep("glCopyTexSubImage2D", &table(&[Dest::Flat, Dest::Cube]), |f, d| copy_case(CopyPath::SubImage2D, f, d));
}

#[test]
fn copy_tex_sub_image_3d() {
    sweep("glCopyTexSubImage3D", &table(&[Dest::Array, Dest::Volume]), |f, d| copy_case(CopyPath::SubImage3D, f, d));
}

#[test]
fn blit_framebuffer() {
    sweep("glBlitFramebuffer", &table(&DESTS), |f, d| copy_case(CopyPath::Blit, f, d));
}

/* ---- glGenerateMipmap ------------------------------------------------------ */

/// The formats held as RGBA8, whose 2D chain the GPU draws.
fn gpu_drawn(f: &Fmt, d: Dest) -> bool {
    d == Dest::Flat && !f.srgb && f.internal != GL_RGB10_A2
}

fn srgb_to_linear(b: u32) -> f64 {
    let c = f64::from(b) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f64) -> u32 {
    let s = if c < 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u32
}

/// Level `l` of the box filter over level `l - 1`: two texels along each
/// side that halves (a 3D texture's depth too), rounded half up; sRGB colour
/// averaged in linear space. Values are the fields of a 10/10/10/2 store or
/// the bytes of an RGBA8 one.
fn filtered(want: &Want, d: Dest, l: u32, srgb: bool) -> Want {
    let ((sw, sh, sd), (dw, dh, dd)) = (d.level(l - 1), d.level(l));
    let (bx, by) = (if sw > 1 { 2 } else { 1 }, if sh > 1 { 2 } else { 1 });
    let bz = if d == Dest::Volume && sd > 1 { 2 } else { 1 };
    let mut out = Want::new();
    for z in 0..dd {
        let mut level = Vec::new();
        for y in 0..dh {
            for x in 0..dw {
                let mut sum = [0u32; 4];
                let mut linear = [0f64; 3];
                for k in 0..bx * by * bz {
                    let (kx, ky, kz) = (k % bx, k / bx % by, k / (bx * by));
                    let slice = if d == Dest::Volume { z * bz + kz } else { z };
                    let v = want[&(l - 1, slice)][((y * by + ky) * sw + x * bx + kx) as usize];
                    for c in 0..4 {
                        sum[c] += v[c];
                    }
                    for c in 0..3 {
                        linear[c] += srgb_to_linear(v[c] & 0xff);
                    }
                }
                let n = bx * by * bz;
                let mut v = sum.map(|s| (s + n / 2) / n);
                if srgb {
                    for c in 0..3 {
                        v[c] = linear_to_srgb(linear[c] / f64::from(n));
                    }
                }
                level.push(v);
            }
        }
        out.insert((l, z), level);
    }
    out
}

/// The texel values `t` holds, as its store keeps them: the RGBA8 bytes or
/// the 10/10/10/2 fields of level 0's logical texels.
fn as_stored(f: &Fmt, store: Store, v: [u32; 4]) -> [u32; 4] {
    let b = store.bytes(f, v);
    if store == Store::Word1010102 {
        let w = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        [w & 0x3ff, (w >> 10) & 0x3ff, (w >> 20) & 0x3ff, w >> 30]
    } else {
        core::array::from_fn(|c| u32::from(b[c]))
    }
}

/// A level the CPU filtered, read from the storage: every texel against
/// `want` (an sRGB colour byte within one step, the encoding's rounding).
fn check_level(t: &Tex, bytes: &[u8], store: Store, want: &Want) -> Result<(), String> {
    for (&(l, k), texels) in want {
        let (w, _, _) = t.d.level(l);
        for (i, v) in texels.iter().enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            let got = stored(bytes, t.d, 4, l, k, x, y);
            let expected = if store == Store::Word1010102 {
                (v[0] | v[1] << 10 | v[2] << 20 | v[3] << 30).to_le_bytes().to_vec()
            } else {
                v.iter().map(|&c| c as u8).collect()
            };
            let slack = u8::from(t.f.srgb);
            if got.iter().zip(&expected).enumerate().any(|(c, (a, b))| a.abs_diff(*b) > if c < 3 { slack } else { 0 }) {
                return Err(format!("level {l} layer {k} texel ({x}, {y}): got {got:02x?}, want {expected:02x?}"));
            }
        }
    }
    Ok(())
}

/// The state words of the GPU chain's draws: one a level above 0, each TILED
/// into level l at its place with its padded pitch and its viewport, sampling
/// level l - 1 TILED at its place and pitch.
fn check_draws(d: Dest, base: u64, draws: &[Draw]) -> Result<(), String> {
    if draws.len() != d.levels() as usize - 1 {
        return Err(format!("{} draws for {} levels above 0", draws.len(), d.levels() - 1));
    }
    for (i, draw) in draws.iter().enumerate() {
        let l = i as u32 + 1;
        let (dst, src) = (place(d, 4, l), place(d, 4, l - 1));
        let (w, h, _) = d.level(l);
        let reg = |r: u32| draw.state.get(&r).copied();
        let desc = draw.desc0.as_deref().ok_or("no source descriptor")?;
        let word = |off: u32| desc[off as usize / 4];
        let fixed = |v: u32| (f64::from(v) / 2.0 * 65536.0) as u32;
        let words = [
            ("PE_PIPE_COLOR_ADDR", reg(pe_pipe_color_addr(0)), (base + dst.off as u64) as u32),
            ("PE_COLOR_STRIDE", reg(GC_PE_COLOR_STRIDE), (dst.pw * 4) as u32),
            ("PE_LOGIC_OP SINGLE_BUFFER", reg(GC_PE_LOGIC_OP).map(|v| (v >> 8) & 3), 2),
            ("PA_VIEWPORT_SCALE_X", reg(GC_PA_VIEWPORT_SCALE_X), fixed(w)),
            ("PA_VIEWPORT_SCALE_Y", reg(GC_PA_VIEWPORT_SCALE_Y).map(|v| (v as i32).unsigned_abs()), fixed(h)),
            ("source address", Some(word(texdesc_lod_addr(0))), (base + src.off as u64) as u32),
            ("source ADDRESSING", Some((word(GC_TEXDESC_CONFIG0) >> 20) & 3), GC_TEX_ADDRESSING_TILED),
            ("source stride", Some(word(GC_TEXDESC_LINEAR_STRIDE)), (src.pw * 4) as u32),
        ];
        for (name, got, want) in words {
            if got != Some(want) {
                return Err(format!("level {l}: {name} is {got:x?}, want {want:x}"));
            }
        }
    }
    Ok(())
}

/// glGenerateMipmap of level 0 alone. A chain on the CPU is checked texel by
/// texel; the GPU's by its state words.
fn mipmap_case(f: Fmt, d: Dest) -> Result<(), String> {
    let mut t = texture(f, d, 2, 1)?;
    let before = with_platform(|p| p.draws.len());
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(d.target(), t.name);
        glGenerateMipmap(d.target());
    }
    gl_error().map_err(|e| format!("glGenerateMipmap: {e}"))?;
    let (bytes, base, texfmt) = storage(t.name);
    let store = Store::of(texfmt).ok_or_else(|| format!("stored in unexpected class {texfmt}"))?;
    let expected_store = if f.internal == GL_RGB10_A2 { Store::Word1010102 } else { Store::Rgba8 };
    if store != expected_store {
        return Err(format!("stored {store:?}, not {expected_store:?}"));
    }
    let draws: Vec<Draw> = with_platform(|p| p.draws.split_off(before));
    verify(&t).map_err(|e| format!("level 0 changed: {e}"))?;
    if gpu_drawn(&f, d) {
        return check_draws(d, base, &draws);
    }
    if !draws.is_empty() {
        return Err(format!("{} GPU draws for a chain the CPU was to filter", draws.len()));
    }
    for v in t.want.values_mut().flatten() {
        *v = as_stored(&f, store, *v);
    }
    for l in 1..d.levels() {
        let level = filtered(&t.want, d, l, f.srgb);
        check_level(&t, &bytes, store, &level)?;
        t.want.extend(level);
    }
    Ok(())
}

#[test]
fn generate_mipmap() {
    let table: Vec<(Fmt, Dest)> = table(&DESTS).into_iter().filter(|(f, _)| f.filterable).collect();
    sweep("glGenerateMipmap", &table, mipmap_case);
}
