// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): dEQP-GLES3 texture.units' many-cube
//! and mixed draws on the owned tiled storage (issue #24,
//! docs/notes/gc-tiled-storage.md).
//!
//! The X2 families gc-units-cube-mixed (all_units.only_cube.1-3,
//! all_units.mixed.3 and .7) and gc-units-cube-residual
//! (2_units.only_cube.3, all_units.only_cube.0) ended 'Image comparison
//! failed' while every mipmapped cube, 2D array, 3D texture and wide texture
//! was sampled from a tiled twin under a 16 MiB, 16-entry budget: the twins
//! of one draw pushed each other out (tests/es3_gc_units_cube.rs). With
//! `vivante::owned::set_enabled(true)` such a texture is one TILED resource
//! and has no twin. This file replays each of those cases' textures as
//! dEQP makes them (es3fTextureUnitTests.cpp: the type, the sized format and
//! the minification filter of every texture from the case's `de::Random`
//! seed, the full mip chain, cube faces outer and levels inner, glTexImage
//! with glu::getTransferFormat's pair, the texture-per-unit table, one
//! texture on two units where the case has it) and draws them in one quad
//! with every unit summed. After each draw it checks that
//!
//! - each unit's descriptor names its own texture's storage, the one
//!   allocation the GL core keeps for it: for an owned texture ADDRESSING
//!   TILED, HALIGN SIXTEEN, level 0's stride and layer step, and every level
//!   the binding hands over at its `owned::layout_of` offset (a 128-bit
//!   texture's companion at every level's second plane); for a texture that
//!   stays linear (a plain 2D texture of narrow texels) level 0 inside its
//!   storage;
//! - no level address of any descriptor points into an allocation that is
//!   freed or into one that is not the texture's own, also when the case
//!   follows another one whose textures were deleted (dEQP runs the cases
//!   one after the other in one context);
//! - no allocation other than a texture's storage holds that texture's
//!   first 4x4 tile: no tiled copy was made.
//!
//! Not here: all_units.only_cube.1 and .3. Each has a GL_R32F cube, which
//! `owned::layout_of` keeps linear (src/vivante/owned.rs:108-111, the
//! class every depth texture is stored in), so it is still sampled from a
//! tiled twin (src/vivante/texture.rs:486, `tiled_copy::lookup`). Its case
//! belongs with retire-twin (issue #24).
//!
//! The host OSAL reads every pixel black, so the pixels are the board's to
//! say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_cube_mixed
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3_formats::{pack_r11g11b10f, pack_rgb9e5, texel_bytes};
use yakogl::gl::names;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_upload.rs), which
 * also keeps what was freed ------------------------------------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    /// Every allocation freed: GPU address and size. The bump allocator
    /// never hands an address out twice, so one of these is never live again.
    freed: Vec<(u64, usize)>,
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
        if m.impl_.is_null() {
            return;
        }
        match p.allocs.remove(&m.gpu) {
            Some(a) => p.freed.push((m.gpu, a.size)),
            None => p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu)),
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
        /* before any texture has storage, and for every test of this file */
        owned::set_enabled(true);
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
    owned::set_enabled(false);
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        p.freed.clear();
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- GL plumbing -------------------------------------------------------- */

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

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

/* ---- the cases ---------------------------------------------------------- */

/// A texture's target, as es3fTextureUnitTests.cpp sizes it: 2D 128x128,
/// cube 256x256, 2D array 64x64x4, 3D 32x32x32, each with its full chain.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ty {
    D2,
    Cube,
    Arr,
    D3,
}
use Ty::*;

