// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): the CPU paths of `ds_cache` read and write a
//! SUPER_TILED depth/stencil surface in the order the pixel engine writes it.
//!
//! Under SINGLE_BUFFER(2) with `PE_DEPTH_CONFIG` SUPER_TILED (the pair
//! gc_tiled_rt's depth-only arm emits), the PE lays a D24S8 surface out in
//! 4x4 tiles whose super-tile order is `Interleaved`: gl_test case 247 mode 1
//! read `SUPER_INTERLEAVED`, measured on the Armadillo-X2 (item
//! x2-ts-probe-d; docs/notes/gc-ts-probe.md, "Result (item x2-ts-probe-d)";
//! docs/notes/gc-tiled-wire.md, W12 "Gate answer"). The order is written out
//! here bit by bit ([`pe_offset`]), independent of `layout.rs`, so the test
//! fails if `layout::DEPTH_SUPER_ORDER` or the paths that use it move:
//!
//! 1. a surface the PE would have written resolves (`resolve_depth`,
//!    `resolve_plane`'s stencil) to every pixel's own depth and stencil;
//! 2. depth texels seeded into a super-tiled surface (`seed_depth`) land at
//!    the PE's places, keep each word's stencil byte, and resolve back to
//!    the texels bit for bit;
//! 3. a plane copied from a super-tiled surface into a linear one
//!    (`copy_plane`) puts each pixel's depth at its row-linear place.
//!
//! The colour and texture order (`layout::SUPER_ORDER`) is not the subject:
//! the board did not decide it (arm 3 fits both orders).
//!
//! Run: `cargo test --no-default-features --features
//! host-test,gpu-vivante,shaderc-online --test gc_depth_super_order`.
//!
//! gate: test host-test,gpu-vivante,shaderc-online every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_void;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use yakogl::backend::GlesDraw;
use yakogl::ds_retention::{self, DepthTexels};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::ds_cache::{self, DsKey, PlaneOut};
use yakogl::vivante::layout::Layout;

/// Host memory for every allocation; `select_in` makes one per surface.
static ALLOCS: Mutex<BTreeMap<u64, Box<[u64]>>> = Mutex::new(BTreeMap::new());
static SERIAL: Mutex<()> = Mutex::new(());

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mut a = ALLOCS.lock().unwrap_or_else(|e| e.into_inner());
    let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
    let gpu = heap_base + 0x1000 + a.len() as u64 * (1 << 24);
    let cpu = mem.as_mut_ptr() as *mut c_void;
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
    a.insert(gpu, mem);
    0
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    // Leaked on purpose: the next surface must not reuse an address.
    if let Some(b) = ALLOCS.lock().unwrap_or_else(|e| e.into_inner()).remove(&m.gpu) {
        core::mem::forget(b);
    }
    // SAFETY: as above; a freed descriptor is cleared.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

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

const GUARD: usize = 4096;
const ID: u32 = 0x4000_0064;
const KEY: DsKey = DsKey { depth_id: ID, depth_gen: 1, stencil_id: ID, stencil_gen: 1, scale: 1 };
/// A 90 x 70 depth surface: 128 words a row, 128 rows (64-aligned).
const W: u32 = 90;
const H: u32 = 70;
const STRIDE: u32 = 128 * 4;
const ROWS: u32 = 128;
const BYTES: usize = (STRIDE * ROWS) as usize;

/// The byte offset of D24S8 pixel `(x, y)` as the PE writes a SUPER_TILED
/// depth surface: 64x64 super-tiles one after the other along a 64-row band
/// (`(y & !63) * stride + 4 * ((x & !63) << 6)`, Mesa's super-tile start),
/// and inside one the pixel index whose bits, low to high, are
/// x0 x1 y0 y1 (the 4x4 tile, row-major), then x2 y2 x3 y3 x4 y4 x5 y5.
fn pe_offset(x: u32, y: u32) -> usize {
    let (lx, ly) = (x & 63, y & 63);
    let mut idx = (lx & 3) | (ly & 3) << 2;
    for b in 2..6 {
        idx |= ((lx >> b) & 1) << (2 * b);
        idx |= ((ly >> b) & 1) << (2 * b + 1);
    }
    let start = (y & !63) as usize * STRIDE as usize + 4 * (((x & !63) as usize) << 6);
    start + 4 * idx as usize
}

/// xorshift32 of the index: a fixed pattern that touches every bit of a word.
fn pattern(i: usize) -> u32 {
    let mut x = (i as u32).wrapping_mul(0x9e37_79b9) | 1;
    x ^= x << 13;
    x ^= x >> 17;
    x ^ (x << 5)
}

/// The D24S8 word of pixel `(x, y)` in the tests below.
fn word_of(x: u32, y: u32) -> u32 {
    pattern((y * 128 + x) as usize)
}

