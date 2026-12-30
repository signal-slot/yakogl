// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): `ds_cache::resolve_depth`, the CPU read of a D24S8
//! surface into a depth texture's floats (docs/notes/gc-depth-resolve.md).
//!
//! The surface is row-linear at its row stride (ds_cache.rs `resolve_depth`),
//! each word depth in bits 31..8 and stencil in 7..0. The test fills a
//! surface with a known pattern through the real `select`, resolves it and
//! checks every texel against the rule written out here: `(word >> 8)` over
//! 2^24 - 1, as `f32`. The rule is the output the per-texel loop had before
//! it was rewritten to work on whole rows, so this file passing on both
//! sides of that change is the "bit-identical" check. Texels outside the
//! surface and the pitch's padding must stay as they were.
//!
//! A SUPER_TILED surface (W12a groundwork: only `select_in` with
//! `Layout::SuperTiled` makes one) is filled through
//! `depth_format::write_super_tiled` and resolved through
//! `depth_format::read_super_tiled`; its floats must be the linear resolve's
//! of the same values, bit for bit. A plane copied between a super-tiled and
//! a linear surface (`copy_plane`) and depth texels seeded into a super-tiled
//! one (`seed_depth`) are checked word by word.
//!
//! The timing test prints the cost of one 1024 x 1024 resolve (the shadow
//! and refract textures of glmark2); it asserts nothing about time. Run it
//! with `--release` and `--nocapture`:
//!
//! ```text
//! cargo test --release --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_depth_resolve -- --nocapture
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_void;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use yakogl::backend::GlesDraw;
use yakogl::ds_retention::DepthTexels;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::depth_format::{self, PeDepthFormat};
use yakogl::vivante::ds_cache::{self, DsKey};
use yakogl::vivante::layout::{self, Layout};
use yakogl::vivante::owned::SUPER_BASE_ALIGN;

/// Host memory for every allocation; `select` makes exactly one per surface.
static ALLOCS: Mutex<BTreeMap<u64, Box<[u64]>>> = Mutex::new(BTreeMap::new());
static SERIAL: Mutex<()> = Mutex::new(());
/// Bytes the CPU address of the next allocations is past the start of their
/// host block; the GPU address stays on a page.
static CPU_SKEW: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mut a = ALLOCS.lock().unwrap_or_else(|e| e.into_inner());
    let skew = CPU_SKEW.load(Ordering::Relaxed);
    let mut mem = vec![0u64; (skew + size).div_ceil(8)].into_boxed_slice();
    let gpu = heap_base + 0x1000 + a.len() as u64 * (1 << 24);
    // SAFETY: the block holds `skew` + `size` bytes.
    let cpu = unsafe { (mem.as_mut_ptr() as *mut u8).add(skew) } as *mut c_void;
    // SAFETY: the caller passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
    a.insert(gpu, mem);
    0
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    // The memory is leaked on purpose: the next surface must not reuse an address.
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

/// Whole pages, as the board's guard: the surface past it starts on a page.
const GUARD: usize = SUPER_BASE_ALIGN as usize;
/// The byte the guards around a surface hold while a case runs.
const GUARD_BYTE: u8 = 0xa5;
const ID: u32 = 0x4000_0064;
const KEY: DsKey = DsKey { depth_id: ID, depth_gen: 1, stencil_id: ID, stencil_gen: 1, scale: 1 };

/// The rule: depth is bits 31..8 of the word, over 2^24 - 1.
fn rule(word: u32) -> f32 {
    ((word >> 8) as f64 / 16_777_215.0) as f32
}

/// xorshift32 of the index: a fixed pattern that touches every bit of a word.
fn pattern(i: usize) -> u32 {
    let mut x = (i as u32).wrapping_mul(0x9e37_79b9) | 1;
    x ^= x << 13;
    x ^= x >> 17;
    x ^ (x << 5)
}

/// Run `case` on the pixel words of a `w` x `h` surface that a draw wrote
/// depth to, and the surface's row stride in words.
fn with_surface(w: u32, h: u32, case: impl FnOnce(&mut [u32], u32)) {
    with_surface_at(0, w, h, |px, stride| {
        // SAFETY: GUARD keeps the pixels word-aligned; the bytes are the surface's.
        let words = unsafe { core::slice::from_raw_parts_mut(px.as_mut_ptr() as *mut u32, px.len() / 4) };
        case(words, stride / 4)
    });
}

