// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only, not measured on a board):
//! random sequences of texture operations on owned tiled storage leave in it
//! what a plain array model holds (issue #24,
//! docs/notes/gc-tiled-storage.md).
//!
//! The tests/gc_tiled_storage_*.rs files check each path alone. Here a seeded
//! generator makes sequences over four textures at a time (2D, cube, 2D array
//! and 3D; power-of-two and other sizes; RGBA8, RGB565, R8, RG8, RGBA16F and
//! RGB10_A2) out of
//!
//! - glTexImage2D/3D of any level in any order, with and without texels, and
//!   the redefinition of a level with another size or format;
//! - glTexStorage2D/3D of one to all levels, and the glTexImage* it refuses;
//! - glTexSubImage2D/3D; every upload with a random unpack alignment, row
//!   length, image height and skips, from client memory or a pixel unpack
//!   buffer;
//! - glCopyTexImage2D and glCopyTexSubImage2D/3D out of any other level,
//!   face, layer or slice of the four textures;
//! - glGenerateMipmap from a random GL_TEXTURE_BASE_LEVEL;
//! - glReadPixels of a rectangle, through the framebuffer the copies use;
//! - deletion of a texture, and a new one of any target, which gets the name
//!   and often the memory of a deleted one.
//!
//! The model ([`Model`]) is GL's: each level of each face or layer is an
//! image of its own, a vector of texels. Every few operations each texel of
//! each level that fits its texture's chain is read out of the storage's
//! bytes, at positions this file computes (Mesa's `setup_miptree` with 16x4
//! padding and 4x4 tiles), and compared. Texels GL leaves undefined (no data
//! given) are not compared. Nor are those the GPU would have made: the host
//! runs no GPU, so a mipmap chain of a 2D texture held as RGBA8 is undefined
//! here until something writes it.
//!
//! When a check fails, the test prints the seed, the shortest failing prefix
//! of its sequence, and what is left of that once every operation the
//! failure does not need is taken out. More seeds than the committed ones:
//!
//! ```text
//! YAKOGL_STORAGE_SEEDS=1000..2000 cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_storage_random_ops
//! ```
//!
//! What the generator leaves out because the library is known to differ from
//! GL there is said where it is left out: search for "LEFT OUT".
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Mutex;
use yakogl::backend::*;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};

/// The committed seeds, and how many operations each makes.
const SEEDS: Range<u64> = 0..4000;
const OPS: usize = 40;
/// Operations between two checks of every texture.
const CHECK_EVERY: usize = 3;

/* ---- the stand-in OSAL ---------------------------------------------------- */

struct Alloc {
    /// Keeps the memory; read through the pointers handed out.
    _mem: Box<[u64]>,
    size: usize,
    heap: u64,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    /// Freed blocks by heap and pages: the next allocation of that many
    /// takes the address again, as a real pool's would.
    free: BTreeMap<(u64, u64), Vec<u64>>,
    fence: i64,
    faults: Vec<String>,
}

