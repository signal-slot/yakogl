// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a sweep of texture uploads into the
//! back end's TILED storage, format by format, every texel at the position
//! the descriptor of a draw gives (issue #24,
//! docs/notes/gc-tiled-storage.md).
//!
//! The table [`formats`] holds every sized colour format of ES 3.0 and the
//! compressed ETC1, ETC2 and EAC ones. Each is uploaded to every target GL
//! allows it on (2D, cube, 2D array, 3D), at a size that is a multiple of
//! the 4x4 tile and one that is not, with the full mip chain (whose last
//! levels are smaller than a tile), through
//!
//! - glTexImage* (glCompressedTexImage*) of every level,
//! - glTexStorage* and glTexSubImage* of every whole level,
//!
//! and after each by a sub-upload into every level that has room for one,
//! starting off a tile boundary (a compressed format: at block (1,1), GL
//! allows no other). Every texel, or block, is different (with 8-bit components:
//! within a level and layer). The storage is read at the addresses the
//! descriptor gives (LOD_ADDR, and for a 128-bit texel the companion's) and
//! compared with the bytes worked out here, not by the code under test:
//! tiles of 4x4 texels in rows padded to 16 texels (HALIGN SIXTEEN), a
//! layer `pitch * align(height, 4)` bytes, a compressed level raster rows of
//! blocks. The six formats the GL core decodes at upload take the decoder's
//! texels (`yakogl::gl::etc2`, tested elsewhere) at positions worked out
//! here. Depth formats are not here: tests/gc_tiled_storage_depth_gl.rs and
//! gc_tiled_storage_depth_texels.rs check their super-tiled layout.
//!
//! [`KNOWN_FAILURES`] names the cases that fail today; the test reports
//! them, and fails when one stops failing.
//!
//! What it cannot show: what the GPU samples (a board does).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_format_sweep
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::io::Write;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3_formats::f32_to_half;
use yakogl::gl::etc2;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/es3_gc_units_cube.rs) -------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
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
        let Some(a) = p.allocs.get(&k.stream_gpu) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        p.kicks.push(words.to_vec());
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

/// `n` bytes of the stand-in's memory at GPU address `gpu`.
fn read_gpu(gpu: u64, n: usize) -> Vec<u8> {
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=gpu).next_back().unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        let off = (gpu - base) as usize;
        assert!(off + n <= a.size, "0x{gpu:x}+{n} runs off the allocation at 0x{base:x} ({} bytes)", a.size);
        // SAFETY: inside the allocation (checked just above).
        unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), n) }.to_vec()
    })
}

fn words_at(gpu: u64, n: usize) -> Vec<u32> {
    let b = read_gpu(gpu, n * 4);
    let (words, _) = b.as_chunks::<4>();
    words.iter().map(|c| u32::from_le_bytes(*c)).collect()
}

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    out.push((base + 4 * k as u32, *v));
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
    out
}

/// Run `case` with the Vivante back end up on the stand-in OSAL, its owned
/// storage on, and a fresh 64x64 context.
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
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- GL plumbing -------------------------------------------------------- */

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/* ---- the formats ---------------------------------------------------- */

/// The failing cases, by (format, upload call), with the cause.
///
/// glTexStorage2D / 3D of a compressed format: ES 3.0 3.8.4 requires the ten
/// ETC2 and EAC formats, and `sized_format` (src/gl/texture.rs) knows no
/// compressed name, so the call is GL_INVALID_ENUM
/// (docs/notes/etc2-eac.md section 4 names the gap).
const KNOWN_FAILURES: [(&str, Call); 10] = [
    ("GL_COMPRESSED_RGB8_ETC2", Call::Storage),
    ("GL_COMPRESSED_SRGB8_ETC2", Call::Storage),
    ("GL_COMPRESSED_RGBA8_ETC2_EAC", Call::Storage),
    ("GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC", Call::Storage),
    ("GL_COMPRESSED_R11_EAC", Call::Storage),
    ("GL_COMPRESSED_SIGNED_R11_EAC", Call::Storage),
    ("GL_COMPRESSED_RG11_EAC", Call::Storage),
    ("GL_COMPRESSED_SIGNED_RG11_EAC", Call::Storage),
    ("GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2", Call::Storage),
    ("GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2", Call::Storage),
];

/// What the application's texel of one component group looks like.
#[derive(Clone, Copy)]
enum Src {
    /// `comps` unsigned bytes (or signed integers, taken as they are).
    U8,
    /// Signed normalised bytes, never -128 (GL reads it as -127).
    Snorm8,
    U16,
    U32,
    Half,
    Float,
    /// One 10F_11F_11F_REV word of finite values.
    R11g11b10,
    /// One 5_9_9_9_REV word in its canonical (normalised) form.
    Rgb9e5,
    /// One 2_10_10_10_REV word.
    Rgb10a2,
}