/// [`with_surface`] whose CPU mapping starts `skew` bytes into the block (0:
/// 8-byte aligned at least, as on the board): the pixel bytes and the row
/// stride in bytes.
fn with_surface_at(skew: usize, w: u32, h: u32, case: impl FnOnce(&mut [u8], u32)) {
    with_surface_in(Layout::Linear, skew, w, h, case)
}

/// [`with_surface_at`] for a surface selected in `layout` (`select_in`). The
/// guards in front of and behind the pixels must be as they were after `case`.
fn with_surface_in(layout: Layout, skew: usize, w: u32, h: u32, case: impl FnOnce(&mut [u8], u32)) {
    let _g = init();
    CPU_SKEW.store(skew, Ordering::Relaxed);
    let selected = ds_cache::select_in(layout, KEY, w, h, GUARD, 1, None, |_| false, || 0);
    CPU_SKEW.store(0, Ordering::Relaxed);
    selected.expect("a surface");
    ds_cache::drawn(KEY, 1, false, [true, false], [None, None]);
    /* the surface: 64-aligned width in words, 64-aligned rows (ds_cache.rs `select`) */
    let (stride, rows) = (w.div_ceil(64) * 64 * 4, h.div_ceil(64) * 64);
    let bytes = stride as usize * rows as usize;
    let mut allocs = ALLOCS.lock().unwrap_or_else(|e| e.into_inner());
    /* gc_init has made its own allocations: the surface is the one of this size */
    let mut of_size = allocs.values_mut().filter(|m| m.len() == (skew + bytes + 2 * GUARD).div_ceil(8));
    let mem = of_size.next().expect("the surface");
    assert!(of_size.next().is_none(), "one allocation of the surface's size");
    // SAFETY: the allocation holds skew + guard + bytes + guard bytes.
    let front = unsafe { (mem.as_mut_ptr() as *mut u8).add(skew) };
    let guards = [("in front", front), ("behind", front.wrapping_add(GUARD + bytes))];
    for (_, at) in guards {
        // SAFETY: a guard of the allocation.
        unsafe { core::ptr::write_bytes(at, GUARD_BYTE, GUARD) };
    }
    // SAFETY: the pixels between the guards.
    let px = unsafe { core::slice::from_raw_parts_mut(front.add(GUARD), bytes) };
    case(px, stride);
    for (side, at) in guards {
        // SAFETY: a guard of the allocation, which `allocs` keeps alive.
        let guard = unsafe { core::slice::from_raw_parts(at, GUARD) };
        assert!(guard.iter().all(|&b| b == GUARD_BYTE), "the guard {side} of the pixels was written");
    }
    drop(allocs);
    yakogl::vivante::backend::gc_shutdown();
}