impl Platform {
    /// Does one live allocation hold the `n` bytes at GPU address `gpu`?
    fn holds(&self, gpu: u64, n: usize) -> bool {
        self.allocs.range(..=gpu).next_back().is_some_and(|(base, a)| (gpu - base) as usize + n <= a.size)
    }
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        /* not cleared: a pool's memory holds what was there before */
        let mut mem = vec![0x5b5b_5b5b_5b5b_5b5bu64; size.div_ceil(8)].into_boxed_slice();
        let pages = (size as u64).div_ceil(4096);
        let gpu = p.free.get_mut(&(heap_base, pages)).and_then(Vec::pop).unwrap_or_else(|| {
            let at = p.bump.entry(heap_base).or_insert(0);
            *at += pages * 4096;
            heap_base + 0x1000 + *at - pages * 4096
        });
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { _mem: mem, size, heap: heap_base });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| match p.allocs.remove(&m.gpu) {
        Some(a) => p.free.entry((a.heap, (a.size as u64).div_ceil(4096))).or_default().push(m.gpu),
        None if m.impl_.is_null() => {}
        None => p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu)),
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
        if k.magic != GC_KICK_MAGIC || !p.holds(k.stream_gpu, k.stream_bytes as usize) {
            p.faults.push("a kick with no stream or a wrong magic".to_string());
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
/// 64x64 context. A panic inside is an error like any other, so that the
/// sequence that led to it can be made shorter.
fn on_gc7000(case: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    // SAFETY: the one test of this file calls it; the tables are statics.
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
    /* the next sequence starts with an empty pool */
    let p = with_platform(core::mem::take);
    let mut faults = p.faults;
    if !p.allocs.is_empty() {
        faults.push(format!("{} allocations are left after gc_shutdown", p.allocs.len()));
    }
    let r = r.unwrap_or_else(|e| {
        let text = e.downcast_ref::<String>().map(String::as_str).or(e.downcast_ref::<&str>().copied());
        Err(format!("panic: {}", text.unwrap_or("(no text)")))
    });
    r.and(if faults.is_empty() { Ok(()) } else { Err(format!("the OSAL contract was broken: {faults:?}")) })
}

/* ---- the formats ---------------------------------------------------------- */

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Fmt {
    Rgba8,
    Rgb565,
    R8,
    Rg8,
    Rgba16f,
    Rgb10A2,
}

const FMTS: [Fmt; 6] = [Fmt::Rgba8, Fmt::Rgb565, Fmt::R8, Fmt::Rg8, Fmt::Rgba16f, Fmt::Rgb10A2];

/// A texel: R, G, B, A as bytes, as halves' bits (RGBA16F) or as 10/10/10/2
/// fields; a channel the format lacks is 0, alpha 255. None: GL leaves it
/// undefined.
type Texel = Option<[u32; 4]>;

fn mix(mut h: u64) -> u64 {
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

/// The value of a half.
fn half_value(h: u32) -> f64 {
    let (e, m) = ((h >> 10) & 0x1f, f64::from(h & 0x3ff));
    let v = if e == 0 { m * 2f64.powi(-24) } else { (1.0 + m / 1024.0) * 2f64.powi(e as i32 - 15) };
    if h & 0x8000 != 0 {
        -v
    } else {
        v
    }
}

/// The half next to `v` towards zero, as the library rounds.
fn to_half(v: f64) -> u32 {
    let sign = if v < 0.0 { 0x8000 } else { 0 };
    sign | (0..0x7c00u32).collect::<Vec<_>>().partition_point(|&h| half_value(h) <= v.abs()).saturating_sub(1) as u32
}

impl Fmt {
    fn internal(self) -> GLenum {
        match self {
            Fmt::Rgba8 => GL_RGBA8,
            Fmt::Rgb565 => GL_RGB565,
            Fmt::R8 => GL_R8,
            Fmt::Rg8 => GL_RG8,
            Fmt::Rgba16f => GL_RGBA16F,
            Fmt::Rgb10A2 => GL_RGB10_A2,
        }
    }

    /// The upload's format and type; `alt`: the second pair ES 3.0 table 3.2
    /// has for the format, where there is one.
    fn pair(self, alt: bool) -> (GLenum, GLenum) {
        match self {
            Fmt::Rgba8 => (GL_RGBA, GL_UNSIGNED_BYTE),
            Fmt::Rgb565 => (GL_RGB, if alt { GL_UNSIGNED_BYTE } else { GL_UNSIGNED_SHORT_5_6_5 }),
            Fmt::R8 => (GL_RED, GL_UNSIGNED_BYTE),
            Fmt::Rg8 => (GL_RG, GL_UNSIGNED_BYTE),
            Fmt::Rgba16f => (GL_RGBA, if alt { GL_FLOAT } else { GL_HALF_FLOAT }),
            Fmt::Rgb10A2 => (GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV),
        }
    }

    /// Texel (x, y) of image `salt`, level `l`, layer `k`.
    fn texel(self, salt: u32, l: u32, k: u32, (x, y): (u32, u32)) -> [u32; 4] {
        let place = u64::from(l) << 32 | u64::from(k) << 24 | u64::from(y) << 12 | u64::from(x);
        let h = mix(u64::from(salt) << 40 | place);
        let b: [u32; 4] = core::array::from_fn(|c| (h >> (16 * c)) as u32 & 0xffff);
        /* a 5- or 6-bit field whose byte is the same by rounding and by bit
         * replication, so that either way of widening it is right */
        let wide = |v: u32, bits: u32| {
            let exact = |v: u32| {
                let (max, byte) = ((1 << bits) - 1, v << (8 - bits) | v >> (2 * bits - 8));
                ((v * 255 + max / 2) / max == byte).then_some(byte)
            };
            (0..1 << bits).cycle().skip(v as usize % (1 << bits)).find_map(exact).expect("0 is exact")
        };
        match self {
            Fmt::Rgba8 => b.map(|v| v & 0xff),
            Fmt::Rgb565 => [wide(b[0], 5), wide(b[1], 6), wide(b[2], 5), 255],
            Fmt::R8 => [b[0] & 0xff, 0, 0, 255],
            Fmt::Rg8 => [b[0] & 0xff, b[1] & 0xff, 0, 255],
            /* half of the images hold 0.0 and 1.0 alone, for the copies
             * ([`copies_exactly`]); the others 1/8 to 16, blue negative. The
             * range keeps the sum of a mipmap's box exact in 32-bit floats. */
            Fmt::Rgba16f if salt.is_multiple_of(2) => b.map(|v| (v & 1) * 0x3c00),
            Fmt::Rgba16f => core::array::from_fn(|c| 0x3000 + b[c] % 0x1c00 + if c == 2 { 0x8000 } else { 0 }),
            Fmt::Rgb10A2 => [b[0] & 0x3ff, b[1] & 0x3ff, b[2] & 0x3ff, b[3] & 3],
        }
    }

    /// The application's bytes of texel `t` in `pair(alt)`.
    fn client(self, alt: bool, t: [u32; 4]) -> Vec<u8> {
        let low = |w: u32, n: usize| w.to_le_bytes()[..n].to_vec();
        match self {
            Fmt::Rgb565 if !alt => low((t[0] >> 3) << 11 | (t[1] >> 2) << 5 | t[2] >> 3, 2),
            Fmt::Rgba16f if alt => t.iter().flat_map(|&h| (half_value(h) as f32).to_le_bytes()).collect(),
            Fmt::Rgba16f => t.iter().flat_map(|&h| low(h, 2)).collect(),
            Fmt::Rgb10A2 => low(t[0] | t[1] << 10 | t[2] << 20 | t[3] << 30, 4),
            _ => t[..self.channels()].iter().map(|&b| b as u8).collect(),
        }
    }

    fn channels(self) -> usize {
        match self {
            Fmt::R8 => 1,
            Fmt::Rg8 => 2,
            Fmt::Rgb565 => 3,
            _ => 4,
        }
    }

    /// The bytes the storage of class `texfmt` keeps a texel in; None for a
    /// class that does not hold the format.
    fn stored(self, texfmt: u8, t: [u32; 4]) -> Option<Vec<u8>> {
        Some(match (self, texfmt) {
            (Fmt::Rgba16f, GLES_TEXFMT_RGBA16F) | (Fmt::Rgb10A2, GLES_TEXFMT_RGB10A2) => self.client(false, t),
            (Fmt::R8, GLES_TEXFMT_R8) | (Fmt::Rg8, GLES_TEXFMT_RG8) => self.client(false, t),
            (Fmt::Rgba16f | Fmt::Rgb10A2, _) => return None,
            (_, GLES_TEXFMT_RGBA8) => t.map(|b| b as u8).to_vec(),
            _ => return None,
        })
    }

    /// The mean of `n` texels, one channel at a time: bytes and fields rounded
    /// half up, halves towards zero. Undefined when one of them is.
    fn mean(self, box_: &[Texel]) -> Texel {
        let n = box_.len() as u32;
        let t: Vec<[u32; 4]> = box_.iter().copied().collect::<Option<_>>()?;
        Some(core::array::from_fn(|c| {
            if self == Fmt::Rgba16f {
                to_half(t.iter().map(|v| half_value(v[c])).sum::<f64>() / f64::from(n))
            } else {
                (t.iter().map(|v| v[c]).sum::<u32>() + n / 2) / n
            }
        }))
    }

    /// May a colour buffer of this format be copied into an image of `to`
    /// (ES 3.0.6 3.8.5: channels are dropped, never added, sizes equal)?
    fn copies_to(self, to: Fmt) -> bool {
        self == to || matches!((self, to), (Fmt::Rgba8, Fmt::R8 | Fmt::Rg8) | (Fmt::Rg8, Fmt::R8))
    }

    /// The texel `t` of this format once copied into an image of `to`.
    fn copied(self, to: Fmt, t: [u32; 4]) -> [u32; 4] {
        let n = to.channels();
        if self == to {
            t
        } else {
            core::array::from_fn(|c| if c < n { t[c] } else { [0, 0, 0, 255][c] })
        }
    }
}

/* ---- the model -------------------------------------------------------------- */

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    Flat,
    Cube,
    Array,
    Volume,
}

const KINDS: [Kind; 4] = [Kind::Flat, Kind::Cube, Kind::Array, Kind::Volume];

impl Kind {
    fn target(self) -> GLenum {
        match self {
            Kind::Flat => GL_TEXTURE_2D,
            Kind::Cube => GL_TEXTURE_CUBE_MAP,
            Kind::Array => GL_TEXTURE_2D_ARRAY,
            Kind::Volume => GL_TEXTURE_3D,
        }
    }

    /// The glTexImage target of face `k`.
    fn face(self, k: u32) -> GLenum {
        if self == Kind::Cube {
            GL_TEXTURE_CUBE_MAP_POSITIVE_X + k
        } else {
            self.target()
        }
    }

    /// Is a level given one image at a time (glTexImage2D), not all layers in
    /// one call?
    fn planar(self) -> bool {
        matches!(self, Kind::Flat | Kind::Cube)
    }
}

/// Width, height and faces, layers or slices of a level, and its format.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Shape {
    size: (u32, u32, u32),
    fmt: Fmt,
}

