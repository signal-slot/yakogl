// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): glGenerateMipmap of an owned 3D texture
//! (issue #24, docs/notes/gc-tiled-storage.md section 6, row 8).
//!
//! With `vivante::owned::set_enabled(true)` a 3D texture's storage is
//! 4x4-tiled and both back-end chains refuse its mip chain, so the GL
//! core's own 2x2x2 box filter runs. It must read each source level
//! untiled and write each filtered level tiled back (through the
//! `read_texels`/`write_texels` hooks), not index the tiles as linear rows.
//! For an RGBA8 and an RGBA16F (64-bit texel) 3D texture of POT and NPOT
//! sizes (4x4x4, 5x3x7, 8x2x3) this file uploads level 0 with
//! glTexSubImage3D, calls glGenerateMipmap, reads every level back with
//! `owned::read_rect` out of the storage and compares every texel with a
//! CPU box filter of the same input (a side already 1 long is not halved).
//! Level 0 must be unchanged too.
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
use yakogl::gl::float_pack::f32_to_half;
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

fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/// Texel format of a case.
#[derive(Clone, Copy, PartialEq)]
enum Fmt {
    Rgba8,
    Rgba16f,
}

impl Fmt {
    fn bpp(self) -> u32 {
        match self {
            Fmt::Rgba8 => 4,
            Fmt::Rgba16f => 8,
        }
    }
    /// Bytes of one channel.
    fn csize(self) -> usize {
        self.bpp() as usize / 4
    }
}

/// Channel `c` of texel (x, y, z) of level 0: a small integer, so that a
/// half holds it and the mean of up to eight of them exactly.
fn value(x: u32, y: u32, z: u32, c: u32) -> u32 {
    (x * 7 + y * 13 + z * 29 + c * 3 + x * y * z) % 61 + c
}

fn level_dim(v: u32, l: u32) -> u32 {
    (v >> l).max(1)
}

/// Level 0 as GL takes it: rows back to back.
fn base_image(f: Fmt, (w, h, d): (u32, u32, u32)) -> Vec<u8> {
    let mut v = Vec::new();
    for z in 0..d {
        for y in 0..h {
            for x in 0..w {
                for c in 0..4 {
                    let n = value(x, y, z, c);
                    match f {
                        Fmt::Rgba8 => v.push(n as u8),
                        Fmt::Rgba16f => v.extend(f32_to_half(n as f32).to_le_bytes()),
                    }
                }
            }
        }
    }
    v
}

/// The box filter of the next level on the CPU, over untiled rows.
fn filter(f: Fmt, src: &[u8], (sw, sh, sd): (u32, u32, u32)) -> Vec<u8> {
    let (dw, dh, dd) = (level_dim(sw, 1), level_dim(sh, 1), level_dim(sd, 1));
    let (bx, by, bz) = (1 + u32::from(sw > 1), 1 + u32::from(sh > 1), 1 + u32::from(sd > 1));
    let bpp = f.bpp() as usize;
    let cs = f.csize();
    let mut out = Vec::new();
    for z in 0..dd {
        for y in 0..dh {
            for x in 0..dw {
                for c in 0..4usize {
                    let mut sum = 0.0f32;
                    let mut n = 0.0f32;
                    for kz in 0..bz {
                        for ky in 0..by {
                            for kx in 0..bx {
                                let t = (((z * bz + kz) * sh + y * by + ky) * sw + x * bx + kx) as usize;
                                let p = t * bpp + c * cs;
                                sum += match f {
                                    Fmt::Rgba8 => f32::from(src[p]),
                                    Fmt::Rgba16f => half_to_f32(u16::from_le_bytes([src[p], src[p + 1]])),
                                };
                                n += 1.0;
                            }
                        }
                    }
                    match f {
                        /* round half up, as the GL core does */
                        Fmt::Rgba8 => {
                            let (s, n) = (sum as u32, n as u32);
                            out.push(((s + n / 2) / n) as u8);
                        }
                        Fmt::Rgba16f => out.extend(f32_to_half(sum / n).to_le_bytes()),
                    }
                }
            }
        }
    }
    out
}