fn resolve(dst: &mut [f32], w: u32, h: u32, pitch: u32) -> i32 {
    assert!(dst.len() >= (h * pitch) as usize);
    // SAFETY: `h` rows of `pitch` floats.
    unsafe { ds_cache::resolve_depth(ID, dst.as_mut_ptr(), w, h, pitch, GUARD, |_| 0) }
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

/// The (w, h, pitch) asks of the tests below on a 90 x 70 surface (128 words
/// a row, 128 rows; some asks hold more than that).
const CASES: [(u32, u32, u32); 13] = [
    (90, 70, 90),
    (90, 70, 97),
    (128, 128, 129),
    (1, 1, 1),
    (150, 140, 160),
    (3, 5, 64),
    (89, 70, 89),
    (91, 33, 95),
    (7, 3, 9),
    (5, 2, 5),
    (2, 4, 3),
    (127, 70, 127),
    (129, 1, 131),
];

/// Every texel of the resolve is the rule's value of the word at its place;
/// a texel outside the surface and the pitch's padding keep their sentinel.
///
/// The row loop reads four words at a time where the row is 16-byte aligned
/// and one at a time around that (ds_cache.rs `resolve_row`): the asks below
/// end a row at every remainder of four words (odd widths among them), and
/// all of them are narrower than the surface's row stride. A 129-texel ask
/// on a 128-word surface takes the stride's limit.
#[test]
fn every_texel_is_the_rule_of_its_word() {
    for (w, h, pitch) in CASES {
        with_surface(90, 70, |words, tw| {
            for (i, v) in words.iter_mut().enumerate() {
                *v = pattern(i);
            }
            /* the extremes of the rule */
            words[0] = 0x0000_00ff;
            words[1] = 0xffff_ff00;
            words[2] = 0x8000_0000;
            let rows = words.len() as u32 / tw;
            let mut dst = vec![7.5f32; (h * pitch) as usize];
            assert_eq!(resolve(&mut dst, w, h, pitch), 0, "{w}x{h}/{pitch}");
            for y in 0..h {
                for x in 0..pitch {
                    let got = dst[(y * pitch + x) as usize];
                    let inside = x < w && x < tw && y < rows;
                    let want = if inside { rule(words[(y * tw + x) as usize]) } else { 7.5 };
                    assert_eq!(got.to_bits(), want.to_bits(), "{w}x{h}/{pitch} at ({x}, {y})");
                }
            }
        });
    }
}

/// A surface whose CPU mapping starts off the 16-byte boundary (by 4 bytes:
/// rows 4-byte aligned only) resolves through the word loads at the head and
/// tail of each row, and one off the 4-byte boundary (by 1) through the byte
/// loop; both answer the rule at every texel. The GPU address stays on a
/// page, which ds_cache.rs `alloc` requires. The board's mapping keeps the
/// rows 64-byte aligned; this is the fallback.
#[test]
fn a_row_off_the_16_byte_boundary_resolves_the_same() {
    for skew in [4, 8, 12, 1, 3] {
        for (w, h, pitch) in [(90u32, 70u32, 90u32), (89, 70, 93), (7, 3, 7), (1, 2, 1), (128, 128, 128)] {
            with_surface_at(skew, 90, 70, |px, stride| {
                for (i, s) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    *s = pattern(i).to_ne_bytes();
                }
                let word = |x: u32, y: u32| {
                    let at = (y * stride + x * 4) as usize;
                    u32::from_ne_bytes(px[at..at + 4].try_into().unwrap())
                };
                let (tw, rows) = (stride / 4, px.len() as u32 / stride);
                let mut dst = vec![7.5f32; (h * pitch) as usize];
                assert_eq!(resolve(&mut dst, w, h, pitch), 0, "skew {skew}, {w}x{h}/{pitch}");
                for y in 0..h {
                    for x in 0..pitch {
                        let got = dst[(y * pitch + x) as usize];
                        let inside = x < w && x < tw && y < rows;
                        let want = if inside { rule(word(x, y)) } else { 7.5 };
                        assert_eq!(got.to_bits(), want.to_bits(), "skew {skew}, {w}x{h}/{pitch} at ({x}, {y})");
                    }
                }
            });
        }
    }
}

/// Depth texels a draw carries (`GlesDraw::depth_texels`: the CPU wrote the
/// depth texture) become the surface's depth through `select`, the reverse
/// of the resolve: each word's bits 31..8 take the texel's 24-bit depth,
/// its stencil byte stays, the words past the texels stay, no depth is
/// restored from a clear value, and the resolve then answers the texels
/// bit for bit. The kick still using the surface is waited for first.
///
/// Revert check: without the seed the resolve answers the old words.
#[test]
fn depth_texels_become_the_surface_depth() {
    with_surface(90, 70, |words, tw| {
        for (i, v) in words.iter_mut().enumerate() {
            *v = pattern(i);
        }
        let before = words.to_vec();
        let (w, h, pitch) = (90u32, 70u32, 97u32);
        let texels: Vec<f32> =
            (0..h * pitch).map(|i| yakogl::ds_retention::unorm24_depth(pattern(i as usize + 7) & 0xff_ffff)).collect();
        let d = GlesDraw {
            depth_id: ID,
            ds_w: w,
            ds_h: h,
            depth_texels: texels.as_ptr(),
            depth_texels_pitch: pitch,
            ..GlesDraw::ZERO
        };
        let finishes = core::cell::Cell::new(0);
        // SAFETY: `texels` holds `h` rows of `pitch` floats.
        let seed = unsafe { DepthTexels::of(&d) };
        let sel = ds_cache::select(
            KEY,
            w,
            h,
            GUARD,
            2,
            seed,
            |k| k == 1,
            || {
                finishes.set(finishes.get() + 1);
                0
            },
        )
        .expect("the surface");
        assert_eq!(finishes.get(), 1, "the kick using the surface was waited for");
        assert_eq!(sel.restore[0], None);
        let rows = words.len() as u32 / tw;
        for y in 0..rows {
            for x in 0..tw {
                let (i, old) = ((y * tw + x) as usize, before[(y * tw + x) as usize]);
                let want = if x < w && y < h {
                    (yakogl::ds_retention::depth_unorm24(texels[(y * pitch + x) as usize]) << 8) | (old & 0xff)
                } else {
                    old
                };
                assert_eq!(words[i], want, "({x}, {y})");
            }
        }
        let mut dst = vec![7.5f32; (h * pitch) as usize];
        assert_eq!(resolve(&mut dst, w, h, pitch), 0);
        for y in 0..h {
            for x in 0..w {
                let at = (y * pitch + x) as usize;
                assert_eq!(dst[at].to_bits(), texels[at].to_bits(), "({x}, {y})");
            }
        }
    });
}