impl Shape {
    /// Level `l` of the chain whose level 0 is this one.
    fn level(self, kind: Kind, l: u32) -> Shape {
        let half = |v: u32| (v >> l).max(1);
        let (w, h, d) = self.size;
        Shape { size: (half(w), half(h), if kind == Kind::Volume { half(d) } else { d }), ..self }
    }

    fn levels(self, kind: Kind) -> u32 {
        let (w, h, d) = self.size;
        w.max(h).max(if kind == Kind::Volume { d } else { 1 }).ilog2() + 1
    }
}

/// One image: a level of a face, layer or slice, rows packed.
#[derive(Clone)]
struct Image {
    shape: Shape,
    texels: Vec<Texel>,
}

struct Tex {
    name: GLuint,
    kind: Kind,
    /// The chain the generator is giving the texture.
    aim: Shape,
    images: BTreeMap<(u32, u32), Image>,
    /// The levels of glTexStorage*.
    immutable: Option<u32>,
    /// The format of the first level given while there is no level 0.
    early: Option<Fmt>,
}

impl Tex {
    /// Faces, layers or slices of a level of `shape`.
    fn layers(shape: Shape) -> u32 {
        shape.size.2
    }

    /// Level 0's shape, when all its faces are there.
    fn base(&self) -> Option<Shape> {
        let s = self.images.get(&(0, 0))?.shape;
        (0..Self::layers(s)).all(|k| self.images.get(&(0, k)).is_some_and(|i| i.shape == s)).then_some(s)
    }

    /// Is every face of level `l` there, and the level one of the chain of
    /// level 0?
    fn level_fits(&self, l: u32) -> bool {
        self.base().is_some_and(|b| {
            let s = b.level(self.kind, l);
            l < b.levels(self.kind)
                && (0..Self::layers(s)).all(|k| self.images.get(&(l, k)).is_some_and(|i| i.shape == s))
        })
    }

    fn complete(&self) -> bool {
        self.base().is_some_and(|b| (0..self.immutable.unwrap_or(b.levels(self.kind))).all(|l| self.level_fits(l)))
    }

    /// May level `l` be attached to a framebuffer (ES 3.0.6 4.4.4.1)?
    fn attachable(&self, l: u32) -> bool {
        self.level_fits(l) && (l == 0 || self.complete())
    }

    /// Level 0's shape as the last of its faces was given.
    fn level_0(&self) -> Option<Shape> {
        self.images.iter().find(|(&(m, _), _)| m == 0).map(|(_, i)| i.shape)
    }

    /// Is `shape` that of level `l` of the chain under level 0? None without
    /// a level 0.
    fn in_chain(&self, l: u32, shape: Shape) -> Option<bool> {
        self.level_0().map(|b| l < b.levels(self.kind) && b.level(self.kind, l) == shape)
    }

    /// May a sequence give level `l` (of face `k`) as `shape`?
    ///
    /// LEFT OUT, each a difference from ES 3.0.6 3.8.3 and 3.8.14, where every
    /// level is an image of its own and may be given at any time in any size
    /// and format:
    ///
    /// - a 2D array or 3D texture that has level 0 and others, and level 0
    ///   again in the size and format it has: the other levels are lost
    ///   (`3D level 0 8x8x5, level 1, level 0 again`: level 1 is no longer
    ///   defined; a 2D texture and a cube map keep theirs);
    /// - a level of a 2D array that has level 0 in a size its chain does not
    ///   have: GL_INVALID_VALUE (`array level 0 18x1x1, level 1 5x16x3`); so is
    ///   a 1x1 level past the chain's last;
    /// - before level 0, levels of two formats in a 2D, cube map or 3D
    ///   texture: the chain keeps the first one's format, so a level in the
    ///   other is wrong still when level 0 comes in that (`level 1 5x1 RG8,
    ///   level 1 again RGB10_A2, level 0 10x2 RGB10_A2`: level 1 reads as
    ///   missing), or is refused with GL_INVALID_OPERATION (`level 2 32x32
    ///   RGBA16F, level 1 5x5 RGB10_A2`).
    fn takes_image(&self, l: u32, k: u32, shape: Shape) -> bool {
        let (w, h, d) = shape.size;
        /* (a sequence made shorter may have another target here) */
        let of_kind = match self.kind {
            Kind::Flat => d == 1 && k == 0,
            Kind::Cube => d == 6 && k < 6 && w == h,
            Kind::Array | Kind::Volume => k == 0,
        };
        if !of_kind || self.immutable.is_some() {
            return of_kind;
        }
        let array_size_misfits = || {
            let other_format = |b: Shape| Shape { fmt: b.fmt, ..shape };
            self.kind == Kind::Array
                && l > 0
                && self.level_0().is_some_and(|b| self.in_chain(l, other_format(b)) == Some(false))
        };
        let layered_level_0_again = || {
            !self.kind.planar() && l == 0 && self.level_0() == Some(shape) && self.images.keys().any(|&(m, _)| m > 0)
        };
        let second_format = || {
            self.kind != Kind::Array && l > 0 && self.level_0().is_none() && self.early.is_some_and(|f| f != shape.fmt)
        };
        !array_size_misfits() && !layered_level_0_again() && !second_format()
    }

    /// Level `l` of the faces or layers `ks` is given anew.
    fn define(&mut self, l: u32, ks: Range<u32>, shape: Shape, texel: impl Fn(u32, u32, u32) -> Texel) {
        let (w, h, _) = shape.size;
        let before = self.level_0();
        if before.is_none() {
            self.early.get_or_insert(shape.fmt);
        } else if l == 0 && before != Some(shape) {
            self.images.clear(); /* LEFT OUT: see forget_misfits */
        }
        if !self.kind.planar() {
            self.images.retain(|&(m, _), _| m != l);
        }
        for k in ks.clone() {
            let texels = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| texel(k, x, y)).collect();
            self.images.insert((l, k), Image { shape, texels });
        }
        self.forget_misfits(l, ks, shape);
    }

    /// LEFT OUT: a level that did not fit level 0 for a while and fits again.
    /// GL keeps each level's image whatever the others are (the texture is
    /// incomplete meanwhile, ES 3.0.6 3.8.14). The library has one allocation
    /// for the chain of one level 0 and drops what does not fit: a level
    /// given in a size or format that is not the chain's, and every other
    /// level (every other face too) when level 0 is given in a new size or
    /// format, the ones that fit both included (`level 3 1x1, level 0 4x11,
    /// level 0 8x8`: level 3 is gone). The model forgets them as well, so a
    /// sequence gives such a level again before it looks at it.
    fn forget_misfits(&mut self, l: u32, ks: Range<u32>, shape: Shape) {
        let kind = self.kind;
        /* does level `m` of shape `of` fit under (or over) level `l`? */
        let fits = |m: u32, of: Shape| {
            if m >= l {
                m - l < shape.levels(kind) && shape.level(kind, m - l) == of
            } else {
                l - m < of.levels(kind) && of.level(kind, l - m) == shape
            }
        };
        if l != 0 && self.in_chain(l, shape) == Some(false) {
            self.images.retain(|&(m, k), _| m != l || !ks.contains(&k));
        } else {
            self.images.retain(|&(m, _), i| fits(m, i.shape));
        }
    }
}