impl Ty {
    fn target(self) -> GLenum {
        match self {
            D2 => GL_TEXTURE_2D,
            Cube => GL_TEXTURE_CUBE_MAP,
            Arr => GL_TEXTURE_2D_ARRAY,
            D3 => GL_TEXTURE_3D,
        }
    }
    fn textype(self) -> u8 {
        match self {
            D2 => GLES_TEXTYPE_2D,
            Cube => GLES_TEXTYPE_CUBE,
            Arr => GLES_TEXTYPE_2D_ARRAY,
            D3 => GLES_TEXTYPE_3D,
        }
    }
    /// Level 0's width (= height) and its layers: an array's, a volume's
    /// depth; 1 for a 2D texture and a cube (whose faces are its own).
    fn size(self) -> (u32, u32) {
        match self {
            D2 => (128, 1),
            Cube => (256, 1),
            Arr => (64, 4),
            D3 => (32, 32),
        }
    }
    fn levels(self) -> u8 {
        let (w, d) = self.size();
        (32 - w.max(d).leading_zeros()) as u8
    }
    /// Layers level `l` holds.
    fn level_layers(self, l: u32) -> u32 {
        match self {
            D2 => 1,
            Cube => 6,
            Arr => 4,
            D3 => (32 >> l).max(1),
        }
    }
    fn sampler(self) -> &'static str {
        match self {
            D2 => "sampler2D",
            Cube => "samplerCube",
            Arr => "sampler2DArray",
            D3 => "sampler3D",
        }
    }
    fn coord(self) -> &'static str {
        match self {
            D2 => "v.xy",
            Cube => "vec3(1.0, v.y, v.x)",
            Arr => "vec3(v.xy, 1.0)",
            D3 => "vec3(v.xy, 0.4)",
        }
    }
}

/* the minification filters of the case table */
const N: GLenum = GL_NEAREST;
const L: GLenum = GL_LINEAR;
const NMN: GLenum = GL_NEAREST_MIPMAP_NEAREST;
const LMN: GLenum = GL_LINEAR_MIPMAP_NEAREST;
const NML: GLenum = GL_NEAREST_MIPMAP_LINEAR;
const LML: GLenum = GL_LINEAR_MIPMAP_LINEAR;

/// One dEQP-GLES3.functional.texture.units case: its textures (type, sized
/// format, minification filter) and the texture each unit samples. Taken
/// from the case's `de::Random(deUint32Hash(index))` in
/// es3fTextureUnitTests.cpp (TextureUnitCase::init) with
/// GL_MAX_TEXTURE_IMAGE_UNITS 16.
struct Case {
    name: &'static str,
    textures: &'static [(Ty, GLenum, GLenum)],
    units: &'static [usize],
}

const UNITS2_ONLY_CUBE_2: Case =
    Case { name: "2_units.only_cube.2", textures: &[(Cube, GL_RGB8, LML), (Cube, GL_RGB10_A2UI, NMN)], units: &[0, 1] };

const UNITS2_ONLY_CUBE_3: Case =
    Case { name: "2_units.only_cube.3", textures: &[(Cube, GL_R8_SNORM, NMN), (Cube, GL_RGB32F, N)], units: &[0, 1] };

const ALL_ONLY_CUBE_0: Case = Case {
    name: "all_units.only_cube.0",
    textures: &[
        (Cube, GL_RG8_SNORM, NML),
        (Cube, GL_RGBA8UI, NMN),
        (Cube, GL_RGBA16I, NMN),
        (Cube, GL_RGBA8I, N),
        (Cube, GL_R8_SNORM, N),
        (Cube, GL_RGB9_E5, L),
        (Cube, GL_RGBA8, NML),
        (Cube, GL_RGB8I, N),
        (Cube, GL_RGBA8UI, NMN),
        (Cube, GL_RGB8UI, NMN),
        (Cube, GL_RGBA16F, LML),
        (Cube, GL_RGB16UI, N),
        (Cube, GL_R8UI, N),
        (Cube, GL_R8_SNORM, L),
        (Cube, GL_RGB5_A1, LML),
        (Cube, GL_RG16UI, NMN),
    ],
    units: &[15, 9, 5, 2, 11, 3, 4, 12, 13, 1, 8, 14, 6, 7, 10, 0],
};