/// The depth object drawn in one pair's surface, then attached with another
/// stencil object at a size whose surface has another row stride: a draw
/// that carries texels takes them in the new surface, where a plain draw
/// would have to copy the old plane across strides (refused, -ENOTSUP).
/// The resolve then answers the texels.
///
/// Revert check: moving the plane before the texels refuses the draw.
#[test]
fn depth_texels_need_no_copy_from_a_surface_of_another_stride() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
    }
    let first = DsKey { stencil_id: 0x65, ..KEY };
    ds_cache::select(first, 90, 70, GUARD, 1, None, |_| false, || 0).expect("the first surface");
    ds_cache::drawn(first, 1, false, [true, false], [None, None]);
    let plain = ds_cache::select(KEY, 200, 70, GUARD, 2, None, |_| false, || 0);
    assert_eq!(plain, Err(-95), "a plain draw would copy across strides: refused");
    let (w, h) = (200u32, 70u32);
    let texels: Vec<f32> = (0..w * h).map(|i| yakogl::ds_retention::unorm24_depth(i * 97)).collect();
    let d = GlesDraw {
        depth_id: ID,
        ds_w: w,
        ds_h: h,
        depth_texels: texels.as_ptr(),
        depth_texels_pitch: w,
        ..GlesDraw::ZERO
    };
    // SAFETY: `texels` holds `h` rows of `w` floats.
    let seed = unsafe { DepthTexels::of(&d) };
    ds_cache::select(KEY, w, h, GUARD, 3, seed, |_| false, || 0).expect("the texels need no copy");
    let mut dst = vec![-1.0f32; (w * h) as usize];
    assert_eq!(resolve(&mut dst, w, h, w), 0);
    assert!(dst.iter().zip(&texels).all(|(a, b)| a.to_bits() == b.to_bits()), "the resolve answers the texels");
    yakogl::vivante::backend::gc_shutdown();
}

/// The depth values a case writes: D24S8 a 24-bit value a texel (the
/// extremes at the first texels), Z16 a 16-bit one (`k / 65535`, the values
/// of a `DEPTH_COMPONENT16` attachment).
fn case_depths(z16: bool, h: u32, pitch: u32) -> Vec<f32> {
    (0..h * pitch)
        .map(|i| match (i, z16) {
            (0, _) => 0.0,
            (1, _) => 1.0,
            (2, false) => yakogl::ds_retention::unorm24_depth(0x80_0000),
            (_, false) => yakogl::ds_retention::unorm24_depth(pattern(i as usize) >> 8),
            (_, true) => ((pattern(i as usize) & 0xffff) as f64 / 65535.0) as f32,
        })
        .collect()
}