/* ---- the operations --------------------------------------------------------- */

/// The unpack state of an upload, and where its texels come from.
#[derive(Clone, Copy, Debug)]
struct Unpack {
    align: u32,
    /// Texels a row, rows an image beyond the upload's own; None: the state is 0.
    row: Option<u32>,
    image: Option<u32>,
    /// Skipped pixels, rows and images.
    skip: (u32, u32, u32),
    /// From a pixel unpack buffer, at this many data (of the type) into it.
    buffer: Option<u32>,
    alt: bool,
}

const PLAIN: Unpack = Unpack { align: 1, row: None, image: None, skip: (0, 0, 0), buffer: None, alt: false };

/// A rectangle's place and size.
type Rect = ((u32, u32), (u32, u32));

/// Slot, level and layer.
type Place = (usize, u32, u32);

#[derive(Clone, Copy, Debug)]
enum Op {
    /// Delete the slot's texture and make one of another target.
    Renew {
        slot: usize,
        kind: Kind,
        aim: Shape,
    },
    /// glTexImage2D of a face, glTexImage3D of a level. `salt` None: no data.
    Image {
        at: Place,
        shape: Shape,
        salt: Option<u32>,
        unpack: Unpack,
    },
    Storage {
        slot: usize,
        levels: u32,
        shape: Shape,
    },
    /// glTexSubImage2D/3D of `layers` layers from `at`'s.
    Sub {
        at: Place,
        layers: u32,
        rect: Rect,
        salt: u32,
        unpack: Unpack,
    },
    CopyImage {
        at: Place,
        shape: Shape,
        from: Place,
        src: (u32, u32),
    },
    CopySub {
        at: Place,
        rect: Rect,
        from: Place,
        src: (u32, u32),
    },
    Mipmap {
        slot: usize,
        base: u32,
    },
    Read {
        at: Place,
        rect: Rect,
        align: u32,
    },
}

struct Model {
    slots: Vec<Tex>,
    fb: GLuint,
    buffer: GLuint,
    /// Every (target, format) of which a texel was compared, and every kind
    /// of operation made.
    seen: BTreeSet<(Kind, Fmt)>,
    made: BTreeSet<&'static str>,
}

/// Is the rectangle inside an image of `size`?
fn inside(((x, y), (w, h)): Rect, size: (u32, u32, u32)) -> bool {
    w > 0 && h > 0 && x + w <= size.0 && y + h <= size.1
}

impl Model {
    fn shape_at(&self, (slot, l, k): Place) -> Option<Shape> {
        self.slots[slot].images.get(&(l, k)).map(|i| i.shape)
    }

    /// Can the framebuffer read `rect` of `from`, and does a copy of it into
    /// `to` say exactly what the texels become?
    ///
    /// LEFT OUT: a copy of RGBA16F texels other than 0.0 and 1.0. The library
    /// copies them through bytes, so they lose their low bits and what is
    /// outside 0 to 1 (plan item half-float-range, issue #24).
    fn copies_exactly(&self, from: Place, rect: Rect, to: Fmt) -> bool {
        let Some(s) = self.shape_at(from) else { return false };
        let t = &self.slots[from.0];
        t.attachable(from.1)
            && inside(rect, s.size)
            && s.fmt.copies_to(to)
            && (s.fmt != Fmt::Rgba16f
                || self.texels(from, rect).iter().flatten().flatten().all(|&h| h == 0 || h == 0x3c00))
    }

    fn texels(&self, (slot, l, k): Place, ((x, y), (w, h)): Rect) -> Vec<Texel> {
        let i = &self.slots[slot].images[&(l, k)];
        let at = |x: u32, y: u32| i.texels[(y * i.shape.size.0 + x) as usize];
        (y..y + h).flat_map(|y| (x..x + w).map(move |x| at(x, y))).collect()
    }

    fn write(&mut self, (slot, l, k): Place, ((x, y), (w, h)): Rect, texels: &[Texel]) {
        let i = self.slots[slot].images.get_mut(&(l, k)).expect("a level that is there");
        for (n, t) in texels.iter().enumerate() {
            let n = n as u32;
            i.texels[((y + n / w) * i.shape.size.0 + x + n % w) as usize] = *t;
        }
        debug_assert_eq!(texels.len() as u32, w * h);
    }

    /// Is `op` one the model has an answer for as things are? An operation
    /// that lost its texture when the sequence was made shorter is not.
    fn takes(&self, op: &Op) -> bool {
        match *op {
            Op::Renew { .. } => true,
            Op::Image { at: (slot, l, k), shape, .. } => self.slots[slot].takes_image(l, k, shape),
            Op::Storage { slot, .. } => self.slots[slot].immutable.is_none(),
            Op::Sub { at, layers, rect, .. } => {
                let t = &self.slots[at.0];
                self.shape_at(at).is_some_and(|s| {
                    t.level_fits(at.1)
                        && inside(rect, s.size)
                        && at.2 + layers <= if t.kind.planar() { 6 } else { s.size.2 }
                })
            }
            /* LEFT OUT: glCopyTexImage2D of a level that is not one of the
             * chain of level 0. GL defines the level and leaves the texture
             * incomplete; the library records it as glTexImage2D does, without
             * a place for its texels, copies them all the same and gives
             * GL_OUT_OF_MEMORY (`level 0 11x1, glCopyTexImage2D level 4 1x1`). */
            Op::CopyImage { at, shape, from, src } => {
                let t = &self.slots[at.0];
                let (w, h, _) = shape.size;
                t.kind.planar()
                    && t.immutable.is_none()
                    && t.takes_image(at.1, at.2, shape)
                    && (at.1 == 0 || t.in_chain(at.1, shape) != Some(false))
                    && at != from
                    && self.copies_exactly(from, (src, (w, h)), shape.fmt)
            }
            Op::CopySub { at, rect, from, src } => self.shape_at(at).is_some_and(|s| {
                self.slots[at.0].level_fits(at.1)
                    && inside(rect, s.size)
                    && at != from
                    && self.copies_exactly(from, (src, rect.1), s.fmt)
            }),
            Op::Mipmap { slot, base } => self.slots[slot].level_fits(base),
            Op::Read { at, rect, .. } => {
                self.shape_at(at).is_some_and(|s| self.slots[at.0].attachable(at.1) && inside(rect, s.size))
            }
        }
    }
}

/* ---- GL --------------------------------------------------------------------- */

fn gl_error(want: GLenum) -> Result<(), String> {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    // SAFETY: as above; the rest of the queue is dropped.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    if e == want {
        Ok(())
    } else {
        Err(format!("glGetError gives 0x{e:x}, want 0x{want:x}"))
    }
}