/// An uncompressed format: what GL takes and what the storage holds.
#[derive(Clone, Copy)]
struct Plain {
    format: GLenum,
    type_: GLenum,
    src: Src,
    /// Components of a source texel (1 for a packed word).
    comps: usize,
    /// Components of a stored texel: the source's, then 0, and "one" in
    /// the last of four.
    stored: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Decoded {
    R11,
    R11S,
    Rg11,
    Rg11S,
    Punch,
}

#[derive(Clone, Copy)]
enum Kind {
    Plain(Plain),
    /// Stored as its blocks, of this many bytes.
    Blocks(usize),
    /// ETC2/EAC blocks of this many bytes that the GL core decodes.
    Decoded(Decoded, usize),
}

struct Format {
    name: &'static str,
    internal: GLenum,
    /// The sampler prefix: "", "i" or "u".
    sampler: &'static str,
    kind: Kind,
}

#[allow(clippy::too_many_arguments)]
fn plain(
    name: &'static str,
    internal: GLenum,
    format: GLenum,
    type_: GLenum,
    src: Src,
    comps: usize,
    stored: usize,
    sampler: &'static str,
) -> Format {
    Format { name, internal, sampler, kind: Kind::Plain(Plain { format, type_, src, comps, stored }) }
}

macro_rules! p {
    ($i:ident, $f:ident, $t:ident, $s:ident, $c:expr, $n:expr, $p:expr) => {
        plain(stringify!($i), $i, $f, $t, Src::$s, $c, $n, $p)
    };
}
macro_rules! c {
    ($i:ident, $k:expr) => {
        Format { name: stringify!($i), internal: $i, sampler: "", kind: $k }
    };
}

fn formats() -> Vec<Format> {
    /* internal format, format, type, source, source components, stored
     * components, sampler */
    let mut v = vec![
        /* GL_R8 and GL_RG8 are held in RGBA8 on the GC7000 */
        p!(GL_R8, GL_RED, GL_UNSIGNED_BYTE, U8, 1, 4, ""),
        p!(GL_RG8, GL_RG, GL_UNSIGNED_BYTE, U8, 2, 4, ""),
        p!(GL_RGB8, GL_RGB, GL_UNSIGNED_BYTE, U8, 3, 4, ""),
        p!(GL_SRGB8, GL_RGB, GL_UNSIGNED_BYTE, U8, 3, 4, ""),
        p!(GL_RGB565, GL_RGB, GL_UNSIGNED_BYTE, U8, 3, 4, ""),
        p!(GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, U8, 4, 4, ""),
        p!(GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE, U8, 4, 4, ""),
        p!(GL_RGB5_A1, GL_RGBA, GL_UNSIGNED_BYTE, U8, 4, 4, ""),
        p!(GL_RGBA4, GL_RGBA, GL_UNSIGNED_BYTE, U8, 4, 4, ""),
        p!(GL_R8_SNORM, GL_RED, GL_BYTE, Snorm8, 1, 1, ""),
        p!(GL_RG8_SNORM, GL_RG, GL_BYTE, Snorm8, 2, 2, ""),
        p!(GL_RGB8_SNORM, GL_RGB, GL_BYTE, Snorm8, 3, 4, ""),
        p!(GL_RGBA8_SNORM, GL_RGBA, GL_BYTE, Snorm8, 4, 4, ""),
        p!(GL_RGB10_A2, GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV, Rgb10a2, 1, 1, ""),
        p!(GL_RGB10_A2UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT_2_10_10_10_REV, Rgb10a2, 1, 1, "u"),
        p!(GL_R11F_G11F_B10F, GL_RGB, GL_UNSIGNED_INT_10F_11F_11F_REV, R11g11b10, 1, 1, ""),
        p!(GL_RGB9_E5, GL_RGB, GL_UNSIGNED_INT_5_9_9_9_REV, Rgb9e5, 1, 1, ""),
        p!(GL_R16F, GL_RED, GL_HALF_FLOAT, Half, 1, 1, ""),
        p!(GL_RG16F, GL_RG, GL_HALF_FLOAT, Half, 2, 4, ""),
        p!(GL_RGB16F, GL_RGB, GL_HALF_FLOAT, Half, 3, 4, ""),
        p!(GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, Half, 4, 4, ""),
        p!(GL_R32F, GL_RED, GL_FLOAT, Float, 1, 1, ""),
        p!(GL_RG32F, GL_RG, GL_FLOAT, Float, 2, 4, ""),
        p!(GL_RGB32F, GL_RGB, GL_FLOAT, Float, 3, 4, ""),
        p!(GL_RGBA32F, GL_RGBA, GL_FLOAT, Float, 4, 4, ""),
        p!(GL_R8UI, GL_RED_INTEGER, GL_UNSIGNED_BYTE, U8, 1, 1, "u"),
        p!(GL_R8I, GL_RED_INTEGER, GL_BYTE, U8, 1, 1, "i"),
        p!(GL_RG8UI, GL_RG_INTEGER, GL_UNSIGNED_BYTE, U8, 2, 2, "u"),
        p!(GL_RG8I, GL_RG_INTEGER, GL_BYTE, U8, 2, 2, "i"),
        p!(GL_RGB8UI, GL_RGB_INTEGER, GL_UNSIGNED_BYTE, U8, 3, 4, "u"),
        p!(GL_RGB8I, GL_RGB_INTEGER, GL_BYTE, U8, 3, 4, "i"),
        p!(GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE, U8, 4, 4, "u"),
        p!(GL_RGBA8I, GL_RGBA_INTEGER, GL_BYTE, U8, 4, 4, "i"),
        p!(GL_R16UI, GL_RED_INTEGER, GL_UNSIGNED_SHORT, U16, 1, 1, "u"),
        p!(GL_R16I, GL_RED_INTEGER, GL_SHORT, U16, 1, 1, "i"),
        p!(GL_RG16UI, GL_RG_INTEGER, GL_UNSIGNED_SHORT, U16, 2, 2, "u"),
        p!(GL_RG16I, GL_RG_INTEGER, GL_SHORT, U16, 2, 2, "i"),
        p!(GL_RGB16UI, GL_RGB_INTEGER, GL_UNSIGNED_SHORT, U16, 3, 4, "u"),
        p!(GL_RGB16I, GL_RGB_INTEGER, GL_SHORT, U16, 3, 4, "i"),
        p!(GL_RGBA16UI, GL_RGBA_INTEGER, GL_UNSIGNED_SHORT, U16, 4, 4, "u"),
        p!(GL_RGBA16I, GL_RGBA_INTEGER, GL_SHORT, U16, 4, 4, "i"),
        p!(GL_R32UI, GL_RED_INTEGER, GL_UNSIGNED_INT, U32, 1, 1, "u"),
        p!(GL_R32I, GL_RED_INTEGER, GL_INT, U32, 1, 1, "i"),
        p!(GL_RG32UI, GL_RG_INTEGER, GL_UNSIGNED_INT, U32, 2, 2, "u"),
        p!(GL_RG32I, GL_RG_INTEGER, GL_INT, U32, 2, 2, "i"),
        p!(GL_RGB32UI, GL_RGB_INTEGER, GL_UNSIGNED_INT, U32, 3, 4, "u"),
        p!(GL_RGB32I, GL_RGB_INTEGER, GL_INT, U32, 3, 4, "i"),
        p!(GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT, U32, 4, 4, "u"),
        p!(GL_RGBA32I, GL_RGBA_INTEGER, GL_INT, U32, 4, 4, "i"),
    ];
    v.extend([
        c!(GL_ETC1_RGB8_OES, Kind::Blocks(8)),
        c!(GL_COMPRESSED_RGB8_ETC2, Kind::Blocks(8)),
        c!(GL_COMPRESSED_SRGB8_ETC2, Kind::Blocks(8)),
        c!(GL_COMPRESSED_RGBA8_ETC2_EAC, Kind::Blocks(16)),
        c!(GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC, Kind::Blocks(16)),
        c!(GL_COMPRESSED_R11_EAC, Kind::Decoded(Decoded::R11, 8)),
        c!(GL_COMPRESSED_SIGNED_R11_EAC, Kind::Decoded(Decoded::R11S, 8)),
        c!(GL_COMPRESSED_RG11_EAC, Kind::Decoded(Decoded::Rg11, 16)),
        c!(GL_COMPRESSED_SIGNED_RG11_EAC, Kind::Decoded(Decoded::Rg11S, 16)),
        c!(GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2, Kind::Decoded(Decoded::Punch, 8)),
        c!(GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2, Kind::Decoded(Decoded::Punch, 8)),
    ]);
    v
}

impl Plain {
    fn comp_bytes(&self) -> usize {
        match self.src {
            Src::U8 | Src::Snorm8 => 1,
            Src::U16 | Src::Half => 2,
            _ => 4,
        }
    }
    fn stored_bytes(&self) -> usize {
        self.stored * self.comp_bytes()
    }
    /// The application's texel number `k`: another `k`, another texel (of
    /// 8-bit components: modulo 254).
    fn source(&self, k: u32) -> Vec<u8> {
        let mut out = Vec::new();
        for c in 0..self.comps as u32 {
            match self.src {
                Src::U8 => out.push(((k + 61 * c) % 254 + 1) as u8),
                Src::Snorm8 => {
                    let m = ((k + 61 * c) % 254) as i32;
                    out.push((if m < 127 { m + 1 } else { 126 - m }) as i8 as u8);
                }
                Src::U16 => out.extend(((k + 0x1000 * c + 1) as u16).to_le_bytes()),
                Src::U32 => out.extend((k + (c << 24) + 0x0001_0001).to_le_bytes()),
                Src::Half => out.extend(((0x3c00 + k + 0x400 * c) as u16).to_le_bytes()),
                Src::Float => out.extend((1.0 + k as f32 + 0.25 * c as f32).to_le_bytes()),
                Src::R11g11b10 => {
                    /* exponent 15 in each field; k in the mantissas */
                    let r = (15 << 6) | (k & 63);
                    let g = (15 << 6) | ((k >> 6) & 63);
                    let b = (15 << 5) | 5;
                    out.extend((r | (g << 11) | (b << 22)).to_le_bytes());
                }
                Src::Rgb9e5 => {
                    let (r, g, b, e) = (256 | (k & 255), (k >> 8) & 511, 7, 15);
                    out.extend((r | (g << 9) | (b << 18) | (e << 27)).to_le_bytes());
                }
                Src::Rgb10a2 => {
                    let word = (k & 1023) | (((k * 7 + 3) & 1023) << 10) | (((k >> 3) & 1023) << 20) | ((k & 3) << 30);
                    out.extend(word.to_le_bytes());
                }
            }
        }
        out
    }
    /// The stored texel of [`Self::source`]`(k)`.
    fn stored_texel(&self, k: u32) -> Vec<u8> {
        let mut out = self.source(k);
        if self.stored > self.comps {
            out.resize(self.stored_bytes(), 0);
            let one: Vec<u8> = match (self.src, self.type_) {
                (Src::Snorm8, _) => vec![0x7f],
                (Src::Half, _) => 0x3c00u16.to_le_bytes().to_vec(),
                (Src::Float, _) => 1.0f32.to_le_bytes().to_vec(),
                (Src::U8, GL_UNSIGNED_BYTE)
                    if self.format == GL_RED || self.format == GL_RG || self.format == GL_RGB =>
                {
                    vec![0xff]
                }
                _ => {
                    let mut one = vec![0u8; self.comp_bytes()];
                    one[0] = 1;
                    one
                }
            };
            let at = 3 * self.comp_bytes();
            out[at..at + one.len()].copy_from_slice(&one);
        }
        out
    }
}

/// Block number `k` of `n` bytes: a different one for every `k`.
fn block(k: u32, n: usize) -> Vec<u8> {
    let mut s = k.wrapping_mul(2_654_435_761).wrapping_add(0x9e37_79b9) | 1;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 11) as u8
        })
        .collect()
}