const ALL_ONLY_CUBE_2: Case = Case {
    name: "all_units.only_cube.2",
    textures: &[
        (Cube, GL_RGB8, LML),
        (Cube, GL_RGB10_A2UI, NMN),
        (Cube, GL_RGB8UI, NMN),
        (Cube, GL_RGB16I, NMN),
        (Cube, GL_RG8, LMN),
        (Cube, GL_RGBA32F, N),
        (Cube, GL_R8, LML),
        (Cube, GL_RGBA16I, N),
        (Cube, GL_RG8UI, NMN),
        (Cube, GL_RG8I, NMN),
        (Cube, GL_RG16UI, NMN),
        (Cube, GL_RGBA8_SNORM, LMN),
        (Cube, GL_RG16I, N),
        (Cube, GL_RGB8, N),
        (Cube, GL_RG16F, LML),
        (Cube, GL_R32UI, NMN),
    ],
    units: &[6, 2, 3, 1, 11, 12, 15, 7, 0, 5, 8, 9, 13, 10, 4, 14],
};

const ALL_MIXED_3: Case = Case {
    name: "all_units.mixed.3",
    textures: &[
        (Cube, GL_R8_SNORM, NML),
        (Arr, GL_RG16F, N),
        (Arr, GL_RG16I, NMN),
        (D2, GL_R11F_G11F_B10F, L),
        (D2, GL_RG16I, N),
        (Cube, GL_RGB16F, LMN),
        (Cube, GL_R8I, N),
        (Arr, GL_R11F_G11F_B10F, LMN),
        (D3, GL_RGB565, NMN),
        (Cube, GL_RGBA16I, NMN),
        (Arr, GL_RGBA8UI, N),
        (Arr, GL_RGB5_A1, NML),
        (Cube, GL_RGBA32UI, NMN),
        (D2, GL_R32UI, N),
        (Arr, GL_RGBA16F, NML),
        (Cube, GL_RGBA16F, NMN),
    ],
    units: &[15, 9, 3, 14, 11, 13, 12, 4, 2, 8, 7, 0, 5, 1, 6, 10],
};

/// Fifteen textures on sixteen units: texture 1, a 128-bit cube, on units
/// 11 and 15.
const ALL_MIXED_7: Case = Case {
    name: "all_units.mixed.7",
    textures: &[
        (D2, GL_RGB10_A2, LML),
        (Cube, GL_RGBA32UI, NMN),
        (Cube, GL_RGBA32F, N),
        (D2, GL_R8UI, N),
        (Cube, GL_R8, NML),
        (Cube, GL_RGBA8, N),
        (Arr, GL_RGBA32UI, NMN),
        (D2, GL_R16I, NMN),
        (Arr, GL_RGB8I, N),
        (D3, GL_RGB16I, NMN),
        (D3, GL_SRGB8_ALPHA8, LML),
        (Arr, GL_R8I, N),
        (Arr, GL_RG32UI, N),
        (Arr, GL_RG32I, N),
        (D3, GL_RGB9_E5, LMN),
    ],
    units: &[3, 13, 10, 8, 11, 7, 5, 4, 6, 12, 0, 1, 14, 9, 2, 1],
};