/// The application's memory for an upload of `layers` rectangles of `w x h`
/// texels under `u`, every byte no texel uses 0xa7, with the unpack state set
/// for it. Returns the bytes and the offset the call is given.
fn source(
    u: &Unpack,
    fmt: Fmt,
    (w, h): (u32, u32),
    layers: u32,
    texel: impl Fn(u32, u32, u32) -> [u32; 4],
) -> (Vec<u8>, usize) {
    let bpp = fmt.client(u.alt, [0; 4]).len();
    let datum = match fmt.pair(u.alt).1 {
        GL_UNSIGNED_BYTE => 1,
        GL_UNSIGNED_SHORT_5_6_5 | GL_HALF_FLOAT => 2,
        _ => 4,
    };
    let (row_texels, rows) = (w + u.row.unwrap_or(0), h + u.image.unwrap_or(0));
    let pitch = (row_texels as usize * bpp).next_multiple_of(u.align as usize);
    let start = u.buffer.map_or(0, |n| n as usize * datum);
    let (sx, sy, sz) = u.skip;
    let mut bytes =
        vec![
            0xa7u8;
            start + (sz + layers) as usize * rows as usize * pitch + (sy as usize + 1) * pitch + sx as usize * bpp
        ];
    for z in 0..layers {
        for y in 0..h {
            for x in 0..w {
                let at = start + ((sz + z) * rows + sy + y) as usize * pitch + (sx + x) as usize * bpp;
                bytes[at..at + bpp].copy_from_slice(&fmt.client(u.alt, texel(z, x, y)));
            }
        }
    }
    let state = [
        (GL_UNPACK_ALIGNMENT, u.align),
        (GL_UNPACK_ROW_LENGTH, u.row.map_or(0, |_| row_texels)),
        (GL_UNPACK_IMAGE_HEIGHT, u.image.map_or(0, |_| rows)),
        (GL_UNPACK_SKIP_PIXELS, sx),
        (GL_UNPACK_SKIP_ROWS, sy),
        (GL_UNPACK_SKIP_IMAGES, sz),
    ];
    for (name, v) in state {
        // SAFETY: a plain GL call.
        unsafe { glPixelStorei(name, v as GLint) };
    }
    (bytes, start)
}