fn half_to_f32(h: u16) -> f32 {
    let (e, m) = ((h >> 10) & 0x1f, f32::from(h & 0x3ff));
    let v = if e == 0 { m * 2f32.powi(-24) } else { (1.0 + m / 1024.0) * 2f32.powi(i32::from(e) - 15) };
    if h & 0x8000 != 0 {
        -v
    } else {
        v
    }
}

fn case(f: Fmt, w: u32, h: u32, d: u32) {
    on_gc7000(|| {
        let name = format!("{}x{}x{} bpp {}", w, h, d, f.bpp());
        let levels = (w.max(h).max(d).ilog2() + 1) as u8;
        let layout = owned::owned_layout(Kind::Tex3D, f.bpp(), w, h, d, levels, owned::PAD_X).expect("a layout");
        let bytes = layout.bytes as usize;
        let (ifmt, fmt, ty) = match f {
            Fmt::Rgba8 => (GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE),
            Fmt::Rgba16f => (GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT),
        };
        let before = allocations();
        let base = base_image(f, (w, h, d));
        // SAFETY: plain GL calls; `base` holds level 0's texels.
        unsafe {
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            let mut tex: GLuint = 0;
            glGenTextures(1, &mut tex);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_3D, tex);
            glTexStorage3D(GL_TEXTURE_3D, GLsizei::from(levels), ifmt, w as GLsizei, h as GLsizei, d as GLsizei);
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
                fmt,
                ty,
                base.as_ptr().cast(),
            );
            no_error("glTexSubImage3D");
            glGenerateMipmap(GL_TEXTURE_3D);
            no_error("glGenerateMipmap");
            glFinish();
        }
        let new: Vec<(u64, usize)> =
            allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
        assert_eq!(new.len(), 1, "{name}: one allocation of the layout's {bytes} bytes: {new:x?}");
        let storage = with_platform(|p| {
            let a = &p.allocs[&new[0].0];
            // SAFETY: inside the allocation, which is at least `bytes` long.
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u8, bytes) }.to_vec()
        });
        /* every level against the CPU chain */
        let mut want = base;
        for l in 0..u32::from(levels) {
            let (lw, lh, ld) = (level_dim(w, l), level_dim(h, l), level_dim(d, l));
            if l > 0 {
                want = filter(f, &want, (level_dim(w, l - 1), level_dim(h, l - 1), level_dim(d, l - 1)));
            }
            let row = lw as usize * f.bpp() as usize;
            assert_eq!(want.len(), row * (lh * ld) as usize, "{name}: level {l}'s size");
            for z in 0..ld {
                let mut got = vec![0u8; row * lh as usize];
                owned::read_rect(&layout, &storage, l as u8, z, 0, 0, lw, lh, &mut got, row);
                let slab = &want[z as usize * row * lh as usize..][..row * lh as usize];
                if let Some(i) = (0..got.len()).find(|&i| got[i] != slab[i]) {
                    panic!(
                        "{name}: level {l} slice {z} byte {i} (texel {}) differs: got {:02x?}, want {:02x?}",
                        i / f.bpp() as usize,
                        &got[i..(i + 8).min(got.len())],
                        &slab[i..(i + 8).min(slab.len())]
                    );
                }
            }
        }
    });
}

#[test]
fn rgba8_pot_4x4x4() {
    case(Fmt::Rgba8, 4, 4, 4);
}

#[test]
fn rgba8_npot_5x3x7() {
    case(Fmt::Rgba8, 5, 3, 7);
}

#[test]
fn rgba8_flat_8x2x3() {
    case(Fmt::Rgba8, 8, 2, 3);
}

#[test]
fn rgba16f_pot_4x4x4() {
    case(Fmt::Rgba16f, 4, 4, 4);
}

#[test]
fn rgba16f_npot_5x3x7() {
    case(Fmt::Rgba16f, 5, 3, 7);
}