/// glu::getTransferFormat's (format, type) for a sized format of the table.
fn transfer(internal: GLenum) -> (GLenum, GLenum) {
    match internal {
        GL_RGBA32F => (GL_RGBA, GL_FLOAT),
        GL_RGB32F => (GL_RGB, GL_FLOAT),
        GL_RGBA16F => (GL_RGBA, GL_HALF_FLOAT),
        GL_RGB16F => (GL_RGB, GL_HALF_FLOAT),
        GL_RG16F => (GL_RG, GL_HALF_FLOAT),
        GL_R16F => (GL_RED, GL_HALF_FLOAT),
        GL_RG32F => (GL_RG, GL_FLOAT),
        GL_R32F => (GL_RED, GL_FLOAT),
        GL_RGBA4 => (GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4),
        GL_RGBA8 | GL_SRGB8_ALPHA8 => (GL_RGBA, GL_UNSIGNED_BYTE),
        GL_RGB8 | GL_SRGB8 => (GL_RGB, GL_UNSIGNED_BYTE),
        GL_RG8 => (GL_RG, GL_UNSIGNED_BYTE),
        GL_R8 => (GL_RED, GL_UNSIGNED_BYTE),
        GL_RGBA8_SNORM => (GL_RGBA, GL_BYTE),
        GL_RGB8_SNORM => (GL_RGB, GL_BYTE),
        GL_RG8_SNORM => (GL_RG, GL_BYTE),
        GL_R8_SNORM => (GL_RED, GL_BYTE),
        GL_RGB10_A2 => (GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV),
        GL_RGB10_A2UI => (GL_RGBA_INTEGER, GL_UNSIGNED_INT_2_10_10_10_REV),
        GL_RGB5_A1 => (GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1),
        GL_RGB565 => (GL_RGB, GL_UNSIGNED_SHORT_5_6_5),
        GL_R11F_G11F_B10F => (GL_RGB, GL_UNSIGNED_INT_10F_11F_11F_REV),
        GL_RGB9_E5 => (GL_RGB, GL_UNSIGNED_INT_5_9_9_9_REV),
        GL_RGBA32UI => (GL_RGBA_INTEGER, GL_UNSIGNED_INT),
        GL_RG32UI => (GL_RG_INTEGER, GL_UNSIGNED_INT),
        GL_R32UI => (GL_RED_INTEGER, GL_UNSIGNED_INT),
        GL_RGB32UI => (GL_RGB_INTEGER, GL_UNSIGNED_INT),
        GL_RGBA32I => (GL_RGBA_INTEGER, GL_INT),
        GL_RGB32I => (GL_RGB_INTEGER, GL_INT),
        GL_RG32I => (GL_RG_INTEGER, GL_INT),
        GL_R32I => (GL_RED_INTEGER, GL_INT),
        GL_R16UI => (GL_RED_INTEGER, GL_UNSIGNED_SHORT),
        GL_RGBA16UI => (GL_RGBA_INTEGER, GL_UNSIGNED_SHORT),
        GL_RGB16UI => (GL_RGB_INTEGER, GL_UNSIGNED_SHORT),
        GL_RG16UI => (GL_RG_INTEGER, GL_UNSIGNED_SHORT),
        GL_RGBA16I => (GL_RGBA_INTEGER, GL_SHORT),
        GL_RGB16I => (GL_RGB_INTEGER, GL_SHORT),
        GL_RG16I => (GL_RG_INTEGER, GL_SHORT),
        GL_R16I => (GL_RED_INTEGER, GL_SHORT),
        GL_RGBA8UI => (GL_RGBA_INTEGER, GL_UNSIGNED_BYTE),
        GL_RGB8UI => (GL_RGB_INTEGER, GL_UNSIGNED_BYTE),
        GL_RG8UI => (GL_RG_INTEGER, GL_UNSIGNED_BYTE),
        GL_R8UI => (GL_RED_INTEGER, GL_UNSIGNED_BYTE),
        GL_RGBA8I => (GL_RGBA_INTEGER, GL_BYTE),
        GL_RGB8I => (GL_RGB_INTEGER, GL_BYTE),
        GL_RG8I => (GL_RG_INTEGER, GL_BYTE),
        GL_R8I => (GL_RED_INTEGER, GL_BYTE),
        _ => panic!("no transfer pair for 0x{internal:x}"),
    }
}

/// The sampler prefix GLSL wants for the format: an integer texture is read
/// by an isampler or a usampler.
fn sampler_prefix(internal: GLenum) -> &'static str {
    match transfer(internal) {
        (GL_RGBA_INTEGER | GL_RGB_INTEGER | GL_RG_INTEGER | GL_RED_INTEGER, GL_BYTE | GL_SHORT | GL_INT) => "i",
        (GL_RGBA_INTEGER | GL_RGB_INTEGER | GL_RG_INTEGER | GL_RED_INTEGER, _) => "u",
        _ => "",
    }
}

fn components(format: GLenum) -> u32 {
    match format {
        GL_RED | GL_RED_INTEGER => 1,
        GL_RG | GL_RG_INTEGER => 2,
        GL_RGB | GL_RGB_INTEGER => 3,
        _ => 4,
    }
}

/// A well-mixed 32-bit value of its arguments.
fn hash(v: &[u32]) -> u32 {
    let mut h = 0x811c_9dc5u32;
    for x in v {
        h = (h ^ x).wrapping_mul(0x0100_0193);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2c1b_3c6d);
        h ^= h >> 12;
    }
    h
}