impl Model {
    fn new(aims: &[(Kind, Shape)]) -> Result<Model, String> {
        let (mut fb, mut buffer) = (0, 0);
        // SAFETY: plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glGenBuffers(1, &mut buffer);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glActiveTexture(GL_TEXTURE0);
        }
        let slots = aims.iter().map(|&(kind, aim)| Self::texture(kind, aim)).collect();
        gl_error(GL_NO_ERROR)?;
        Ok(Model { slots, fb, buffer, seen: BTreeSet::new(), made: BTreeSet::new() })
    }

    fn texture(kind: Kind, aim: Shape) -> Tex {
        let mut name = 0;
        // SAFETY: a plain GL call.
        unsafe { glGenTextures(1, &mut name) };
        Tex { name, kind, aim, images: BTreeMap::new(), immutable: None, early: None }
    }

    /// Hand `f` the pointer of an upload: into client memory, or an offset
    /// into the unpack buffer, bound for the call.
    fn upload(&self, u: &Unpack, (bytes, start): (Vec<u8>, usize), f: impl FnOnce(*const c_void)) {
        if u.buffer.is_none() {
            return f(bytes.as_ptr().cast());
        }
        // SAFETY: plain GL calls; `bytes` is live for the copy.
        unsafe {
            glBindBuffer(GL_PIXEL_UNPACK_BUFFER, self.buffer);
            glBufferData(GL_PIXEL_UNPACK_BUFFER, bytes.len() as GLsizeiptr, bytes.as_ptr().cast(), GL_STREAM_DRAW);
        }
        f(start as *const c_void);
        // SAFETY: a plain GL call.
        unsafe { glBindBuffer(GL_PIXEL_UNPACK_BUFFER, 0) };
    }

    /// Attach `at` to the framebuffer, which must then be complete.
    fn attach(&self, (slot, l, k): Place) -> Result<(), String> {
        let t = &self.slots[slot];
        let (fb, li) = (GL_FRAMEBUFFER, l as GLint);
        // SAFETY: plain GL calls.
        let status = unsafe {
            glBindFramebuffer(fb, self.fb);
            if t.kind.planar() {
                glFramebufferTexture2D(fb, GL_COLOR_ATTACHMENT0, t.kind.face(k), t.name, li);
            } else {
                glFramebufferTextureLayer(fb, GL_COLOR_ATTACHMENT0, t.name, li, k as GLint);
            }
            glCheckFramebufferStatus(fb)
        };
        gl_error(GL_NO_ERROR).map_err(|e| format!("attach {:?}: {e}", (slot, l, k)))?;
        if status != GL_FRAMEBUFFER_COMPLETE {
            return Err(format!("the framebuffer with {:?} is incomplete: 0x{status:x}", (slot, l, k)));
        }
        Ok(())
    }

    /// Make `op` in GL and in the model. Nothing for one the model does not
    /// take.
    fn run(&mut self, op: &Op) -> Result<(), String> {
        if !self.takes(op) {
            return Ok(());
        }
        let bound = match *op {
            Op::Renew { slot, .. } | Op::Storage { slot, .. } | Op::Mipmap { slot, .. } => slot,
            Op::Image { at, .. }
            | Op::Sub { at, .. }
            | Op::CopyImage { at, .. }
            | Op::CopySub { at, .. }
            | Op::Read { at, .. } => at.0,
        };
        let (kind, name) = (self.slots[bound].kind, self.slots[bound].name);
        let target = kind.target();
        // SAFETY: a plain GL call.
        unsafe { glBindTexture(target, name) };
        let mut error = GL_NO_ERROR;
        match *op {
            Op::Renew { slot, kind, aim } => {
                self.made.insert("renew");
                // SAFETY: a plain GL call.
                unsafe { glDeleteTextures(1, &name) };
                self.slots[slot] = Self::texture(kind, aim);
            }
            Op::Image { at: (slot, l, k), shape, salt, unpack } => {
                let (w, h, d) = shape.size;
                let ks = if kind.planar() { k..k + 1 } else { 0..d };
                let (format, type_) = shape.fmt.pair(unpack.alt);
                let (li, internal, wi, hi) = (l as GLint, shape.fmt.internal() as GLint, w as GLsizei, h as GLsizei);
                // SAFETY: the pointer is null or `source`'s, which holds the texels.
                let call = |px: *const c_void| unsafe {
                    if kind.planar() {
                        glTexImage2D(kind.face(k), li, internal, wi, hi, 0, format, type_, px);
                    } else {
                        glTexImage3D(target, li, internal, wi, hi, d as GLsizei, 0, format, type_, px);
                    }
                };
                match salt {
                    None => call(core::ptr::null()),
                    Some(s) => {
                        let texel = |z, x, y| shape.fmt.texel(s, l, ks.start + z, (x, y));
                        self.upload(&unpack, source(&unpack, shape.fmt, (w, h), ks.len() as u32, texel), call);
                    }
                }
                if self.slots[slot].immutable.is_some() {
                    self.made.insert("refused image");
                    error = GL_INVALID_OPERATION;
                } else {
                    self.made.insert(if salt.is_some() { "image" } else { "image without data" });
                    self.slots[slot].define(l, ks, shape, |k, x, y| salt.map(|s| shape.fmt.texel(s, l, k, (x, y))));
                }
            }
            Op::Storage { slot, levels, shape } => {
                self.made.insert("storage");
                let (w, h, d) = shape.size;
                let (n, internal, wi, hi) = (levels as GLsizei, shape.fmt.internal(), w as GLsizei, h as GLsizei);
                // SAFETY: plain GL calls.
                unsafe {
                    if kind.planar() {
                        glTexStorage2D(target, n, internal, wi, hi);
                    } else {
                        glTexStorage3D(target, n, internal, wi, hi, d as GLsizei);
                    }
                }
                let t = &mut self.slots[slot];
                t.images.clear();
                for l in 0..levels {
                    let s = shape.level(kind, l);
                    t.define(l, 0..Tex::layers(s), s, |_, _, _| None);
                }
                t.immutable = Some(levels);
            }
            Op::Sub { at: (slot, l, k), layers, rect, salt, unpack } => {
                self.made.insert("sub-image");
                let fmt = self.slots[slot].images[&(l, k)].shape.fmt;
                let ((x, y), (w, h)) = rect;
                let (format, type_) = fmt.pair(unpack.alt);
                let texel = |z: u32, i: u32, j: u32| fmt.texel(salt, l, k + z, (x + i, y + j));
                let (li, xi, yi, wi, hi) = (l as GLint, x as GLint, y as GLint, w as GLsizei, h as GLsizei);
                // SAFETY: the pointer is `source`'s, which holds the texels.
                let call = |px: *const c_void| unsafe {
                    if kind.planar() {
                        glTexSubImage2D(kind.face(k), li, xi, yi, wi, hi, format, type_, px);
                    } else {
                        let (z, n) = (k as GLint, layers as GLsizei);
                        glTexSubImage3D(target, li, xi, yi, z, wi, hi, n, format, type_, px);
                    }
                };
                self.upload(&unpack, source(&unpack, fmt, (w, h), layers, texel), call);
                for z in 0..layers {
                    let texels: Vec<Texel> =
                        (0..h).flat_map(|j| (0..w).map(move |i| (i, j))).map(|(i, j)| Some(texel(z, i, j))).collect();
                    self.write((slot, l, k + z), rect, &texels);
                }
            }
            Op::CopyImage { at: (slot, l, k), shape, from, src } => {
                self.made.insert("copy image");
                let (w, h, _) = shape.size;
                let fmt = self.shape_at(from).expect("a source").fmt;
                let texels = self.texels(from, (src, (w, h)));
                self.attach(from)?;
                let (x, y) = (src.0 as GLint, src.1 as GLint);
                // SAFETY: a plain GL call.
                unsafe {
                    let internal = shape.fmt.internal();
                    glCopyTexImage2D(kind.face(k), l as GLint, internal, x, y, w as GLsizei, h as GLsizei, 0);
                }
                self.slots[slot].define(l, k..k + 1, shape, |_, x, y| {
                    texels[(y * w + x) as usize].map(|t| fmt.copied(shape.fmt, t))
                });
            }
            Op::CopySub { at, rect, from, src } => {
                self.made.insert("copy sub-image");
                let ((dx, dy), (w, h)) = rect;
                let (fmt, to) = (self.shape_at(from).expect("a source").fmt, self.shape_at(at).expect("a level").fmt);
                let texels: Vec<Texel> =
                    self.texels(from, (src, rect.1)).iter().map(|t| t.map(|t| fmt.copied(to, t))).collect();
                self.attach(from)?;
                let (li, k, dx, dy) = (at.1 as GLint, at.2, dx as GLint, dy as GLint);
                let (sx, sy, w, h) = (src.0 as GLint, src.1 as GLint, w as GLsizei, h as GLsizei);
                // SAFETY: plain GL calls.
                unsafe {
                    if kind.planar() {
                        glCopyTexSubImage2D(kind.face(k), li, dx, dy, sx, sy, w, h);
                    } else {
                        glCopyTexSubImage3D(target, li, dx, dy, k as GLint, sx, sy, w, h);
                    }
                }
                self.write(at, rect, &texels);
            }
            Op::Mipmap { slot, base } => {
                self.made.insert("mipmap");
                // SAFETY: plain GL calls.
                unsafe {
                    glTexParameteri(target, GL_TEXTURE_BASE_LEVEL, base as GLint);
                    glGenerateMipmap(target);
                    glTexParameteri(target, GL_TEXTURE_BASE_LEVEL, 0);
                }
                self.slots[slot].filter(base);
            }
            Op::Read { at, rect, align } => {
                self.made.insert("read");
                self.attach(at)?;
                self.read(at, rect, align)?;
            }
        }
        gl_error(error)
    }

    /// glReadPixels of `rect` of the attached image `at` against the model.
    fn read(&self, at: Place, rect: Rect, align: u32) -> Result<(), String> {
        let fmt = self.shape_at(at).expect("a level").fmt;
        let ((x, y), (w, h)) = rect;
        let (type_, bpp) = match fmt {
            Fmt::Rgba16f => (GL_FLOAT, 16),
            Fmt::Rgb10A2 => (GL_UNSIGNED_INT_2_10_10_10_REV, 4),
            _ => (GL_UNSIGNED_BYTE, 4),
        };
        let pitch = (w as usize * bpp).next_multiple_of(align as usize);
        let mut px = vec![0u8; pitch * h as usize];
        // SAFETY: `px` holds the rectangle's rows.
        unsafe {
            glPixelStorei(GL_PACK_ALIGNMENT, align as GLint);
            glReadPixels(x as GLint, y as GLint, w as GLsizei, h as GLsizei, GL_RGBA, type_, px.as_mut_ptr().cast());
        }
        for (n, t) in self.texels(at, rect).iter().enumerate() {
            let (i, j) = (n % w as usize, n / w as usize);
            let got = &px[j * pitch + i * bpp..][..bpp];
            let Some(t) = t else { continue };
            let want = match fmt {
                Fmt::Rgba16f | Fmt::Rgb10A2 => fmt.client(true, *t),
                _ => t.map(|b| b as u8).to_vec(),
            };
            if got != want {
                let (x, y) = (x as usize + i, y as usize + j);
                return Err(format!("glReadPixels of {at:?} ({x}, {y}): got {got:02x?}, want {want:02x?}"));
            }
        }
        Ok(())
    }
}