/// The resolve of a `w` x `h` / `pitch` ask on a 90 x 70 surface in `layout`
/// whose words start as the pattern (each pixel's at its place in the
/// layout) and whose depth `fill` then writes into the pixel bytes.
fn resolve_in(layout: Layout, (w, h, pitch): (u32, u32, u32), fill: impl FnOnce(&mut [u8], u32)) -> Vec<f32> {
    let mut dst = vec![7.5f32; (h * pitch) as usize];
    with_surface_in(layout, 0, 90, 70, |px, stride| {
        let (tw, rows) = (stride / 4, px.len() as u32 / stride);
        for y in 0..rows {
            for x in 0..tw {
                let at = layout::depth_offset(layout, x, y, 4, stride);
                px[at..at + 4].copy_from_slice(&pattern((y * tw + x) as usize).to_ne_bytes());
            }
        }
        fill(px, stride);
        assert_eq!(resolve(&mut dst, w, h, pitch), 0, "{layout:?} {w}x{h}/{pitch}");
    });
    dst
}

/// W12a groundwork. A super-tiled surface whose depth
/// `depth_format::write_super_tiled` wrote resolves (through
/// `depth_format::read_super_tiled`) to the floats the linear resolve gives
/// for the same values written row after row, bit for bit, at every case of
/// [`CASES`], for D24S8 values and for Z16 ones; texels outside the surface
/// and the pitch's padding keep their sentinel in both. Inside, the floats
/// are the values written, as 24-bit depths (`depth_unorm24`).
///
/// Revert check: with `resolve_depth` refusing a super-tiled surface (before
/// W12a) the resolve answers 1; reading it row-linear answers other floats.
#[test]
fn a_super_tiled_surface_resolves_bit_exact_with_the_linear_one() {
    use yakogl::ds_retention::{depth_unorm24, unorm24_depth};
    for z16 in [false, true] {
        for case @ (w, h, pitch) in CASES {
            let src = case_depths(z16, h, pitch);
            let tiled = resolve_in(Layout::SuperTiled, case, |px, stride| {
                depth_format::write_super_tiled(PeDepthFormat::D24S8, px, stride, w, h, &src, pitch)
            });
            let linear = resolve_in(Layout::Linear, case, |px, stride| {
                let (cols, rows) = (w.min(stride / 4), h.min(px.len() as u32 / stride));
                for y in 0..rows {
                    for x in 0..cols {
                        let at = (y * stride + x * 4) as usize;
                        let old = u32::from_ne_bytes(px[at..at + 4].try_into().unwrap());
                        let d = depth_unorm24(src[(y * pitch + x) as usize]);
                        px[at..at + 4].copy_from_slice(&((d << 8) | (old & 0xff)).to_ne_bytes());
                    }
                }
            });
            for y in 0..h {
                for x in 0..pitch {
                    let i = (y * pitch + x) as usize;
                    let what = format!("z16 {z16} {w}x{h}/{pitch} at ({x}, {y})");
                    assert_eq!(tiled[i].to_bits(), linear[i].to_bits(), "{what}");
                    let inside = x < w && x < 128 && y < 128;
                    let want = if inside { unorm24_depth(depth_unorm24(src[i])) } else { 7.5 };
                    assert_eq!(tiled[i].to_bits(), want.to_bits(), "{what}");
                    if inside && !z16 {
                        assert_eq!(tiled[i].to_bits(), src[i].to_bits(), "{what}: a 24-bit depth as written");
                    }
                }
            }
        }
    }
}

/// Z16 itself (a `DEPTH_COMPONENT16` surface, which ds_cache does not make
/// yet: depth_format.rs): `read_super_tiled` of halves written through
/// `write_super_tiled` answers, at every case of [`CASES`], the linear rule
/// of the same halves (`half / 65535`), bit for bit, and the values written.
#[test]
fn a_super_tiled_z16_surface_reads_bit_exact_with_the_linear_rule() {
    let stride = layout::stride(Layout::SuperTiled, 90, 2, false);
    let rows = layout::aligned_height(Layout::SuperTiled, 70, false);
    for (w, h, pitch) in CASES {
        let src = case_depths(true, h, pitch);
        let mut surface = vec![0u8; (stride * rows) as usize];
        depth_format::write_super_tiled(PeDepthFormat::D16, &mut surface, stride, w, h, &src, pitch);
        let mut dst = vec![7.5f32; (h * pitch) as usize];
        depth_format::read_super_tiled(PeDepthFormat::D16, &surface, stride, w, h, &mut dst, pitch);
        for y in 0..h {
            for x in 0..pitch {
                let i = (y * pitch + x) as usize;
                let inside = x < w && x < stride / 2 && y < rows;
                let want = if inside {
                    let at = layout::depth_offset(Layout::SuperTiled, x, y, 2, stride);
                    let half = u16::from_le_bytes([surface[at], surface[at + 1]]);
                    (half as f64 / 65535.0) as f32
                } else {
                    7.5
                };
                assert_eq!(dst[i].to_bits(), want.to_bits(), "{w}x{h}/{pitch} at ({x}, {y})");
                if inside {
                    assert_eq!(dst[i].to_bits(), src[i].to_bits(), "{w}x{h}/{pitch} at ({x}, {y}): as written");
                }
            }
        }
    }
}