/// The 16 texels, row-major, that a decoded format stores for `block`.
fn decode(d: Decoded, block: &[u8]) -> Vec<Vec<u8>> {
    let half = |v: f32| f32_to_half(v).to_le_bytes();
    let unorm = |v: u16| half(f32::from(v) / 65535.0);
    let snorm = |v: i16| half((f32::from(v) / 32767.0).max(-1.0));
    let eight = |o: usize| -> [u8; etc2::BLOCK_BYTES] { block[o..o + etc2::BLOCK_BYTES].try_into().unwrap() };
    match d {
        Decoded::R11 => etc2::decode_eac11_unsigned_block(&eight(0)).iter().map(|&v| unorm(v).to_vec()).collect(),
        Decoded::R11S => etc2::decode_eac11_signed_block(&eight(0)).iter().map(|&v| snorm(v).to_vec()).collect(),
        Decoded::Rg11 => {
            let (r, g) = (etc2::decode_eac11_unsigned_block(&eight(0)), etc2::decode_eac11_unsigned_block(&eight(8)));
            (0..16).map(|i| [unorm(r[i]), unorm(g[i]), [0, 0], half(1.0)].concat()).collect()
        }
        Decoded::Rg11S => {
            let (r, g) = (etc2::decode_eac11_signed_block(&eight(0)), etc2::decode_eac11_signed_block(&eight(8)));
            (0..16).map(|i| [snorm(r[i]), snorm(g[i]), [0, 0], half(1.0)].concat()).collect()
        }
        Decoded::Punch => etc2::decode_rgb_block(&eight(0), true).iter().map(|p| p.to_vec()).collect(),
    }
}