impl Tex {
    /// glGenerateMipmap from level `base`: the levels after it, each the box
    /// of the one before (one texel along a side that is 1 long).
    fn filter(&mut self, base: u32) {
        let kind = self.kind;
        let chain = self.base().expect("level 0 is there");
        let end = self.immutable.unwrap_or(chain.levels(kind));
        /* drawn by the GPU, which this host does not have: a whole chain of
         * a 2D texture held as RGBA8 */
        let gpu = kind == Kind::Flat && base == 0 && !matches!(chain.fmt, Fmt::Rgba16f | Fmt::Rgb10A2);
        for l in base + 1..end {
            let (from, to) = (chain.level(kind, l - 1), chain.level(kind, l));
            let (fw, fh, fd) = from.size;
            let (w, h, d) = to.size;
            let (bx, by) = (1 + u32::from(fw > 1), 1 + u32::from(fh > 1));
            let bz = 1 + u32::from(kind == Kind::Volume && fd > 1);
            for z in 0..d {
                let texel = |x: u32, y: u32| {
                    let box_: Vec<Texel> = (0..bx * by * bz)
                        .map(|i| {
                            let (sx, sy, sz) = (x * bx + i % bx, y * by + i / bx % by, z * bz + i / (bx * by));
                            self.images[&(l - 1, sz)].texels[(sy * fw + sx) as usize]
                        })
                        .collect();
                    if gpu {
                        None
                    } else {
                        to.fmt.mean(&box_)
                    }
                };
                let texels = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| texel(x, y)).collect();
                self.images.insert((l, z), Image { shape: to, texels });
            }
        }
    }

    /// Every texel the model knows of every level that fits the chain, against
    /// the bytes of the storage. Is there one?
    fn check(&self) -> Result<bool, String> {
        let Some(base) = self.base() else { return Ok(false) };
        let c = yakogl::gl::context::current().expect("a current context");
        let slot =
            yakogl::gl::names::slot_of(c, yakogl::gl::names::Kind::Texture, self.name).ok_or("the name is gone")?;
        let t = &c.objs_ref().textures[slot as usize];
        if t.mem.cpu.is_null() {
            return Err("the texture has no storage".to_string());
        }
        if (t.width, t.height, u32::from(t.layers)) != base.size {
            return Err(format!("level 0 is {}x{}x{}, want {:?}", t.width, t.height, t.layers, base.size));
        }
        // SAFETY: the allocation holds `mem.size` bytes at `mem.cpu`.
        let bytes = unsafe { core::slice::from_raw_parts(t.mem.cpu as *const u8, t.mem.size) };
        let bpp = gles_texfmt_bytes(t.texfmt) as usize;
        let mut off = 0usize;
        let mut any = false;
        for l in 0..base.levels(self.kind) {
            let shape = base.level(self.kind, l);
            let (w, h, d) = shape.size;
            /* the level's place: rows of 4x4 tiles, padded to 16x4 texels,
             * the layers one after another, levels (and a 3D level's
             * slices) on 64 bytes */
            let pw = (w as usize).next_multiple_of(16);
            let layer = pw * (h as usize).next_multiple_of(4) * bpp;
            let here = off;
            off += if self.kind == Kind::Volume {
                layer.next_multiple_of(64) * d as usize
            } else {
                (layer * d as usize).next_multiple_of(64)
            };
            for k in 0..d {
                let Some(image) = self.images.get(&(l, k)).filter(|i| i.shape == shape) else { continue };
                let bad = t.level_defined >> l & 1 == 0 || t.level_bad >> l & 1 != 0;
                if l >= u32::from(t.chain_levels) || (bad && self.level_fits(l)) {
                    return Err(format!("level {l} is not recorded as one of the chain"));
                }
                for (n, texel) in image.texels.iter().enumerate() {
                    let Some(texel) = texel else { continue };
                    let (x, y) = (n % w as usize, n / w as usize);
                    let at = ((y / 4) * (pw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4;
                    let got = &bytes[here + k as usize * layer + at * bpp..][..bpp];
                    let want = base.fmt.stored(t.texfmt, *texel);
                    if want.as_deref() != Some(got) {
                        let want = want.ok_or_else(|| format!("{:?} is stored in class {}", base.fmt, t.texfmt))?;
                        return Err(format!("level {l} layer {k} texel ({x}, {y}): got {got:02x?}, want {want:02x?}"));
                    }
                    any = true;
                }
            }
        }
        Ok(any)
    }
}

impl Model {
    fn check(&mut self) -> Result<(), String> {
        // SAFETY: a plain GL call (the bytes are read behind GL's back).
        unsafe { glFinish() };
        for (n, t) in self.slots.iter().enumerate() {
            if t.check().map_err(|e| format!("slot {n} ({:?}, aim {:?}): {e}", t.kind, t.aim))? {
                self.seen.insert((t.kind, t.base().expect("checked").fmt));
            }
        }
        Ok(())
    }
}

/* ---- the generator ---------------------------------------------------------- */

struct Rng(u64);

impl Rng {
    /// A number below `n`.
    fn below(&mut self, n: u32) -> u32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        (mix(self.0) >> 32) as u32 % n
    }

    fn one_in(&mut self, n: u32) -> bool {
        self.below(n) == 0
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u32) as usize]
    }

    fn side(&mut self) -> u32 {
        if self.one_in(2) {
            self.pick(&[1, 2, 4, 8, 16, 32])
        } else {
            1 + self.below(21)
        }
    }

    fn shape(&mut self, kind: Kind) -> Shape {
        let (w, h) = (self.side(), self.side());
        let size = match kind {
            Kind::Flat => (w, h, 1),
            Kind::Cube => (w, w, 6),
            Kind::Array => (w, h, 1 + self.below(4)),
            Kind::Volume => (w, h, 1 + self.below(7)),
        };
        Shape { size, fmt: self.pick(&FMTS) }
    }

    fn rect(&mut self, (w, h, _): (u32, u32, u32)) -> Rect {
        if self.one_in(4) {
            return ((0, 0), (w, h));
        }
        let (x, y) = (self.below(w), self.below(h));
        ((x, y), (1 + self.below(w - x), 1 + self.below(h - y)))
    }

    fn unpack(&mut self) -> Unpack {
        let some = |r: &mut Rng, n: u32| if r.one_in(3) { Some(r.below(n)) } else { None };
        let skip = |r: &mut Rng| if r.one_in(3) { r.below(4) } else { 0 };
        Unpack {
            align: self.pick(&[1, 2, 4, 8]),
            row: some(self, 6),
            image: some(self, 3),
            skip: (skip(self), skip(self), skip(self)),
            buffer: some(self, 9),
            alt: self.one_in(3),
        }
    }

    /// A level that is there.
    fn place(&mut self, m: &Model, slot: usize) -> Option<Place> {
        let all: Vec<(u32, u32)> = m.slots[slot].images.keys().copied().collect();
        let (l, k) = *all.get(self.below(all.len().max(1) as u32) as usize)?;
        Some((slot, l, k))
    }

    /// The next operation: of a random kind, drawn again until the model
    /// takes one.
    fn op(&mut self, m: &Model) -> Op {
        loop {
            if let Some(op) = self.draft(m).filter(|op| m.takes(op)) {
                return op;
            }
        }
    }

    fn draft(&mut self, m: &Model) -> Option<Op> {
        let slot = self.below(m.slots.len() as u32) as usize;
        let t = &m.slots[slot];
        let kind = t.kind;
        Some(match self.below(40) {
            0..=1 => {
                let kind = self.pick(&KINDS);
                Op::Renew { slot, kind, aim: self.shape(kind) }
            }
            2..=3 if t.images.is_empty() || self.one_in(8) => {
                let shape = if self.one_in(2) { t.aim } else { self.shape(kind) };
                Op::Storage { slot, levels: 1 + self.below(shape.levels(kind)), shape }
            }
            4..=15 => {
                /* most often a level the chain still lacks */
                let l = self.below(t.aim.levels(kind));
                let mut shape = t.aim.level(kind, l);
                let mut k = if kind == Kind::Cube { self.below(6) } else { 0 };
                if let Some(missing) = (0..6).find(|&k| !t.images.contains_key(&(l, k))) {
                    k = if kind == Kind::Cube { missing } else { 0 };
                }
                if self.one_in(10) {
                    /* another size or format for this one level */
                    let other = self.shape(kind);
                    shape = if self.one_in(2) {
                        Shape { fmt: other.fmt, ..shape }
                    } else {
                        Shape { size: other.size, ..shape }
                    };
                }
                let salt = if self.one_in(8) { None } else { Some(self.below(1 << 20)) };
                Op::Image { at: (slot, l, k), shape, salt, unpack: self.unpack() }
            }
            16..=23 => {
                let at = self.place(m, slot)?;
                let size = m.shape_at(at)?.size;
                let layers = if kind.planar() { 1 } else { 1 + self.below(size.2 - at.2) };
                Op::Sub { at, layers, rect: self.rect(size), salt: self.below(1 << 20), unpack: self.unpack() }
            }
            24..=30 => {
                let (at, other) = (self.place(m, slot)?, self.below(m.slots.len() as u32) as usize);
                let from = self.place(m, other)?;
                let (to, s) = (m.shape_at(at)?.size, m.shape_at(from)?.size);
                let (w, h) = (1 + self.below(to.0.min(s.0)), 1 + self.below(to.1.min(s.1)));
                let dst = (self.below(to.0 - w + 1), self.below(to.1 - h + 1));
                let src = (self.below(s.0 - w + 1), self.below(s.1 - h + 1));
                Op::CopySub { at, rect: (dst, (w, h)), from, src }
            }
            31..=32 => {
                let l = self.below(t.aim.levels(kind));
                let shape = t.aim.level(kind, l);
                let other = self.below(m.slots.len() as u32) as usize;
                let from = self.place(m, other)?;
                let s = m.shape_at(from)?.size;
                let src = (self.below(s.0), self.below(s.1));
                let k = if kind == Kind::Cube { self.below(6) } else { 0 };
                Op::CopyImage { at: (slot, l, k), shape, from, src }
            }
            33..=35 => Op::Mipmap { slot, base: if self.one_in(2) { 0 } else { self.below(3) } },
            36..=38 => {
                let at = self.place(m, slot)?;
                Op::Read { at, rect: self.rect(m.shape_at(at)?.size), align: self.pick(&[1, 2, 4, 8]) }
            }
            _ => return None,
        })
    }
}