/// The upload of layer `layer` of level `l` of texture `id`: `w x h` texels
/// in (format, type), each from a hash of all of those, so no two textures
/// (and no two places of one) hold the same bytes. Floats and halves stay
/// finite, the packed floats are packed from finite values.
fn image(id: u32, l: u32, layer: u32, w: u32, h: u32, format: GLenum, type_: GLenum) -> Vec<u8> {
    let comps = components(format);
    let mut out = Vec::with_capacity((w * h) as usize * texel_bytes(format, type_));
    for y in 0..h {
        for x in 0..w {
            let c = |k: u32| hash(&[id, l, layer, x, y, k]);
            match type_ {
                GL_FLOAT => (0..comps).for_each(|k| out.extend((1.0 + (c(k) & 0xffff) as f32).to_le_bytes())),
                GL_HALF_FLOAT => (0..comps).for_each(|k| out.extend((0x3c00 | (c(k) & 0x3ff) as u16).to_le_bytes())),
                GL_UNSIGNED_INT_10F_11F_11F_REV | GL_UNSIGNED_INT_5_9_9_9_REV => {
                    let f = |k: u32| 1.0 + (c(k) & 0xff) as f32 / 16.0;
                    let p = if type_ == GL_UNSIGNED_INT_5_9_9_9_REV { pack_rgb9e5 } else { pack_r11g11b10f };
                    out.extend(p(f(0), f(1), f(2)).to_le_bytes());
                }
                GL_UNSIGNED_INT_2_10_10_10_REV => out.extend(c(0).to_le_bytes()),
                GL_UNSIGNED_SHORT_5_5_5_1 | GL_UNSIGNED_SHORT_5_6_5 | GL_UNSIGNED_SHORT_4_4_4_4 => {
                    out.extend((c(0) as u16).to_le_bytes())
                }
                GL_UNSIGNED_BYTE | GL_BYTE => (0..comps).for_each(|k| out.push(c(k) as u8)),
                GL_UNSIGNED_SHORT | GL_SHORT => (0..comps).for_each(|k| out.extend((c(k) as u16).to_le_bytes())),
                _ => (0..comps).for_each(|k| out.extend(c(k).to_le_bytes())),
            }
        }
    }
    out
}

/// What the GL core holds for texture `name` once the case uploaded it.
struct Storage {
    gpu: u64,
    size: usize,
    /// Its row pitch and level 0's offset as a linear chain (a texture that
    /// is not owned).
    chain_pitch: u32,
    level0: u32,
    bpp: u32,
    /// The layout `owned::layout_of` gives it; `None`: the GL core's linear
    /// chain.
    layout: Option<Layout>,
}

fn storage_of(name: GLuint, ty: Ty) -> Storage {
    let c = yakogl::gl::context::current().expect("a current context");
    let slot = names::slot_of(c, names::Kind::Texture, name).expect("the texture's slot");
    let t = &c.objs_ref().textures[slot as usize];
    let (w, layers) = ty.size();
    assert_eq!((t.target, t.width, t.height), (ty.target(), w, w), "texture {name}: as made");
    assert_eq!(t.chain_levels, ty.levels(), "texture {name}: its whole chain");
    Storage {
        gpu: t.mem.gpu,
        size: t.mem.size,
        chain_pitch: t.chain_pitch,
        level0: t.level_off[0],
        bpp: u32::from(t.bpp),
        layout: owned::layout_of(ty.textype(), t.texfmt, w, w, layers, ty.levels()),
    }
}

/// The program dEQP's MultiTexShader stands for: every unit's sampler of
/// its texture's type, summed.
fn program(case: &Case) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nout highp vec2 v;\nvoid main() { v = p.xy * 0.5 + 0.5; gl_Position = p; }\n";
    let mut fs = String::from("#version 300 es\nprecision highp float;\nin highp vec2 v;\nout vec4 o;\n");
    for (u, &k) in case.units.iter().enumerate() {
        let (ty, internal, _) = case.textures[k];
        fs += &format!("uniform highp {}{} s{u};\n", sampler_prefix(internal), ty.sampler());
    }
    fs += "void main() {\n  o = vec4(0.0);\n";
    for (u, &k) in case.units.iter().enumerate() {
        fs += &format!("  o += vec4(texture(s{u}, {}));\n", case.textures[k].0.coord());
    }
    fs += "}\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{}: link failed", case.name);
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The words of slot `slot`'s descriptor in the stream, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

