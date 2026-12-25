// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): glGenerateMipmap of an owned 3D texture
//! (issue #24, docs/notes/gc-tiled-storage.md section 6, row 8).
//!
//! With `vivante::owned::set_enabled(true)` a 3D texture's storage is 4x4
//! tiled and no back-end chain filters it, so the GL core's own 3D box
//! filter runs; it reads the source levels linear through the back end's
//! hooks and tiles the filtered levels back. For an RGBA8 and an RGBA16F
//! texture (4 and 16 bytes a texel), of 4x4x4 and of 5x3x7 (NPOT: a side
//! that is odd drops its last texel from the box, a side already 1 is not
//! halved) this file uploads level 0, calls glGenerateMipmap and compares
//! every texel of every level, read back from the storage with
//! `owned::read_rect`, with a CPU box filter of the same input.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_mip3d
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind};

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

/// GPU addresses of the stand-in's live allocations, with their sizes.
fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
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

#[derive(Clone, Copy, PartialEq)]
enum Fmt {
    Rgba8,
    Rgba16f,
}

impl Fmt {
    fn bpp(self) -> u32 {
        if self == Fmt::Rgba8 {
            4
        } else {
            8
        }
    }
}

/// `v` as an IEEE half; the test's values are exact in one.
fn to_half(v: f32) -> u16 {
    if v == 0.0 {
        return 0;
    }
    let b = v.to_bits();
    let e = (b >> 23) as i32 - 127 + 15;
    assert!(e > 0 && e < 31 && b & 0x1fff == 0, "{v} is not exact in a half");
    ((e as u32) << 10 | (b >> 13) & 0x3ff) as u16
}

fn from_half(h: u16) -> f32 {
    let (e, m) = ((h >> 10) & 31, u32::from(h & 0x3ff));
    if e == 0 && m == 0 {
        return 0.0;
    }
    assert!(e != 0 && e != 31, "denormal or special half");
    f32::from_bits((u32::from(e) + 112) << 23 | m << 13)
}

fn side(v: u32, l: u32) -> u32 {
    (v >> l).max(1)
}

/// Texel `(x, y, z)` of level 0 as bytes, channel by channel (a half's
/// value is a multiple of 1/8 below 16, so every box mean is exact).
fn source(f: Fmt, x: u32, y: u32, z: u32) -> Vec<u8> {
    let v =
        [x * 37 + y * 11 + z * 5 + 3, x * 7 + y * 53 + z * 3 + 101, x * 3 + y * 5 + z * 71 + 9, x * 13 + z * 29 + 200];
    match f {
        Fmt::Rgba8 => v.iter().map(|c| (*c & 0xff) as u8).collect(),
        Fmt::Rgba16f => v.iter().flat_map(|c| to_half((*c & 0x7f) as f32 / 8.0).to_le_bytes()).collect(),
    }
}

/// The CPU box filter: every level of the chain, each a stack of `d`
/// slices of `h` rows of `w` texels, as bytes.
fn reference(f: Fmt, (w, h, d): (u32, u32, u32), levels: u32) -> Vec<Vec<u8>> {
    let bpp = f.bpp() as usize;
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut l0 = Vec::new();
    for z in 0..d {
        for y in 0..h {
            for x in 0..w {
                l0.extend(source(f, x, y, z));
            }
        }
    }
    out.push(l0);
    for l in 1..levels {
        let (sw, sh, sd) = (side(w, l - 1), side(h, l - 1), side(d, l - 1));
        let (dw, dh, dd) = (side(w, l), side(h, l), side(d, l));
        let (bx, by, bz) = (1 + u32::from(sw > 1), 1 + u32::from(sh > 1), 1 + u32::from(sd > 1));
        let n = bx * by * bz;
        let prev = &out[l as usize - 1];
        let mut cur = Vec::new();
        for z in 0..dd {
            for y in 0..dh {
                for x in 0..dw {
                    for ch in 0..4usize {
                        let mut sum_i = 0u32;
                        let mut sum_f = 0.0f32;
                        for kz in 0..bz {
                            for ky in 0..by {
                                for kx in 0..bx {
                                    let at = (((z * bz + kz) * sh + y * by + ky) * sw + x * bx + kx) as usize * bpp
                                        + ch * (bpp / 4);
                                    if f == Fmt::Rgba8 {
                                        sum_i += u32::from(prev[at]);
                                    } else {
                                        sum_f += from_half(u16::from_le_bytes([prev[at], prev[at + 1]]));
                                    }
                                }
                            }
                        }
                        if f == Fmt::Rgba8 {
                            cur.push(((sum_i + n / 2) / n) as u8);
                        } else {
                            cur.extend(to_half(sum_f / n as f32).to_le_bytes());
                        }
                    }
                }
            }
        }
        out.push(cur);
    }
    out
}