/* ---- running ---------------------------------------------------------------- */

/// The first textures of a seed.
fn aims(r: &mut Rng) -> Vec<(Kind, Shape)> {
    KINDS.iter().map(|&k| (k, r.shape(k))).collect()
}

/// Make `ops` on fresh textures, a check every `every` operations and at the
/// end. The error names how many operations were made before it.
fn replay(first: &[(Kind, Shape)], ops: &[Op], every: usize) -> Result<(), (usize, String)> {
    let mut made = 0;
    let r = on_gc7000(|| {
        let mut m = Model::new(first)?;
        for (n, op) in ops.iter().enumerate() {
            made = n + 1;
            m.run(op)?;
            if made % every == 0 {
                m.check()?;
            }
        }
        m.check()
    });
    r.map_err(|e| (made, e))
}

/// The report of a failing sequence: its shortest failing prefix, then that
/// without the operations the failure does not need and with plain uploads
/// where they do. A check reads the storage after glFinish; where that hides
/// the failure, the sequences are checked at their end alone.
fn report(seed: u64, first: &[(Kind, Shape)], ops: &[Op], error: &str) -> String {
    use std::fmt::Write;
    let list = |ops: &[Op]| {
        ops.iter().enumerate().fold(String::new(), |mut s, (n, op)| {
            let _ = writeln!(s, "  {:2} {op:?}", n + 1);
            s
        })
    };
    let ends = |ops: &[Op]| (1..=ops.len()).find_map(|n| replay(first, &ops[..n], usize::MAX).err());
    let (every, found) = match replay(first, ops, 1) {
        Err(f) => (1, Some(f)),
        Ok(()) => (usize::MAX, ends(ops)),
    };
    let Some((n, e)) = found else {
        return format!("seed {seed}: {error}\n(not when it is made again)\n{}", list(ops));
    };
    let mut short = ops[..n].to_vec();
    let mut last = e.clone();
    let mut shorter = true;
    while shorter {
        shorter = false;
        for i in (0..short.len()).rev() {
            let mut less = short.clone();
            less.remove(i);
            if let Err((_, e)) = replay(first, &less, every) {
                (short, last, shorter) = (less, e, true);
            }
        }
    }
    for i in 0..short.len() {
        let mut plain = short.clone();
        if let Op::Image { unpack, .. } | Op::Sub { unpack, .. } = &mut plain[i] {
            *unpack = PLAIN;
            if let Err((_, e)) = replay(first, &plain, every) {
                (short, last) = (plain, e);
            }
        }
    }
    format!(
        "seed {seed}: {e}\nthe shortest failing prefix, {n} operations on {first:?}:\n{}what it takes to fail, {} operations: {last}\n{}",
        list(&ops[..n]),
        short.len(),
        list(&short)
    )
}

#[test]
fn random_sequences_leave_what_the_model_holds() {
    let more = std::env::var("YAKOGL_STORAGE_SEEDS").ok().map(|s| {
        let (a, b) = s.split_once("..").expect("YAKOGL_STORAGE_SEEDS=from..to");
        a.parse().expect("a number")..b.parse().expect("a number")
    });
    let (mut seen, mut made) = (BTreeSet::new(), BTreeSet::new());
    let mut failed = Vec::new();
    for seed in more.clone().unwrap_or(SEEDS) {
        let mut r = Rng(mix(seed));
        let first = aims(&mut r);
        let mut ops = Vec::new();
        let result = on_gc7000(|| {
            let mut m = Model::new(&first)?;
            for n in 1..=OPS {
                let op = r.op(&m);
                ops.push(op);
                m.run(&op)?;
                if n % CHECK_EVERY == 0 || n == OPS {
                    m.check()?;
                }
            }
            seen.append(&mut m.seen);
            made.append(&mut m.made);
            Ok(())
        });
        if let Err(e) = result {
            failed.push(report(seed, &first, &ops, &e));
            if failed.len() == 3 {
                break;
            }
        }
    }
    assert!(failed.is_empty(), "the storage is not what the model holds\n{}", failed.join("\n"));
    if more.is_none() {
        for (k, f) in KINDS.iter().flat_map(|&k| FMTS.map(|f| (k, f))) {
            assert!(seen.contains(&(k, f)), "no texel of a {k:?} texture of {f:?} was compared");
        }
        for op in ["renew", "image", "image without data", "refused image", "storage", "sub-image"].iter().chain(&[
            "copy image",
            "copy sub-image",
            "mipmap",
            "read",
        ]) {
            assert!(made.contains(op), "no sequence made the operation: {op}");
        }
    }
}