fn word(d: &[u32], reg: u32) -> u32 {
    d[reg as usize / 4]
}

/// Set up the case's textures as TextureUnitCase::render does (bind on each
/// unit in turn; the first time a texture is bound, its parameters, then
/// its images), draw one quad and check its descriptors. `id0` tells this
/// case's texels from every other case's. Returns the texture names and the
/// program, for [`delete`].
fn run(case: &Case, id0: u32) -> (Vec<GLuint>, GLuint) {
    let mut names = vec![0 as GLuint; case.textures.len()];
    let mut set_up = vec![false; case.textures.len()];
    // SAFETY: plain GL calls; each image holds its level's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(names.len() as GLsizei, names.as_mut_ptr());
        for (u, &k) in case.units.iter().enumerate() {
            let (ty, internal, min) = case.textures[k];
            let target = ty.target();
            glActiveTexture(GL_TEXTURE0 + u as GLenum);
            glBindTexture(target, names[k]);
            if set_up[k] {
                continue;
            }
            set_up[k] = true;
            glTexParameteri(target, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
            glTexParameteri(target, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
            glTexParameteri(target, GL_TEXTURE_MIN_FILTER, min as GLint);
            glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            let (format, type_) = transfer(internal);
            let id = id0 + k as u32;
            let (w0, d0) = ty.size();
            let internal = internal as GLint;
            let faces = if ty == Cube { 6 } else { 1 };
            for face in 0..faces {
                for l in 0..u32::from(ty.levels()) {
                    let w = (w0 >> l).max(1);
                    let (wi, li) = (w as GLsizei, l as GLint);
                    match ty {
                        D2 => {
                            let img = image(id, l, 0, w, w, format, type_);
                            glTexImage2D(target, li, internal, wi, wi, 0, format, type_, img.as_ptr().cast());
                        }
                        Cube => {
                            let img = image(id, l, face, w, w, format, type_);
                            let f = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
                            glTexImage2D(f, li, internal, wi, wi, 0, format, type_, img.as_ptr().cast());
                        }
                        Arr | D3 => {
                            let d = if ty == Arr { d0 } else { ty.level_layers(l) };
                            let img: Vec<u8> = (0..d).flat_map(|z| image(id, l, z, w, w, format, type_)).collect();
                            let di = d as GLsizei;
                            glTexImage3D(target, li, internal, wi, wi, di, 0, format, type_, img.as_ptr().cast());
                        }
                    }
                    no_error(&format!("{}: texture {k} face {face} level {l}", case.name));
                }
            }
        }
    }
    let p = program(case);
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glUseProgram(p);
        for u in 0..case.units.len() {
            let name = CString::new(format!("s{u}")).unwrap();
            glUniform1i(glGetUniformLocation(p, name.as_ptr()), u as GLint);
        }
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error(&format!("{}: draw", case.name));
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    no_error(&format!("{}: glFinish", case.name));
    let stream = with_platform(|p| {
        assert!(p.kicks.len() > kicks0, "{}: the quad produced no kick", case.name);
        writes(p.kicks.last().unwrap())
    });
    let storages: Vec<Storage> = names.iter().zip(case.textures).map(|(n, t)| storage_of(*n, t.0)).collect();
    check(case, &stream, &storages);
    (names, p)
}

/// Delete what [`run`] made, as the end of a dEQP case does.
fn delete((names, p): (Vec<GLuint>, GLuint)) {
    // SAFETY: plain GL calls on the names `run` made.
    unsafe {
        glUseProgram(0);
        glDeleteProgram(p);
        glDeleteTextures(names.len() as GLsizei, names.as_ptr());
        glFinish();
    }
    no_error("delete");
}

/// The first 4x4 tile of level 0, layer 0 of a texture, in tile order
/// (rows of 4 texels; 16 texels of one 8-byte plane for a 128-bit one): what
/// a tiled copy at either padding starts with.
fn first_tile(s: &Storage) -> Vec<u8> {
    match &s.layout {
        Some(l) => read_gpu(s.gpu, (16 * l.plane_bpp()) as usize),
        None => (0..4u64)
            .flat_map(|y| read_gpu(s.gpu + u64::from(s.level0) + y * u64::from(s.chain_pitch), (4 * s.bpp) as usize))
            .collect(),
    }
}

fn check(case: &Case, stream: &[(u32, u32)], storages: &[Storage]) {
    let name = case.name;
    let (live, freed) =
        with_platform(|p| (p.allocs.iter().map(|(g, a)| (*g, a.size)).collect::<Vec<_>>(), p.freed.clone()));
    let inside = |a: u64, (g, n): (u64, usize)| a >= g && a < g + n as u64;

    for (k, s) in storages.iter().enumerate() {
        assert!(live.contains(&(s.gpu, s.size)), "{name}: texture {k}'s storage 0x{:x} is live", s.gpu);
        if let Some(l) = &s.layout {
            assert!(s.size >= l.bytes as usize, "{name}: texture {k}'s storage holds its layout");
            assert_eq!(s.gpu % u64::from(l.align), 0, "{name}: texture {k}'s storage on its alignment");
        }
    }

    /* each unit's descriptor: its own texture's storage, its level table */
    let mut wide = Vec::new();
    for (u, &k) in case.units.iter().enumerate() {
        let (ty, internal, min) = case.textures[k];
        let s = &storages[k];
        let what = format!("{name} unit {u} (texture {k}, {ty:?} 0x{internal:x})");
        let d = descriptor(stream, u as u32).unwrap_or_else(|| panic!("{what}: a descriptor"));
        for l in 0..16 {
            let a = u64::from(word(&d, texdesc_lod_addr(l)));
            if a == 0 {
                continue;
            }
            assert!(!freed.iter().any(|f| inside(a, *f)), "{what}: level {l} at 0x{a:x}, in a freed allocation");
            assert!(inside(a, (s.gpu, s.size)), "{what}: level {l} at 0x{a:x}, outside its storage 0x{:x}", s.gpu);
        }
        let Some(layout) = &s.layout else {
            assert_eq!(
                u64::from(word(&d, texdesc_lod_addr(0))),
                s.gpu + u64::from(s.level0),
                "{what}: a linear texture's level 0"
            );
            continue;
        };
        assert_eq!(
            word(&d, GC_TEXDESC_CONFIG0) & texdesc_addressing_mode(0x3),
            texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
            "{what}: ADDRESSING TILED"
        );
        assert_eq!(
            word(&d, GC_TEXDESC_CONFIG1) & texdesc_halign(0x7),
            texdesc_halign(GC_TEXTURE_HALIGN_SIXTEEN),
            "{what}: HALIGN SIXTEEN"
        );
        let l0 = &layout.level[0];
        assert_eq!(word(&d, GC_TEXDESC_LINEAR_STRIDE), l0.pitch, "{what}: LINEAR_STRIDE");
        assert_eq!(word(&d, GC_TEXDESC_SLICE), l0.layer_stride, "{what}: SLICE");
        /* a mipmap filter hands every level over; the others level 0 at least */
        let mip = matches!(min, NMN | LMN | NML | LML);
        for l in 0..u32::from(layout.levels) {
            let a = u64::from(word(&d, texdesc_lod_addr(l)));
            let want = s.gpu + u64::from(layout.level[l as usize].off);
            if l == 0 || mip {
                assert_eq!(a, want, "{what}: level {l}'s address");
            } else {
                assert!(a == 0 || a == want, "{what}: level {l} at 0x{a:x}, not its 0x{want:x}");
            }
        }
        if layout.bpp == 16 {
            wide.push((what, d, s, *layout));
        }
    }

    /* every 128-bit unit's companion, after the fragment slots: plane 1 */
    let slots = case.units.len() as u32;
    let companions: Vec<Vec<u32>> = (slots..32).filter_map(|s| descriptor(stream, s)).collect();
    assert_eq!(companions.len(), wide.len(), "{name}: one companion per 128-bit unit");
    for (what, d, s, layout) in &wide {
        let plane1 =
            |l: u32| s.gpu + u64::from(layout.level[l as usize].off + layout.second_plane_offset(l as u8).unwrap());
        let c = companions
            .iter()
            .find(|c| u64::from(word(c, texdesc_lod_addr(0))) == plane1(0))
            .unwrap_or_else(|| panic!("{what}: no companion at its level 0's second plane"));
        for l in 0..u32::from(layout.levels) {
            let (a, p) = (word(d, texdesc_lod_addr(l)), word(c, texdesc_lod_addr(l)));
            if a != 0 {
                assert_eq!(u64::from(p), plane1(l), "{what}: its companion's level {l}");
            }
        }
    }

    /* no tiled copy: no other allocation holds a texture's first tile */
    let mut keys: HashMap<[u8; 16], Vec<(usize, Vec<u8>)>> = HashMap::new();
    for (k, s) in storages.iter().enumerate() {
        let tile = first_tile(s);
        assert!(tile.iter().any(|b| *b != 0), "{name}: texture {k}'s first tile holds its texels");
        keys.entry(tile[..16].try_into().unwrap()).or_default().push((k, tile));
    }
    for (g, size) in &live {
        let mem = read_gpu(*g, *size);
        for at in (0..size.saturating_sub(15)).step_by(16) {
            let Some(hits) = keys.get(&mem[at..at + 16]) else { continue };
            for (k, tile) in hits {
                let s = &storages[*k];
                if *g == s.gpu || mem.len() < at + tile.len() || mem[at..at + tile.len()] != tile[..] {
                    continue;
                }
                panic!(
                    "{name}: the allocation at 0x{g:x} ({size} bytes) holds texture {k}'s first tile at +{at}: a copy"
                );
            }
        }
    }
}

/* ---- the tests ---------------------------------------------------------- */

/// gc-units-cube-residual: an R8_SNORM and an RGB32F cube (a 128-bit one
/// with its companion) on two units.
#[test]
fn units2_only_cube_3_two_cubes_one_128_bit_each_from_its_own_storage() {
    on_gc7000(|| delete(run(&UNITS2_ONLY_CUBE_3, 0)));
}

/// gc-units-cube-residual: sixteen mipmapped cubes in one draw, one of them
/// RGB9_E5, one RGBA16F, the rest narrow.
#[test]
fn all_units_only_cube_0_sixteen_cubes_each_from_its_own_storage() {
    on_gc7000(|| delete(run(&ALL_ONLY_CUBE_0, 0)));
}

/// gc-units-cube-mixed: sixteen cubes, an RGBA32F one among them.
#[test]
fn all_units_only_cube_2_sixteen_cubes_with_a_128_bit_one_each_from_its_own_storage() {
    on_gc7000(|| delete(run(&ALL_ONLY_CUBE_2, 0)));
}

/// gc-units-cube-mixed: cubes, 2D arrays, 2D textures and a volume, an
/// RGBA32UI cube among them.
#[test]
fn all_units_mixed_3_cubes_arrays_2d_and_3d_each_from_its_own_storage() {
    on_gc7000(|| delete(run(&ALL_MIXED_3, 0)));
}

/// gc-units-cube-mixed: fifteen textures on sixteen units, a 128-bit cube on
/// two of them (two companions of one storage), three 128-bit textures.
#[test]
fn all_units_mixed_7_a_cube_on_two_units_each_from_its_own_storage() {
    on_gc7000(|| delete(run(&ALL_MIXED_7, 0)));
}

/// The residual order: dEQP runs the cases one after the other in one
/// context and deletes each case's textures at its end. 2_units.only_cube.3
/// follows .2, and all_units.only_cube.0 and .2, mixed.3 and .7 follow each
/// other; every draw's descriptors name the live storage of its own
/// textures, none a freed one or an earlier case's.
#[test]
fn cases_after_deleted_cases_name_no_earlier_storage() {
    on_gc7000(|| {
        let mut id0 = 0;
        for case in
            [&UNITS2_ONLY_CUBE_2, &UNITS2_ONLY_CUBE_3, &ALL_ONLY_CUBE_0, &ALL_ONLY_CUBE_2, &ALL_MIXED_3, &ALL_MIXED_7]
        {
            delete(run(case, id0));
            id0 += 100;
            assert!(with_platform(|p| !p.freed.is_empty()), "{}: its storage was freed", case.name);
        }
    });
}