/// The test lock held, the OSAL and the Vivante back end set up.
fn init() -> std::sync::MutexGuard<'static, ()> {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
    }
    g
}

/// The GPU addresses of the allocations now.
fn allocated() -> BTreeSet<u64> {
    ALLOCS.lock().unwrap_or_else(|e| e.into_inner()).keys().copied().collect()
}

/// The pixel bytes of the one surface allocated since `before`.
fn new_surface(before: &BTreeSet<u64>) -> *mut u8 {
    let mut allocs = ALLOCS.lock().unwrap_or_else(|e| e.into_inner());
    let size = (BYTES + 2 * GUARD).div_ceil(8);
    let mut new = allocs.iter_mut().filter(|(gpu, m)| !before.contains(*gpu) && m.len() == size);
    let (_, m) = new.next().expect("the new surface");
    assert!(new.next().is_none(), "one new surface");
    // SAFETY: the allocation holds guard + BYTES + guard bytes.
    unsafe { (m.as_mut_ptr() as *mut u8).add(GUARD) }
}

/// The word at byte `at` of the surface pixels `px`.
fn word(px: *const u8, at: usize) -> u32 {
    assert!(at + 4 <= BYTES);
    // SAFETY: four bytes inside a live surface's pixels.
    u32::from_ne_bytes(unsafe { core::slice::from_raw_parts(px.add(at), 4) }.try_into().unwrap())
}

/// Write `v` at byte `at` of the surface pixels `px`.
fn put(px: *mut u8, at: usize, v: u32) {
    assert!(at + 4 <= BYTES);
    // SAFETY: four bytes inside a live surface's pixels, no other view alive.
    unsafe { core::slice::from_raw_parts_mut(px.add(at), 4) }.copy_from_slice(&v.to_ne_bytes());
}

fn resolve(dst: &mut [f32], w: u32, h: u32, pitch: u32) -> i32 {
    assert!(dst.len() >= (h * pitch) as usize);
    // SAFETY: `h` rows of `pitch` floats.
    unsafe { ds_cache::resolve_depth(ID, dst.as_mut_ptr(), w, h, pitch, GUARD, |_| 0) }
}

/// The order is not the documented drm one: pixels (4, 0) and (0, 4) of a
/// super-tile sit where `Drm` puts other pixels, so a test that passes here
/// would fail with the paths in `Drm`.
#[test]
fn the_pe_order_differs_from_drm() {
    assert_eq!(pe_offset(4, 0), 4 * 16, "x2 is bit 4 in both orders");
    assert_eq!(pe_offset(0, 4), 4 * 32, "y2 is bit 5 in both orders");
    assert_eq!(pe_offset(8, 0), 4 * 64, "x3 is bit 6 (Drm: bit 7)");
    assert_eq!(pe_offset(0, 8), 4 * 128, "y3 is bit 7 (Drm: bit 6)");
    assert_eq!(pe_offset(65, 66), 64 * STRIDE as usize + 4 * (64 << 6) + 4 * 9, "the second super-tile of band 1");
    let mut seen = BTreeSet::new();
    for y in 0..ROWS {
        for x in 0..STRIDE / 4 {
            assert!(seen.insert(pe_offset(x, y)), "({x}, {y}) has its own place");
        }
    }
    assert_eq!(seen.last().copied(), Some(BYTES - 4));
}

/// A super-tiled D24S8 surface the PE wrote (every pixel's word at its
/// `Interleaved` place) resolves, depth and stencil, to each pixel's own
/// word: texel `(x, y)` is the rule `(word >> 8) / (2^24 - 1)` of pixel
/// `(x, y)`'s word, and the stencil texel its low byte. Texels past the
/// surface and the pitch's padding keep their sentinel.
#[test]
fn a_super_tiled_d24s8_surface_resolves_to_the_linear_texels() {
    let _g = init();
    let before = allocated();
    ds_cache::select_in(Layout::SuperTiled, KEY, W, H, GUARD, 1, None, |_| false, || 0).expect("a surface");
    let px = new_surface(&before);
    for y in 0..ROWS {
        for x in 0..STRIDE / 4 {
            put(px, pe_offset(x, y), word_of(x, y));
        }
    }
    ds_cache::drawn(KEY, 1, false, [true, true], [None, None]);
    for (w, h, pitch) in [(W, H, W), (W, H, 97), (128, 128, 129), (130, 3, 131), (1, 1, 1), (7, 65, 9)] {
        let mut dst = vec![7.5f32; (h * pitch) as usize];
        assert_eq!(resolve(&mut dst, w, h, pitch), 0, "{w}x{h}/{pitch}");
        let mut st = vec![0xa5u8; (h * pitch) as usize];
        // SAFETY: `h` rows of `pitch` bytes.
        let rc = unsafe { ds_cache::resolve_plane(ID, PlaneOut::Stencil(st.as_mut_ptr()), w, h, pitch, GUARD, |_| 0) };
        assert_eq!(rc, 0, "stencil {w}x{h}/{pitch}");
        for y in 0..h {
            for x in 0..pitch {
                let i = (y * pitch + x) as usize;
                let inside = x < w && x < STRIDE / 4 && y < ROWS;
                let (want, want_s) = if inside {
                    let v = word_of(x, y);
                    (ds_retention::unorm24_depth(v >> 8), v as u8)
                } else {
                    (7.5, 0xa5)
                };
                assert_eq!(dst[i].to_bits(), want.to_bits(), "depth {w}x{h}/{pitch} at ({x}, {y})");
                assert_eq!(st[i], want_s, "stencil {w}x{h}/{pitch} at ({x}, {y})");
            }
        }
    }
    yakogl::vivante::backend::gc_shutdown();
}