fn check(f: Fmt, (w, h, d): (u32, u32, u32)) {
    let mut levels = 1u32;
    while side(w, levels - 1).max(side(h, levels - 1)).max(side(d, levels - 1)) > 1 {
        levels += 1;
    }
    let bpp = f.bpp();
    let layout = owned::owned_layout(Kind::Tex3D, bpp, w, h, d, levels as u8, owned::PAD_X).expect("a layout");
    let bytes = layout.bytes as usize;
    let want = reference(f, (w, h, d), levels);
    let mut level0 = Vec::new();
    for z in 0..d {
        for y in 0..h {
            for x in 0..w {
                level0.extend(source(f, x, y, z));
            }
        }
    }
    let before = allocations();
    let (ifmt, ty) = if f == Fmt::Rgba8 { (GL_RGBA8, GL_UNSIGNED_BYTE) } else { (GL_RGBA16F, GL_HALF_FLOAT) };
    // SAFETY: plain GL calls; `level0` holds the level's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        let mut name: GLuint = 0;
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_3D, name);
        glTexStorage3D(GL_TEXTURE_3D, levels as GLsizei, ifmt, w as GLsizei, h as GLsizei, d as GLsizei);
        no_error("glTexStorage3D");
        glTexSubImage3D(
            GL_TEXTURE_3D,
            0,
            0,
            0,
            0,
            w as GLsizei,
            h as GLsizei,
            d as GLsizei,
            GL_RGBA,
            ty,
            level0.as_ptr().cast(),
        );
        no_error("glTexSubImage3D");
        glGenerateMipmap(GL_TEXTURE_3D);
        no_error("glGenerateMipmap");
    }
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "one allocation of the layout's {bytes} bytes: {new:x?}");
    let storage = read_gpu(new[0].0, bytes);
    for l in 0..levels {
        let (lw, lh, ld) = (side(w, l), side(h, l), side(d, l));
        let row = (lw * bpp) as usize;
        let mut got = vec![0u8; row * lh as usize * ld as usize];
        for z in 0..ld {
            let at = (z * lh) as usize * row;
            owned::read_rect(&layout, &storage, l as u8, z, 0, 0, lw, lh, &mut got[at..at + lh as usize * row], row);
        }
        for (i, (g, e)) in got.chunks(bpp as usize).zip(want[l as usize].chunks(bpp as usize)).enumerate() {
            let (x, y, z) = (i as u32 % lw, (i as u32 / lw) % lh, i as u32 / (lw * lh));
            assert_eq!(g, e, "{w}x{h}x{d} bpp {bpp}: texel ({x},{y},{z}) of level {l}");
        }
    }
}

#[test]
fn rgba8_3d_chain_pot() {
    on_gc7000(|| check(Fmt::Rgba8, (4, 4, 4)));
}

#[test]
fn rgba8_3d_chain_npot() {
    on_gc7000(|| check(Fmt::Rgba8, (5, 3, 7)));
}

#[test]
fn rgba16f_3d_chain_pot() {
    on_gc7000(|| check(Fmt::Rgba16f, (4, 4, 4)));
}

#[test]
fn rgba16f_3d_chain_npot() {
    on_gc7000(|| check(Fmt::Rgba16f, (5, 3, 7)));
}