/// The GPU addresses of the allocations now.
fn allocated() -> BTreeSet<u64> {
    ALLOCS.lock().unwrap_or_else(|e| e.into_inner()).keys().copied().collect()
}

/// The pixel bytes (`bytes` past the guard) of the one surface allocated
/// since `before` ([`allocated`]).
fn new_surface(before: &BTreeSet<u64>, bytes: usize) -> *mut u8 {
    let mut allocs = ALLOCS.lock().unwrap_or_else(|e| e.into_inner());
    let size = (bytes + 2 * GUARD).div_ceil(8);
    let mut new = allocs.iter_mut().filter(|(gpu, m)| !before.contains(*gpu) && m.len() == size);
    let (_, m) = new.next().expect("the new surface");
    assert!(new.next().is_none(), "one new surface");
    // SAFETY: the allocation holds guard + bytes + guard bytes.
    unsafe { (m.as_mut_ptr() as *mut u8).add(GUARD) }
}

/// W12a groundwork (`copy_plane`). The depth of object ID drawn in a
/// super-tiled surface, then attached with another stencil object to a draw
/// in a linear surface of the same stride: each pixel's depth bits move to
/// its place in the linear surface, whose stencil bits stay (its zeroed
/// memory); attached with a third stencil object to a super-tiled draw, they
/// move back to their super-tiled places. The GPU is made idle for each
/// copy, and each resolve answers the first surface's floats.
///
/// Revert check: before W12a both draws were refused (-ENOTSUP, another
/// layout).
#[test]
fn a_plane_is_copied_super_tiled_to_linear_and_back() {
    let _g = init();
    let (w, h) = (90u32, 70u32);
    let (stride, rows) = (128 * 4u32, 128u32);
    let bytes = (stride * rows) as usize;
    let at = |l: Layout, x: u32, y: u32| layout::depth_offset(l, x, y, 4, stride);
    let word = |px: *const u8, a: usize| {
        assert!(a + 4 <= bytes);
        // SAFETY: four bytes inside a live surface's pixels.
        u32::from_ne_bytes(unsafe { core::slice::from_raw_parts(px.add(a), 4) }.try_into().unwrap())
    };
    let keys = [0x65u32, 0x66, 0x67].map(|s| DsKey { stencil_id: s, ..KEY });
    let layouts = [Layout::SuperTiled, Layout::Linear, Layout::SuperTiled];

    let before = allocated();
    ds_cache::select_in(layouts[0], keys[0], w, h, GUARD, 1, None, |_| false, || 0).expect("the first surface");
    let first = new_surface(&before, bytes);
    {
        // SAFETY: the surface's pixel bytes, no other view of them alive.
        let px = unsafe { core::slice::from_raw_parts_mut(first, bytes) };
        for y in 0..rows {
            for x in 0..stride / 4 {
                let a = at(Layout::SuperTiled, x, y);
                px[a..a + 4].copy_from_slice(&pattern((y * 128 + x) as usize).to_ne_bytes());
            }
        }
    }
    let src = case_depths(false, h, w);
    {
        // SAFETY: as above.
        let px = unsafe { core::slice::from_raw_parts_mut(first, bytes) };
        depth_format::write_super_tiled(PeDepthFormat::D24S8, px, stride, w, h, &src, w);
    }
    ds_cache::drawn(keys[0], 1, false, [true, true], [None, None]);
    let want: Vec<u32> = (0..rows * 128).map(|i| word(first, at(Layout::SuperTiled, i % 128, i / 128))).collect();

    for (k, (key, l)) in keys.iter().zip(layouts).enumerate().skip(1) {
        let before = allocated();
        let finishes = core::cell::Cell::new(0);
        let finish = || {
            finishes.set(finishes.get() + 1);
            0
        };
        let kick = 1 + k as u32;
        ds_cache::select_in(l, *key, w, h, GUARD, kick, None, |_| false, finish).expect("copied across layouts");
        assert_eq!(finishes.get(), 1, "surface {k}: the GPU made idle for the copy");
        let px = new_surface(&before, bytes);
        for y in 0..rows {
            for x in 0..stride / 4 {
                let got = word(px, at(l, x, y));
                assert_eq!(got, want[(y * 128 + x) as usize] & 0xffff_ff00, "surface {k} ({l:?}) at ({x}, {y})");
            }
        }
        let mut dst = vec![7.5f32; (h * w) as usize];
        assert_eq!(resolve(&mut dst, w, h, w), 0);
        assert!(dst.iter().zip(&src).all(|(a, b)| a.to_bits() == b.to_bits()), "surface {k}: the first one's depth");
    }
    yakogl::vivante::backend::gc_shutdown();
}