/// `seed_depth` then `resolve_depth` round-trips: texels a draw carries go
/// into a super-tiled surface at the PE's places (bits 31..8 the texel's
/// 24-bit depth, the stencil byte kept, pixels past the texels untouched),
/// and the resolve answers the texels bit for bit.
#[test]
fn seeded_depth_lands_in_the_pe_order_and_round_trips() {
    let _g = init();
    let before = allocated();
    ds_cache::select_in(Layout::SuperTiled, KEY, W, H, GUARD, 1, None, |_| false, || 0).expect("a surface");
    let px = new_surface(&before);
    for y in 0..ROWS {
        for x in 0..STRIDE / 4 {
            put(px, pe_offset(x, y), word_of(x, y));
        }
    }
    ds_cache::drawn(KEY, 1, false, [true, true], [None, None]);

    let pitch = 97u32;
    let texels: Vec<f32> = (0..H * pitch)
        .map(|i| match i {
            0 => 0.0,
            1 => 1.0,
            _ => ds_retention::unorm24_depth(pattern(i as usize ^ 0x55) >> 8),
        })
        .collect();
    let d = GlesDraw {
        depth_id: ID,
        ds_w: W,
        ds_h: H,
        depth_texels: texels.as_ptr(),
        depth_texels_pitch: pitch,
        ..GlesDraw::ZERO
    };
    // SAFETY: `texels` holds `H` rows of `pitch` floats.
    let seed = unsafe { DepthTexels::of(&d) };
    assert!(seed.is_some(), "the draw carries texels");
    ds_cache::select_in(Layout::SuperTiled, KEY, W, H, GUARD, 2, seed, |_| false, || 0).expect("seeded");
    for y in 0..ROWS {
        for x in 0..STRIDE / 4 {
            let old = word_of(x, y);
            let want = if x < W && y < H {
                ds_retention::depth_unorm24(texels[(y * pitch + x) as usize]) << 8 | (old & 0xff)
            } else {
                old
            };
            assert_eq!(word(px, pe_offset(x, y)), want, "the word of pixel ({x}, {y})");
        }
    }
    let mut dst = vec![7.5f32; (H * pitch) as usize];
    assert_eq!(resolve(&mut dst, W, H, pitch), 0);
    for y in 0..H {
        for x in 0..pitch {
            let i = (y * pitch + x) as usize;
            let want = if x < W { texels[i] } else { 7.5 };
            assert_eq!(dst[i].to_bits(), want.to_bits(), "resolve ({x}, {y})");
        }
    }
    yakogl::vivante::backend::gc_shutdown();
}

/// `copy_plane`: the depth plane of a super-tiled surface the PE wrote,
/// attached with another stencil object to a draw in a linear surface of the
/// same stride, reaches each pixel's row-linear word (`y * stride + 4x`);
/// the linear surface's stencil bits stay (zeroed memory).
#[test]
fn a_copied_plane_takes_each_pixel_from_its_pe_place() {
    let _g = init();
    let before = allocated();
    ds_cache::select_in(Layout::SuperTiled, KEY, W, H, GUARD, 1, None, |_| false, || 0).expect("a surface");
    let px = new_surface(&before);
    for y in 0..ROWS {
        for x in 0..STRIDE / 4 {
            put(px, pe_offset(x, y), word_of(x, y));
        }
    }
    ds_cache::drawn(KEY, 1, false, [true, true], [None, None]);

    let other = DsKey { stencil_id: 0x65, ..KEY };
    let before = allocated();
    ds_cache::select_in(Layout::Linear, other, W, H, GUARD, 2, None, |_| false, || 0).expect("copied");
    let lin = new_surface(&before);
    for y in 0..ROWS {
        for x in 0..STRIDE / 4 {
            let at = (y * STRIDE + 4 * x) as usize;
            assert_eq!(word(lin, at), word_of(x, y) & 0xffff_ff00, "pixel ({x}, {y})");
        }
    }
    yakogl::vivante::backend::gc_shutdown();
}