/* ---- shapes --------------------------------------------------------- */

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Target {
    Flat,
    Cube,
    Array,
    Volume,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Call {
    /// glTexImage* of every level.
    Image,
    /// glTexStorage*, then glTexSubImage* of every whole level.
    Storage,
}

const CALLS: [Call; 2] = [Call::Image, Call::Storage];

#[derive(Clone, Copy)]
struct Shape {
    target: Target,
    w: u32,
    h: u32,
    /// Array layers, or a 3D texture's depth; 6 for a cube.
    d: u32,
}

impl Shape {
    /// A size that is a multiple of the tile, and one that is not.
    fn sizes(target: Target) -> [Shape; 2] {
        let s = |w, h, d| Shape { target, w, h, d };
        match target {
            Target::Flat => [s(16, 8, 1), s(21, 11, 1)],
            Target::Cube => [s(12, 12, 6), s(13, 13, 6)],
            Target::Array => [s(16, 8, 3), s(21, 11, 3)],
            Target::Volume => [s(16, 8, 4), s(21, 11, 3)],
        }
    }
    fn gl(&self) -> GLenum {
        match self.target {
            Target::Flat => GL_TEXTURE_2D,
            Target::Cube => GL_TEXTURE_CUBE_MAP,
            Target::Array => GL_TEXTURE_2D_ARRAY,
            Target::Volume => GL_TEXTURE_3D,
        }
    }
    fn levels(&self) -> u32 {
        let deepest = if self.target == Target::Volume { self.d } else { 1 };
        32 - self.w.max(self.h).max(deepest).leading_zeros()
    }
    /// Level `l`'s width, height and layers (faces, slices).
    fn level(&self, l: u32) -> (u32, u32, u32) {
        let d = if self.target == Target::Volume { (self.d >> l).max(1) } else { self.d };
        ((self.w >> l).max(1), (self.h >> l).max(1), d)
    }
    fn takes_layers(&self) -> bool {
        matches!(self.target, Target::Array | Target::Volume)
    }
}

/// One rectangle of one level, over the layers `z..z + n`.
#[derive(Clone, Copy)]
struct Box3 {
    level: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    z: u32,
    n: u32,
}

/// The sub-upload of level `l`: starting off a tile boundary and ending off
/// one (a compressed format: at block (1,1) to the level's edges, as GL
/// requires), over the layers from 1 on of a layered texture. `None` when
/// the level has no room for one.
fn sub_box(s: &Shape, l: u32, compressed: bool) -> Option<Box3> {
    let (lw, lh, d) = s.level(l);
    let (z, n) = match d {
        1 => (0, 1),
        _ => (1, (d - 1).min(2)),
    };
    if compressed {
        return (lw > 4 && lh > 4).then(|| Box3 { level: l, x: 4, y: 4, w: lw - 4, h: lh - 4, z, n });
    }
    let side = |len: u32| {
        if len < 3 {
            return None;
        }
        let from = if len > 6 { 3 } else { 1 };
        let mut to = len - 1;
        if to.is_multiple_of(4) {
            to -= 1;
        }
        (to > from).then_some((from, to - from))
    };
    let ((x, w), (y, h)) = (side(lw)?, side(lh)?);
    Some(Box3 { level: l, x, y, w, h, z, n })
}

/* ---- the expected texels -------------------------------------------- */

/// What the texture holds: per (level, layer), its units (texels, or blocks
/// of a format stored compressed), row-major.
type Image = BTreeMap<(u32, u32), Vec<Vec<u8>>>;

/// The units of a rectangle: (in a level's grid) x, y, width, height.
fn grid(f: &Format, b: &Box3) -> (u32, u32, u32, u32) {
    match f.kind {
        Kind::Blocks(_) => (b.x / 4, b.y / 4, b.w.div_ceil(4), b.h.div_ceil(4)),
        _ => (b.x, b.y, b.w, b.h),
    }
}

fn grid_width(f: &Format, lw: u32) -> u32 {
    match f.kind {
        Kind::Blocks(_) => lw.div_ceil(4),
        _ => lw,
    }
}

/// The data GL is handed for box `b` (all its layers), with upload number
/// `salt`, and the units it puts in `image`.
fn data(f: &Format, s: &Shape, b: &Box3, salt: u32, image: &mut Image) -> Vec<u8> {
    let (lw, lh, _) = s.level(b.level);
    let mut out = Vec::new();
    for z in b.z..b.z + b.n {
        let units = image.entry((b.level, z)).or_insert_with(|| {
            let n = match f.kind {
                Kind::Blocks(_) => lw.div_ceil(4) * lh.div_ceil(4),
                _ => lw * lh,
            };
            vec![Vec::new(); n as usize]
        });
        let stride = grid_width(f, lw);
        /* another number for every texel or block of the upload */
        let number = |x: u32, y: u32| x + stride * (y + lh * z) + 97 * b.level + 131 * salt;
        match f.kind {
            Kind::Plain(p) => {
                for y in b.y..b.y + b.h {
                    for x in b.x..b.x + b.w {
                        out.extend(p.source(number(x, y)));
                        units[(y * stride + x) as usize] = p.stored_texel(number(x, y));
                    }
                }
            }
            Kind::Blocks(n) => {
                let (bx, by, bw, bh) = grid(f, b);
                for y in by..by + bh {
                    for x in bx..bx + bw {
                        let k = block(number(x, y), n);
                        out.extend(&k);
                        units[(y * stride + x) as usize] = k;
                    }
                }
            }
            Kind::Decoded(d, n) => {
                let (bx, by, bw, bh) = (b.x / 4, b.y / 4, b.w.div_ceil(4), b.h.div_ceil(4));
                for y in by..by + bh {
                    for x in bx..bx + bw {
                        let k = block(number(x, y), n);
                        out.extend(&k);
                        for (i, t) in decode(d, &k).into_iter().enumerate() {
                            let (tx, ty) = (x * 4 + i as u32 % 4, y * 4 + i as u32 / 4);
                            if tx < lw && ty < lh {
                                units[(ty * lw + tx) as usize] = t;
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/* ---- the GL calls --------------------------------------------------- */

fn gl_result(what: &str) -> Result<(), String> {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    (e == GL_NO_ERROR).then_some(()).ok_or_else(|| format!("{what}: GL error 0x{e:x}"))
}

/// glTexImage* of box `b`, a whole level (one face of a cube).
fn tex_image(f: &Format, s: &Shape, b: &Box3, data: &[u8]) -> Result<(), String> {
    let (l, w, h, d, n) = (b.level as GLint, b.w as GLsizei, b.h as GLsizei, b.n as GLsizei, data.len() as GLsizei);
    let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + b.z;
    let target = if s.target == Target::Cube { face } else { s.gl() };
    let (i, p) = (f.internal, data.as_ptr().cast::<c_void>());
    // SAFETY: plain GL calls; `data` holds the box's texels or blocks.
    unsafe {
        match f.kind {
            Kind::Plain(x) if s.takes_layers() => glTexImage3D(target, l, i as GLint, w, h, d, 0, x.format, x.type_, p),
            Kind::Plain(x) => glTexImage2D(target, l, i as GLint, w, h, 0, x.format, x.type_, p),
            _ if s.takes_layers() => glCompressedTexImage3D(target, l, i, w, h, d, 0, n, p),
            _ => glCompressedTexImage2D(target, l, i, w, h, 0, n, p),
        }
    }
    gl_result("the image upload")
}

/// glTexSubImage* of box `b` (one face of a cube).
fn tex_sub_image(f: &Format, s: &Shape, b: &Box3, data: &[u8]) -> Result<(), String> {
    let (l, n) = (b.level as GLint, data.len() as GLsizei);
    let (x, y, z) = (b.x as GLint, b.y as GLint, b.z as GLint);
    let (w, h, d) = (b.w as GLsizei, b.h as GLsizei, b.n as GLsizei);
    let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + b.z;
    let target = if s.target == Target::Cube { face } else { s.gl() };
    let (i, p) = (f.internal, data.as_ptr().cast::<c_void>());
    // SAFETY: as in `tex_image`.
    unsafe {
        match f.kind {
            Kind::Plain(q) if s.takes_layers() => glTexSubImage3D(target, l, x, y, z, w, h, d, q.format, q.type_, p),
            Kind::Plain(q) => glTexSubImage2D(target, l, x, y, w, h, q.format, q.type_, p),
            _ if s.takes_layers() => glCompressedTexSubImage3D(target, l, x, y, z, w, h, d, i, n, p),
            _ => glCompressedTexSubImage2D(target, l, x, y, w, h, i, n, p),
        }
    }
    gl_result("the sub-upload")
}

/// Upload box `b`: a cube's faces one call each.
fn upload_box(
    f: &Format,
    s: &Shape,
    b: &Box3,
    salt: u32,
    image: &mut Image,
    call: fn(&Format, &Shape, &Box3, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    if s.target == Target::Cube {
        for z in b.z..b.z + b.n {
            let face = Box3 { z, n: 1, ..*b };
            let bytes = data(f, s, &face, salt, image);
            call(f, s, &face, &bytes)?;
        }
        return Ok(());
    }
    let bytes = data(f, s, b, salt, image);
    call(f, s, b, &bytes)
}

fn whole(s: &Shape, level: u32) -> Box3 {
    let (w, h, d) = s.level(level);
    Box3 { level, x: 0, y: 0, w, h, z: 0, n: d }
}

/* ---- the descriptor and the storage --------------------------------- */

/// The words of slot `slot`'s descriptor in the stream, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

/// The programs, one per (target, sampler prefix).
type Programs = HashMap<(Target, &'static str), GLuint>;

/// A quad that samples the texture on unit 0; the descriptors of its kick:
/// slot 0's and, for a 128-bit texture, the companion's.
fn draw(f: &Format, s: &Shape, programs: &mut Programs) -> Result<(Vec<u32>, Option<Vec<u32>>), String> {
    let p = *programs.entry((s.target, f.sampler)).or_insert_with(|| {
        let (dim, coord) = match s.target {
            Target::Flat => ("2D", "vec2(0.3, 0.5)"),
            Target::Cube => ("Cube", "vec3(0.3, 0.5, 0.7)"),
            Target::Array => ("2DArray", "vec3(0.3, 0.5, 1.0)"),
            Target::Volume => ("3D", "vec3(0.3, 0.5, 0.7)"),
        };
        let q = f.sampler;
        let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
        let fs = format!(
            "#version 300 es\nprecision highp float;\nprecision highp int;\nuniform highp {q}sampler{dim} s;\n\
             out {q}vec4 o;\nvoid main() {{ o = texture(s, {coord}); }}\n"
        );
        // SAFETY: plain GL calls.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
            glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
            glBindAttribLocation(p, 0, c"p".as_ptr());
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "{fs}: link failed");
            p
        }
    });
    with_platform(|x| x.kicks.clear());
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    gl_result("the draw")?;
    let stream = with_platform(|x| x.kicks.last().cloned()).ok_or("the draw produced no kick")?;
    let stream = writes(&stream);
    let d = descriptor(&stream, 0).ok_or("no descriptor in slot 0")?;
    Ok((d, (1..32).find_map(|slot| descriptor(&stream, slot))))
}

fn align(v: u32, a: u32) -> u32 {
    v.div_ceil(a) * a
}

/// Is every unit of `image` at the position the descriptor of a draw gives?
fn check(f: &Format, s: &Shape, image: &Image, programs: &mut Programs) -> Result<(), String> {
    let (d, companion) = draw(f, s, programs)?;
    let word = |reg: u32| d[reg as usize / 4];
    let unit_bytes = image.values().next().and_then(|u| u.first()).map_or(0, Vec::len) as u32;
    let blocks = matches!(f.kind, Kind::Blocks(_));
    /* a 128-bit texel's halves are in two planes of 8 bytes a texel */
    let plane = unit_bytes.min(if blocks { 16 } else { 8 });
    let (lw0, lh0, _) = s.level(0);
    if !blocks {
        let tiled = texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED);
        if word(GC_TEXDESC_CONFIG0) & texdesc_addressing_mode(3) != tiled {
            return Err("ADDRESSING is not TILED".into());
        }
        if word(GC_TEXDESC_CONFIG1) & texdesc_halign(7) != texdesc_halign(GC_TEXTURE_HALIGN_SIXTEEN) {
            return Err("HALIGN is not SIXTEEN".into());
        }
        let pitch = align(lw0, 16) * plane;
        let want = (pitch, pitch * align(lh0, 4));
        let got = (word(GC_TEXDESC_LINEAR_STRIDE), word(GC_TEXDESC_SLICE));
        if got != want {
            return Err(format!("LINEAR_STRIDE and SLICE are {got:?}, not {want:?}"));
        }
    }
    if (unit_bytes == 16 && !blocks) != companion.is_some() {
        return Err(format!("a companion descriptor: {}", companion.is_some()));
    }
    for (&(level, layer), units) in image {
        let (lw, lh, _) = s.level(level);
        let gw = grid_width(f, lw);
        let pw = align(lw, 16);
        let layer_bytes = if blocks { gw * lh.div_ceil(4) * unit_bytes } else { pw * align(lh, 4) * plane };
        for (i, want) in units.iter().enumerate() {
            let (x, y) = (i as u32 % gw, i as u32 / gw);
            let at = if blocks {
                i as u32 * unit_bytes
            } else {
                (((y / 4) * (pw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * plane
            };
            let from = |d: &[u32]| {
                let base = u64::from(d[texdesc_lod_addr(level) as usize / 4]);
                read_gpu(base + u64::from(layer * layer_bytes + at), if blocks { unit_bytes } else { plane } as usize)
            };
            let mut got = from(&d);
            if let Some(c) = &companion {
                got.extend(from(c));
            }
            if got != *want {
                let what = if blocks { "block" } else { "texel" };
                return Err(format!("level {level} layer {layer} {what} ({x}, {y}) holds {got:02x?}, not {want:02x?}"));
            }
        }
    }
    Ok(())
}

/* ---- the sweep ------------------------------------------------------ */

/// One texture: upload by `call`, check, sub-upload, check.
fn run(f: &Format, s: &Shape, call: Call, programs: &mut Programs) -> Result<(), String> {
    let compressed = !matches!(f.kind, Kind::Plain(_));
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; one name.
    unsafe {
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(s.gl(), name);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexParameteri(s.gl(), GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(s.gl(), GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    let result = (|| {
        gl_result("the texture object")?;
        let mut image = Image::new();
        if call == Call::Storage {
            let (n, w, h) = (s.levels() as GLsizei, s.w as GLsizei, s.h as GLsizei);
            // SAFETY: plain GL calls.
            unsafe {
                if s.takes_layers() {
                    glTexStorage3D(s.gl(), n, f.internal, w, h, s.d as GLsizei);
                } else {
                    glTexStorage2D(s.gl(), n, f.internal, w, h);
                }
            }
            gl_result("glTexStorage")?;
        }
        for level in 0..s.levels() {
            let b = whole(s, level);
            let how = if call == Call::Image { tex_image } else { tex_sub_image };
            upload_box(f, s, &b, 0, &mut image, how).map_err(|e| format!("level {level}: {e}"))?;
        }
        check(f, s, &image, programs).map_err(|e| format!("after the upload: {e}"))?;
        for level in 0..s.levels() {
            if let Some(b) = sub_box(s, level, compressed) {
                upload_box(f, s, &b, 1, &mut image, tex_sub_image).map_err(|e| format!("level {level}: {e}"))?;
            }
        }
        check(f, s, &image, programs).map_err(|e| format!("after the sub-uploads: {e}"))
    })();
    // SAFETY: plain GL calls; the name made above.
    unsafe {
        glDeleteTextures(1, &name);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    result
}

/// Does GL allow `f` on `target`?
fn allowed(f: &Format, target: Target) -> bool {
    match f.kind {
        Kind::Plain(_) => true,
        /* no ETC2 or EAC 3D texture (ES 3.0 3.8.6), and ETC1 (an ES 2.0
         * extension) is 2D and cube only */
        _ => target != Target::Volume && (f.internal != GL_ETC1_RGB8_OES || target != Target::Array),
    }
}

fn sweep(target: Target) {
    on_gc7000(|| {
        let mut programs = Programs::new();
        let mut failures = Vec::new();
        for f in formats() {
            if !allowed(&f, target) {
                continue;
            }
            for call in CALLS {
                /* ETC1 has no glTexStorage form */
                if call == Call::Storage && f.internal == GL_ETC1_RGB8_OES {
                    continue;
                }
                let known = KNOWN_FAILURES.contains(&(f.name, call));
                for s in Shape::sizes(target) {
                    let case = format!("{} {target:?} {call:?} {}x{}x{}", f.name, s.w, s.h, s.d);
                    match run(&f, &s, call, &mut programs) {
                        Err(e) if known => {
                            /* straight to stderr: shown for a passing test too */
                            let _ = writeln!(std::io::stderr(), "known failure: {case}: {e}");
                        }
                        Err(e) => failures.push(format!("{case}: {e}")),
                        Ok(()) if known => failures.push(format!("{case}: passes, take it off KNOWN_FAILURES")),
                        Ok(()) => {}
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{} failed:\n{}", failures.len(), failures.join("\n"));
    });
}

#[test]
fn every_format_uploads_into_a_2d_texture() {
    sweep(Target::Flat);
}

#[test]
fn every_format_uploads_into_a_cube_map() {
    sweep(Target::Cube);
}

#[test]
fn every_format_uploads_into_a_2d_array() {
    sweep(Target::Array);
}

#[test]
fn every_format_uploads_into_a_3d_texture() {
    sweep(Target::Volume);
}