/// W12a groundwork (`seed_depth`). Depth texels a draw carries become the
/// depth of a super-tiled surface: each word at its super-tiled place takes
/// the texel's 24-bit depth (the bytes `depth_format::write_super_tiled`
/// writes), its stencil byte stays, pixels past the texels stay, and the
/// resolve and `depth_format::read_super_tiled` answer the texels bit for
/// bit.
///
/// Revert check: before W12a the draw was refused (-ENOTSUP).
#[test]
fn depth_texels_become_a_super_tiled_surface_depth() {
    with_surface_in(Layout::SuperTiled, 0, 90, 70, |px, stride| {
        for (i, s) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *s = pattern(i).to_ne_bytes();
        }
        let (w, h, pitch) = (90u32, 70u32, 97u32);
        let texels = case_depths(false, h, pitch);
        let mut via_format = px.to_vec();
        depth_format::write_super_tiled(PeDepthFormat::D24S8, &mut via_format, stride, w, h, &texels, pitch);
        let d = GlesDraw {
            depth_id: ID,
            ds_w: w,
            ds_h: h,
            depth_texels: texels.as_ptr(),
            depth_texels_pitch: pitch,
            ..GlesDraw::ZERO
        };
        // SAFETY: `texels` holds `h` rows of `pitch` floats.
        let seed = unsafe { DepthTexels::of(&d) };
        ds_cache::select_in(Layout::SuperTiled, KEY, w, h, GUARD, 2, seed, |_| false, || 0).expect("the surface");
        assert!(*px == via_format[..], "the bytes write_super_tiled writes, the rest as they were");
        let mut dst = vec![7.5f32; (h * pitch) as usize];
        assert_eq!(resolve(&mut dst, w, h, pitch), 0);
        let mut read = vec![7.5f32; (h * pitch) as usize];
        depth_format::read_super_tiled(PeDepthFormat::D24S8, px, stride, w, h, &mut read, pitch);
        for y in 0..h {
            for x in 0..w {
                let i = (y * pitch + x) as usize;
                assert_eq!(dst[i].to_bits(), texels[i].to_bits(), "resolve ({x}, {y})");
                assert_eq!(read[i].to_bits(), texels[i].to_bits(), "read_super_tiled ({x}, {y})");
            }
        }
    });
}

/// What the 1024 x 1024 resolve costs (printed, not asserted).
#[test]
fn time_one_1024_square_resolve() {
    with_surface(1024, 1024, |words, tw| {
        for (i, v) in words.iter_mut().enumerate() {
            *v = pattern(i);
        }
        let mut dst = vec![0.0f32; 1024 * 1024];
        let mut best = f64::MAX;
        let mut total = 0.0;
        const RUNS: usize = 40;
        for _ in 0..RUNS {
            let t = Instant::now();
            assert_eq!(resolve(&mut dst, 1024, 1024, 1024), 0);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            best = best.min(ms);
            total += ms;
        }
        println!("resolve_depth 1024x1024: best {best:.3} ms, mean {:.3} ms over {RUNS}", total / RUNS as f64);
        assert_eq!(dst[123 * 1024 + 456].to_bits(), rule(words[(123 * tw + 456) as usize]).to_bits());
    });
}
