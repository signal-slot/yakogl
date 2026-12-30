// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): the depth and stencil resolve of a 4x FBO's depth
//! surface, `ds_cache::resolve_plane` (step G1 of the 4x depth/stencil
//! design, docs/notes/es3-msaa-renderbuffers.md).
//!
//! A 4x FBO draws into a scale-2 surface (`ds_cache::key_of(gl, 2)`, twice
//! as wide and high), each pixel's four samples a 2x2 block of D24S8 words of
//! that grid. On the GC7000UL the back end makes it super-tiled (item
//! msaa-ds; `tests/gc_msaa_fbo_depth.rs`); the cache also reads a `Linear`
//! one, row-linear at its row stride `align64(2w) * 4`. The test seeds such a
//! surface through the real `select_in` and the probes `memory_of`,
//! `stride_of` and `planes_of`, with a different value in each of a pixel's
//! four words, and checks that the resolve of pixel (x, y) is the word at
//! row 2y, column 2x (sample 0): depth `(word >> 8) / (2^24 - 1)` as `f32`,
//! stencil `word & 0xff`. Elements past the surface and the pitch's padding
//! keep their sentinel. A plane that holds a whole clear (in its surface or
//! parked) is that value everywhere; a plane in no surface answers 1.
//!
//! The write, `ds_cache::write_plane` (`gc_ds_write`, step G2), is the
//! resolve's reverse into a 1x surface: a rectangle into a held plane, the
//! other plane's bits kept; a Cleared plane first filled whole with its
//! value; the probe (an empty rectangle) 0 for a Live or Cleared plane and 1
//! for an Undefined one. Into a 4x `Linear` surface (gc-ds-write-scale2)
//! the write and the depth seed (`select_in` with texels) give each pixel's
//! value to all four words of its 2x2 block; a 4x `SuperTiled` surface (what a 4x
//! draw on the GC7000UL makes, item msaa-ds) takes the same values at the
//! super-tiled places of that grid. A clear value parked from a surface of one scale is restored
//! into a surface of the other.
//!
//! The resolve does not depend on `msaa-fbo` (a scale-2 surface is the
//! cache's own), so the file needs only the Vivante host back end and runs
//! in every gpu-vivante row of tools/check.sh's CONFIGS:
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_msaa_ds_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::ds_retention::Plane;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::ds_cache::{self, DsKey, PlaneOut};
use yakogl::vivante::layout::Layout;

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
/// A depth-stencil renderbuffer (bit 30 clear: not a texture).
const ID: u32 = 0x0000_0071;
const KEY: DsKey = DsKey { depth_id: ID, depth_gen: 1, stencil_id: ID, stencil_gen: 1, scale: 2 };
const SENTINEL_F: f32 = -7.5;
const SENTINEL_S: u8 = 0xa5;

/// The depth rule: bits 31..8 of the word, over 2^24 - 1.
fn depth_of(word: u32) -> f32 {
    ((word >> 8) as f64 / 16_777_215.0) as f32
}

/// The stencil rule: bits 7..0.
fn stencil_of(word: u32) -> u8 {
    (word & 0xff) as u8
}

/// A fixed word for (row, column) of the surface: every word differs from
/// the other three of its 2x2 block in both planes.
fn word_at(r: usize, c: usize) -> u32 {
    let mut x = ((r * 4099 + c) as u32).wrapping_mul(0x9e37_79b9) | 1;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    /* the sample (r & 1, c & 1) in the low two bits of each plane */
    let s = ((r & 1) << 1 | (c & 1)) as u32;
    (x & !0x0300 & !0x03) | s << 8 | s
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

fn shutdown() {
    yakogl::vivante::backend::gc_shutdown();
}

/// Select `key`'s surface for a `w` x `h` draw (the surface is `scale`
/// times that on each axis) and record a draw that `writes` and `clears`.
fn draw(key: DsKey, w: u32, h: u32, kick: u32, writes: [bool; 2], clears: [Option<u32>; 2]) {
    let s = key.scale;
    ds_cache::select_in(Layout::Linear, key, w * s, h * s, GUARD, kick, None, |_| false, || 0).expect("a surface");
    ds_cache::drawn(key, kick, false, writes, clears);
}

/// `key`'s surface words, seeded with [`word_at`]: the words and the row
/// stride in words.
fn seed(key: DsKey) -> (&'static mut [u32], usize) {
    let (mem, bytes) = ds_cache::memory_of(key).expect("a surface");
    let stride = ds_cache::stride_of(key).expect("a surface") as usize / 4;
    // SAFETY: the allocation holds guard + bytes + guard bytes, word-aligned
    // past GUARD; it lives until the test shuts the back end down (and is
    // leaked by p_gpu_free after that).
    let words = unsafe { core::slice::from_raw_parts_mut((mem.cpu as *mut u8).add(GUARD) as *mut u32, bytes / 4) };
    for (i, w) in words.iter_mut().enumerate() {
        *w = word_at(i / stride, i % stride);
    }
    (words, stride)
}

fn resolve_depth(id: u32, dst: &mut [f32], w: u32, h: u32, pitch: u32) -> i32 {
    assert!(dst.len() >= (h * pitch) as usize);
    // SAFETY: `h` rows of `pitch` floats.
    unsafe { ds_cache::resolve_plane(id, PlaneOut::Depth(dst.as_mut_ptr()), w, h, pitch, GUARD, |_| 0) }
}

fn resolve_stencil(id: u32, dst: &mut [u8], w: u32, h: u32, pitch: u32) -> i32 {
    assert!(dst.len() >= (h * pitch) as usize);
    // SAFETY: `h` rows of `pitch` bytes.
    unsafe { ds_cache::resolve_plane(id, PlaneOut::Stencil(dst.as_mut_ptr()), w, h, pitch, GUARD, |_| 0) }
}

/// (draw w, draw h, ask w, ask h, pitch): odd widths end the row's `u128`
/// middle at every remainder; the last two ask past the surface (a 40 x 40
/// draw's surface is 128 words, 64 pixels, a row and 64 pixel rows).
const CASES: [(u32, u32, u32, u32, u32); 7] = [
    (40, 40, 40, 40, 40),
    (40, 40, 37, 23, 41),
    (13, 9, 13, 9, 13),
    (13, 9, 3, 2, 5),
    (1, 1, 1, 1, 1),
    (40, 40, 70, 66, 72),
    (64, 33, 65, 33, 65),
];

/// Pixel (x, y)'s expected word, or `None` past the surface.
fn expected(words: &[u32], stride: usize, x: usize, y: usize) -> Option<u32> {
    (2 * x < stride).then(|| words.get(2 * y * stride + 2 * x).copied()).flatten()
}

#[test]
fn depth_resolve_reads_sample_0_of_every_pixel() {
    for (dw, dh, w, h, pitch) in CASES {
        let _g = init();
        draw(KEY, dw, dh, 1, [true, true], [None, None]);
        assert_eq!(ds_cache::planes_of(KEY), Some([Plane::LIVE; 2]));
        let (words, stride) = seed(KEY);
        let mut out = vec![SENTINEL_F; (h * pitch) as usize];
        assert_eq!(resolve_depth(ID, &mut out, w, h, pitch), 0, "{dw}x{dh} ask {w}x{h}/{pitch}");
        for y in 0..h as usize {
            for x in 0..pitch as usize {
                let got = out[y * pitch as usize + x];
                let want = if x < w as usize { expected(words, stride, x, y).map(depth_of) } else { None };
                assert_eq!(
                    got.to_bits(),
                    want.unwrap_or(SENTINEL_F).to_bits(),
                    "{dw}x{dh} ask {w}x{h}/{pitch}: depth at ({x}, {y})"
                );
            }
        }
        shutdown();
    }
}

#[test]
fn stencil_resolve_reads_sample_0_of_every_pixel() {
    for (dw, dh, w, h, pitch) in CASES {
        let _g = init();
        draw(KEY, dw, dh, 1, [true, true], [None, None]);
        let (words, stride) = seed(KEY);
        let mut out = vec![SENTINEL_S; (h * pitch) as usize];
        assert_eq!(resolve_stencil(ID, &mut out, w, h, pitch), 0, "{dw}x{dh} ask {w}x{h}/{pitch}");
        for y in 0..h as usize {
            for x in 0..pitch as usize {
                let got = out[y * pitch as usize + x];
                let want = if x < w as usize { expected(words, stride, x, y).map(stencil_of) } else { None };
                assert_eq!(got, want.unwrap_or(SENTINEL_S), "{dw}x{dh} ask {w}x{h}/{pitch}: stencil at ({x}, {y})");
                if x < w as usize && want.is_some() {
                    assert_eq!(got & 3, 0, "sample 0's marker at ({x}, {y})");
                }
            }
        }
        shutdown();
    }
}

/// The same surface at scale 1 reads word (y, x) for the stencil, as the
/// depth always has (tests/gc_depth_resolve.rs).
#[test]
fn stencil_resolve_of_a_single_sampled_surface_reads_word_y_x() {
    let _g = init();
    let key = DsKey { scale: 1, ..KEY };
    draw(key, 37, 11, 1, [true, true], [None, None]);
    let (words, stride) = seed(key);
    let (w, h, pitch) = (37u32, 11u32, 40u32);
    let mut out = vec![SENTINEL_S; (h * pitch) as usize];
    assert_eq!(resolve_stencil(ID, &mut out, w, h, pitch), 0);
    for y in 0..h as usize {
        for x in 0..pitch as usize {
            let want = if x < w as usize { stencil_of(words[y * stride + x]) } else { SENTINEL_S };
            assert_eq!(out[y * pitch as usize + x], want, "stencil at ({x}, {y})");
        }
    }
    shutdown();
}

#[test]
fn a_cleared_4x_plane_fills_its_clear_value() {
    let _g = init();
    let (d, s) = (0.375f32, 0x5au32);
    draw(KEY, 20, 10, 1, [false, false], [Some(d.to_bits()), Some(s)]);
    assert_eq!(ds_cache::planes_of(KEY), Some([Plane::cleared(d.to_bits()), Plane::cleared(s)]));
    /* words that are not the clear: the resolve must not read them */
    let _ = seed(KEY);
    let mut fd = vec![SENTINEL_F; 20 * 10];
    let mut fs = vec![SENTINEL_S; 20 * 10];
    assert_eq!(resolve_depth(ID, &mut fd, 20, 10, 20), 0);
    assert_eq!(resolve_stencil(ID, &mut fs, 20, 10, 20), 0);
    assert!(fd.iter().all(|v| v.to_bits() == d.to_bits()), "depth is the clear everywhere");
    assert!(fs.iter().all(|&v| v == s as u8), "stencil is the clear everywhere");
    shutdown();
}

#[test]
fn a_parked_4x_plane_fills_its_clear_value() {
    let _g = init();
    let (d, s) = (0.625f32, 0x3cu32);
    draw(KEY, 8, 8, 1, [false, false], [Some(d.to_bits()), Some(s)]);
    /* every slot to other pairs: the cleared surface, the least recently
     * used, goes and its clear values are parked */
    for i in 0..ds_cache::ENTRIES as u32 {
        let other = DsKey { depth_id: 0x200 + i, depth_gen: 1, stencil_id: 0x200 + i, stencil_gen: 1, scale: 1 };
        draw(other, 8, 8, 2 + i, [false, false], [None, None]);
    }
    assert!(ds_cache::memory_of(KEY).is_none(), "the cleared surface went to another pair");
    assert!(ds_cache::parked_len() >= 2, "both planes parked");
    let mut fd = vec![SENTINEL_F; 8 * 8];
    let mut fs = vec![SENTINEL_S; 8 * 8];
    assert_eq!(resolve_depth(ID, &mut fd, 8, 8, 8), 0);
    assert_eq!(resolve_stencil(ID, &mut fs, 8, 8, 8), 0);
    assert!(fd.iter().all(|v| v.to_bits() == d.to_bits()), "depth is the parked clear everywhere");
    assert!(fs.iter().all(|&v| v == s as u8), "stencil is the parked clear everywhere");
    shutdown();
}

#[test]
fn a_plane_in_no_surface_answers_1() {
    let _g = init();
    /* another object drawn: ID is in no surface and not parked */
    draw(DsKey { depth_id: 0x300, stencil_id: 0x300, ..KEY }, 8, 8, 1, [true, true], [None, None]);
    let mut fd = vec![SENTINEL_F; 64];
    let mut fs = vec![SENTINEL_S; 64];
    assert_eq!(resolve_depth(ID, &mut fd, 8, 8, 8), 1);
    assert_eq!(resolve_stencil(ID, &mut fs, 8, 8, 8), 1);
    assert!(fd.iter().all(|v| v.to_bits() == SENTINEL_F.to_bits()), "nothing written");
    assert!(fs.iter().all(|&v| v == SENTINEL_S), "nothing written");
    /* and one whose stencil point is empty has no stencil plane */
    let depth_only = DsKey { depth_id: 0x301, stencil_id: 0, stencil_gen: 0, ..KEY };
    draw(depth_only, 8, 8, 2, [true, false], [None, None]);
    assert_eq!(resolve_stencil(0x301, &mut fs, 8, 8, 8), 1);
    assert_eq!(resolve_depth(0x301, &mut fd, 8, 8, 8), 0);
    shutdown();
}

/// The read waits for the kick that last wrote the surface, and a failed
/// wait is the answer.
#[test]
fn the_resolve_waits_for_the_writing_kick() {
    let _g = init();
    draw(KEY, 8, 8, 9, [true, true], [None, None]);
    let mut out = vec![0u8; 64];
    let waited = core::cell::Cell::new(0);
    // SAFETY: 8 rows of 8 bytes.
    let rc = unsafe {
        ds_cache::resolve_plane(ID, PlaneOut::Stencil(out.as_mut_ptr()), 8, 8, 8, GUARD, |k| {
            waited.set(k);
            -5
        })
    };
    assert_eq!((rc, waited.get()), (-5, 9));
    shutdown();
}

#[test]
fn the_table_has_the_stencil_resolve() {
    let _g = init();
    let t = &yakogl::vivante::backend::yakogl_backend_vivante;
    let f = t.stencil_resolve.expect("stencil_resolve is set");
    let mut out = vec![SENTINEL_S; 16];
    // SAFETY: 4 rows of 4 bytes.
    assert_eq!(unsafe { f(0x400, out.as_mut_ptr(), 4, 4, 4) }, 1, "an object in no surface");
    assert!(out.iter().all(|&v| v == SENTINEL_S));
    shutdown();
}

/* ---- ds_write (`ds_cache::write_plane`, `gc_ds_write`) ---------------------- */

/// `write_plane` of plane `p` (0 depth, 1 stencil) from `src`, no kick
/// pending.
#[allow(clippy::too_many_arguments)]
fn write<T>(id: u32, p: usize, src: &[T], x: u32, y: u32, w: u32, h: u32, pitch: u32) -> i32 {
    assert!(w == 0 || h == 0 || src.len() >= ((h - 1) * pitch + w) as usize);
    // SAFETY: `h` rows of `pitch` elements at `src`.
    unsafe { ds_cache::write_plane(id, p, src.as_ptr() as *const c_void, x, y, w, h, pitch, GUARD, |_| false, || 0) }
}

fn probe(id: u32, p: usize) -> i32 {
    write::<u32>(id, p, &[0], 0, 0, 0, 0, 0)
}

/// The unorm24 of a depth, as the write rounds it.
fn unorm24(d: f32) -> u32 {
    (d.clamp(0.0, 1.0) as f64 * 16_777_215.0 + 0.5) as u32
}

/// A rectangle into a held (Live) 1x plane changes only its own pixels and
/// only its plane's bits; rows are top-down at GL's y (word row y).
#[test]
fn ds_write_puts_a_rectangle_into_a_held_plane() {
    let _g = init();
    let key = DsKey { scale: 1, ..KEY };
    draw(key, 37, 11, 1, [true, true], [None, None]);
    let (words, stride) = seed(key);
    let before: Vec<u32> = words.to_vec();
    assert_eq!(probe(ID, 0), 0, "a live depth plane can be written");
    assert_eq!(probe(ID, 1), 0, "a live stencil plane can be written");
    let (x, y, w, h, pitch) = (3u32, 2u32, 5u32, 4u32, 7u32);
    let depth: Vec<f32> = (0..h * pitch).map(|i| (i as f32 + 0.5) / 64.0).collect();
    let stencil: Vec<u8> = (0..h * pitch).map(|i| (i * 7 + 3) as u8).collect();
    assert_eq!(write(ID, 0, &depth, x, y, w, h, pitch), 0);
    assert_eq!(write(ID, 1, &stencil, x, y, w, h, pitch), 0);
    for r in 0..words.len() / stride {
        for c in 0..stride {
            let old = before[r * stride + c];
            let inside = (x as usize..(x + w) as usize).contains(&c) && (y as usize..(y + h) as usize).contains(&r);
            let want = if inside {
                let at = (r - y as usize) * pitch as usize + (c - x as usize);
                unorm24(depth[at]) << 8 | stencil[at] as u32
            } else {
                old
            };
            assert_eq!(words[r * stride + c], want, "word ({r}, {c})");
        }
    }
    assert_eq!(ds_cache::planes_of(key), Some([Plane::LIVE; 2]));
    /* and the resolve reads the rectangle back */
    let mut all = vec![SENTINEL_F; 37 * 11];
    assert_eq!(resolve_depth(ID, &mut all, 37, 11, 37), 0);
    for r in 0..h as usize {
        for c in 0..w as usize {
            let (got, d) = (all[(y as usize + r) * 37 + x as usize + c], depth[r * pitch as usize + c]);
            assert!((got - d).abs() <= 1.0 / 16_777_215.0, "depth ({c}, {r})");
        }
    }
    shutdown();
}

/// A plane that holds a whole clear only is filled with it first: after a
/// rectangle, every other pixel reads the clear and the plane is Live; the
/// other plane's bits are kept.
#[test]
fn ds_write_materialises_a_cleared_plane() {
    let _g = init();
    let key = DsKey { scale: 1, ..KEY };
    let (d, st) = (0.375f32, 0x5au32);
    draw(key, 20, 10, 1, [false, true], [Some(d.to_bits()), None]);
    assert_eq!(ds_cache::planes_of(key), Some([Plane::cleared(d.to_bits()), Plane::LIVE]));
    let (words, stride) = seed(key);
    let before: Vec<u32> = words.to_vec();
    assert_eq!(probe(ID, 0), 0, "a cleared plane can be written");
    let src = [0.875f32; 4];
    assert_eq!(write(ID, 0, &src, 4, 6, 2, 2, 2), 0);
    assert_eq!(ds_cache::planes_of(key), Some([Plane::LIVE; 2]));
    for (i, &got) in words.iter().enumerate() {
        let (r, c) = (i / stride, i % stride);
        let depth = if (4..6).contains(&c) && (6..8).contains(&r) { unorm24(0.875) } else { unorm24(d) };
        assert_eq!(got, depth << 8 | (before[i] & 0xff), "word ({r}, {c})");
    }
    /* a stencil clear materialises the same way, the depth bits kept */
    let key2 = DsKey { depth_id: 0x501, stencil_id: 0x501, scale: 1, ..KEY };
    draw(key2, 8, 8, 2, [true, false], [None, Some(st)]);
    let (w2, s2) = seed(key2);
    let before2: Vec<u32> = w2.to_vec();
    assert_eq!(write(0x501, 1, &[0xc3u8], 1, 1, 1, 1, 1), 0);
    for (i, &got) in w2.iter().enumerate() {
        let s = if i == s2 + 1 { 0xc3 } else { st };
        assert_eq!(got, (before2[i] & 0xffff_ff00) | s, "word {i}");
    }
    shutdown();
}

/// The probe answers 1 only for a plane nothing holds (Undefined): never
/// drawn, drawn without writing that plane, or gone.
#[test]
fn ds_write_probe_answers_1_for_an_undefined_plane() {
    let _g = init();
    assert_eq!(probe(ID, 0), 1, "never drawn");
    assert_eq!(probe(ID, 1), 1, "never drawn");
    let key = DsKey { scale: 1, ..KEY };
    /* a surface whose planes nothing wrote: Undefined */
    draw(key, 8, 8, 1, [false, false], [None, None]);
    assert_eq!(ds_cache::planes_of(key), Some([Plane::UNDEFINED; 2]));
    assert_eq!(probe(ID, 0), 1, "drawn, but nothing written");
    let (words, _) = seed(key);
    let before: Vec<u32> = words.to_vec();
    assert_eq!(write(ID, 0, &[0.5f32], 0, 0, 1, 1, 1), 1, "nothing to write into");
    assert_eq!(words.to_vec(), before, "nothing written");
    /* drawn, then gone */
    draw(key, 8, 8, 2, [true, true], [None, None]);
    assert_eq!(probe(ID, 0), 0);
    ds_cache::gone(ID, |_| false);
    assert_eq!(probe(ID, 0), 1, "its contents are gone");
    assert_eq!(probe(ID, 1), 1, "its contents are gone");
    /* the table's entry answers the same */
    let f = yakogl::vivante::backend::yakogl_backend_vivante.ds_write.expect("ds_write is set");
    let z = 0u32;
    // SAFETY: an empty rectangle reads nothing.
    assert_eq!(unsafe { f(ID, 0, &z as *const u32 as *const c_void, 0, 0, 0, 0, 0) }, 1);
    // SAFETY: as above; plane 2 is neither.
    assert_eq!(unsafe { f(ID, 2, &z as *const u32 as *const c_void, 0, 0, 0, 0, 0) }, -22);
    shutdown();
}

/// A rectangle into a held 4x plane (was -ENOTSUP before gc-ds-write-scale2):
/// pixel (x, y)'s element goes into all four words of its 2x2 block (word
/// rows 2y and 2y + 1, columns 2x and 2x + 1), only its plane's bits; every
/// other word stays; the resolve reads the rectangle back.
#[test]
fn ds_write_fills_every_sample_of_a_4x_plane() {
    let _g = init();
    let (pw, ph) = (37u32, 11u32);
    draw(KEY, pw, ph, 1, [true, true], [None, None]);
    let (words, stride) = seed(KEY);
    let before: Vec<u32> = words.to_vec();
    assert_eq!(probe(ID, 0), 0, "a live 4x depth plane can be written");
    assert_eq!(probe(ID, 1), 0, "a live 4x stencil plane can be written");
    let (x, y, w, h, pitch) = (3u32, 2u32, 5u32, 4u32, 7u32);
    let depth: Vec<f32> = (0..h * pitch).map(|i| (i as f32 + 0.5) / 64.0).collect();
    let stencil: Vec<u8> = (0..h * pitch).map(|i| (i * 7 + 3) as u8).collect();
    assert_eq!(write(ID, 0, &depth, x, y, w, h, pitch), 0);
    assert_eq!(write(ID, 1, &stencil, x, y, w, h, pitch), 0);
    for r in 0..words.len() / stride {
        for c in 0..stride {
            let (px, py) = (c / 2, r / 2);
            let inside = (x as usize..(x + w) as usize).contains(&px) && (y as usize..(y + h) as usize).contains(&py);
            let want = if inside {
                let at = (py - y as usize) * pitch as usize + (px - x as usize);
                unorm24(depth[at]) << 8 | stencil[at] as u32
            } else {
                before[r * stride + c]
            };
            assert_eq!(words[r * stride + c], want, "word ({r}, {c})");
        }
    }
    assert_eq!(ds_cache::planes_of(KEY), Some([Plane::LIVE; 2]));
    let mut all = vec![SENTINEL_F; (pw * ph) as usize];
    assert_eq!(resolve_depth(ID, &mut all, pw, ph, pw), 0);
    let mut st = vec![SENTINEL_S; (pw * ph) as usize];
    assert_eq!(resolve_stencil(ID, &mut st, pw, ph, pw), 0);
    for r in 0..h as usize {
        for c in 0..w as usize {
            let i = (y as usize + r) * pw as usize + x as usize + c;
            let at = r * pitch as usize + c;
            assert!((all[i] - depth[at]).abs() <= 1.0 / 16_777_215.0, "depth ({c}, {r})");
            assert_eq!(st[i], stencil[at], "stencil ({c}, {r})");
        }
    }
    shutdown();
}

/// The rectangle of a 4x write is in pixels: the surface's pixel width is
/// half its word width, and a rectangle past it is -EINVAL, nothing written.
#[test]
fn ds_write_checks_a_4x_rectangle_in_pixels() {
    let _g = init();
    draw(KEY, 8, 8, 1, [true, true], [None, None]);
    let (words, stride) = seed(KEY);
    let before: Vec<u32> = words.to_vec();
    let (cols, rows) = ((stride / 2) as u32, (words.len() / stride / 2) as u32);
    assert_eq!(write(ID, 1, &[1u8; 2], cols - 1, 0, 2, 1, 2), -22, "past the right edge");
    assert_eq!(write(ID, 1, &[1u8], 0, rows, 1, 1, 1), -22, "past the last row");
    assert_eq!(words.to_vec(), before, "nothing written");
    /* the last pixel is in: its block is the last two words of the last two rows */
    assert_eq!(write(ID, 1, &[0x77u8], cols - 1, rows - 1, 1, 1, 1), 0);
    for (i, &got) in words.iter().enumerate() {
        let (r, c) = (i / stride, i % stride);
        let block = r >= 2 * rows as usize - 2 && c >= stride - 2;
        let want = if block { (before[i] & 0xffff_ff00) | 0x77 } else { before[i] };
        assert_eq!(got, want, "word ({r}, {c})");
    }
    shutdown();
}

/// A cleared 4x plane is filled whole with its clear first (every sample),
/// then the rectangle goes into every sample of its pixels; the other
/// plane's bits are kept.
#[test]
fn ds_write_materialises_a_cleared_4x_plane() {
    let _g = init();
    let key = DsKey { depth_id: 0x502, stencil_id: 0x502, ..KEY };
    let (d, s) = (0.5f32, 3u32);
    draw(key, 8, 8, 2, [false, true], [Some(d.to_bits()), None]);
    assert_eq!(ds_cache::planes_of(key), Some([Plane::cleared(d.to_bits()), Plane::LIVE]));
    let (words, stride) = seed(key);
    let before: Vec<u32> = words.to_vec();
    assert_eq!(probe(0x502, 0), 0, "a cleared 4x plane can be written");
    assert_eq!(write(0x502, 0, &[0.875f32; 4], 1, 2, 2, 2, 2), 0);
    assert_eq!(ds_cache::planes_of(key), Some([Plane::LIVE; 2]));
    for (i, &got) in words.iter().enumerate() {
        let (r, c) = (i / stride, i % stride);
        let inside = (1..3).contains(&(c / 2)) && (2..4).contains(&(r / 2));
        let depth = if inside { unorm24(0.875) } else { unorm24(d) };
        assert_eq!(got, depth << 8 | (before[i] & 0xff), "word ({r}, {c})");
    }
    /* a stencil clear the same way, the depth bits kept */
    let key2 = DsKey { depth_id: 0x503, stencil_id: 0x503, ..KEY };
    draw(key2, 8, 8, 3, [true, false], [None, Some(s)]);
    let (w2, s2) = seed(key2);
    let before2: Vec<u32> = w2.to_vec();
    assert_eq!(write(0x503, 1, &[0xc3u8], 1, 1, 1, 1, 1), 0);
    for (i, &got) in w2.iter().enumerate() {
        let (r, c) = (i / s2, i % s2);
        let st = if (2..4).contains(&r) && (2..4).contains(&c) { 0xc3 } else { s };
        assert_eq!(got, (before2[i] & 0xffff_ff00) | st, "word ({r}, {c})");
    }
    shutdown();
}

/// The word index of (`c`, `r`) of a super-tiled surface's grid, `stride`
/// words a row.
fn super_at(stride: usize, r: usize, c: usize) -> usize {
    yakogl::vivante::layout::depth_offset(Layout::SuperTiled, c as u32, r as u32, 4, stride as u32 * 4) / 4
}

/// A 4x `SuperTiled` surface (what the back end makes a 4x one, measured on
/// the Armadillo-X2) is written as a `Linear` one is, each word at its
/// super-tiled place: a rectangle's pixels in all four words of their 2x2
/// blocks, the other plane's bits and every other word kept.
#[test]
fn ds_write_fills_the_blocks_of_a_4x_super_tiled_plane() {
    let _g = init();
    ds_cache::select_in(Layout::SuperTiled, KEY, 16, 16, GUARD, 1, None, |_| false, || 0).expect("a surface");
    ds_cache::drawn(KEY, 1, false, [true, true], [None, None]);
    let (words, stride) = seed(KEY);
    let before: Vec<u32> = words.to_vec();
    assert_eq!(probe(ID, 0), 0);
    assert_eq!(probe(ID, 1), 0);
    /* pixels (1..3, 2..4): grid columns 2..6, rows 4..8 */
    assert_eq!(write(ID, 0, &[0.25f32; 4], 1, 2, 2, 2, 2), 0);
    assert_eq!(write(ID, 1, &[7u8; 4], 1, 2, 2, 2, 2), 0);
    for r in 0..words.len() / stride {
        for c in 0..stride {
            let i = super_at(stride, r, c);
            let want = if (2..6).contains(&c) && (4..8).contains(&r) { unorm24(0.25) << 8 | 7 } else { before[i] };
            assert_eq!(words[i], want, "grid word ({r}, {c})");
        }
    }
    assert_eq!(ds_cache::planes_of(KEY), Some([Plane::LIVE; 2]));
    shutdown();
}

/// Select `key` for a `w` x `h` pixel draw with depth texels `t` (`h` rows
/// of `pitch` floats), in `layout`.
fn select_seeded(layout: Layout, key: DsKey, t: &[f32], w: u32, h: u32, pitch: u32) -> Result<ds_cache::Selected, i32> {
    let d = yakogl::backend::GlesDraw {
        depth_id: key.depth_id,
        ds_w: w,
        ds_h: h,
        depth_texels: t.as_ptr(),
        depth_texels_pitch: pitch,
        ..yakogl::backend::GlesDraw::ZERO
    };
    assert!(t.len() >= (h * pitch) as usize);
    // SAFETY: `t` holds `h` rows of `pitch` floats and outlives the call.
    let seed = unsafe { yakogl::ds_retention::DepthTexels::of(&d) };
    assert!(seed.is_some());
    let s = key.scale;
    ds_cache::select_in(layout, key, w * s, h * s, GUARD, 1, seed, |_| false, || 0)
}

/// Depth texels seeded into a 4x surface (was -ENOTSUP before
/// gc-ds-write-scale2): texel (x, y) in all four words of pixel (x, y)'s
/// block, the stencil bits kept, words past the texels unchanged; the depth
/// plane is Live and no clear restores it.
#[test]
fn seed_depth_fills_every_sample_of_a_4x_surface() {
    let _g = init();
    let (w, h, pitch) = (13u32, 9u32, 15u32);
    /* a first draw makes the surface, seeded with known words */
    draw(KEY, w, h, 1, [false, true], [None, None]);
    let (words, stride) = seed(KEY);
    let before: Vec<u32> = words.to_vec();
    let texels: Vec<f32> = (0..h * pitch).map(|i| (i as f32 * 3.0 + 1.0) / 512.0).collect();
    let sel = select_seeded(Layout::Linear, KEY, &texels, w, h, pitch).expect("seeded");
    assert_eq!(sel.restore[0], None, "the texels are the depth: no clear");
    assert_eq!(ds_cache::planes_of(KEY).map(|p| p[0]), Some(Plane::LIVE));
    for (i, &got) in words.iter().enumerate() {
        let (r, c) = (i / stride, i % stride);
        let (px, py) = (c / 2, r / 2);
        let want = if px < w as usize && py < h as usize {
            unorm24(texels[py * pitch as usize + px]) << 8 | (before[i] & 0xff)
        } else {
            before[i]
        };
        assert_eq!(got, want, "word ({r}, {c})");
    }
    let mut out = vec![SENTINEL_F; (w * h) as usize];
    assert_eq!(resolve_depth(ID, &mut out, w, h, w), 0);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let t = texels[y * pitch as usize + x];
            assert!((out[y * w as usize + x] - t).abs() <= 1.0 / 16_777_215.0, "depth ({x}, {y})");
        }
    }
    shutdown();
}

/// A 4x `SuperTiled` surface takes texels as a `Linear` one does, each word
/// at its super-tiled place: texel (x, y) in all four words of pixel
/// (x, y)'s block, the stencil bits kept, the words past the texels
/// unchanged, and the plane reads back as the texels.
#[test]
fn seed_depth_fills_every_sample_of_a_4x_super_tiled_surface() {
    let _g = init();
    ds_cache::select_in(Layout::SuperTiled, KEY, 16, 16, GUARD, 1, None, |_| false, || 0).expect("a surface");
    let (words, stride) = seed(KEY);
    let before: Vec<u32> = words.to_vec();
    let texels: Vec<f32> = (0..64).map(|i| (i as f32 * 5.0 + 2.0) / 512.0).collect();
    select_seeded(Layout::SuperTiled, KEY, &texels, 8, 8, 8).expect("seeded");
    assert_eq!(ds_cache::planes_of(KEY).map(|p| p[0]), Some(Plane::LIVE));
    for r in 0..words.len() / stride {
        for c in 0..stride {
            let i = super_at(stride, r, c);
            let want = if c < 16 && r < 16 {
                unorm24(texels[(r / 2) * 8 + c / 2]) << 8 | (before[i] & 0xff)
            } else {
                before[i]
            };
            assert_eq!(words[i], want, "grid word ({r}, {c})");
        }
    }
    let mut out = vec![SENTINEL_F; 64];
    assert_eq!(resolve_depth(ID, &mut out, 8, 8, 8), 0);
    for (i, (o, t)) in out.iter().zip(&texels).enumerate() {
        assert!((o - t).abs() <= 1.0 / 16_777_215.0, "depth of texel {i}");
    }
    shutdown();
}

/// Every surface slot to other pairs: the least recently used (the one
/// drawn first) goes, its clear values parked.
fn evict_all() {
    for i in 0..ds_cache::ENTRIES as u32 {
        let other = DsKey { depth_id: 0x600 + i, depth_gen: 1, stencil_id: 0x600 + i, stencil_gen: 1, scale: 1 };
        draw(other, 8, 8, 10 + i, [false, false], [None, None]);
    }
}

/// A clear parked from a surface of one scale and later selected at the
/// other: restored at the destination's scale (its surface's planes hold
/// the clear value, `restore` names it), and the parked entry is gone. Both
/// ways, 1x to 4x and 4x to 1x.
#[test]
fn a_parked_clear_is_restored_at_the_other_scale() {
    let one = DsKey { scale: 1, ..KEY };
    for (from, to) in [(one, KEY), (KEY, one)] {
        let _g = init();
        let (d, s) = (0.625f32, 0x3cu32);
        draw(from, 8, 8, 1, [false, false], [Some(d.to_bits()), Some(s)]);
        evict_all();
        assert!(ds_cache::memory_of(from).is_none(), "the cleared surface went to another pair");
        assert_eq!(ds_cache::parked_len(), 2, "both planes parked");
        let sel = ds_cache::select_in(Layout::Linear, to, 8 * to.scale, 8 * to.scale, GUARD, 20, None, |_| false, || 0)
            .expect("a surface");
        assert_eq!(sel.restore, [Some(d.to_bits()), Some(s)], "scale {} to {}", from.scale, to.scale);
        assert_eq!(ds_cache::planes_of(to), Some([Plane::cleared(d.to_bits()), Plane::cleared(s)]));
        assert_eq!(ds_cache::parked_len(), 0, "taken, not left behind");
        /* the restored plane is written at the destination's scale */
        assert_eq!(probe(ID, 0), 0);
        let (words, _) = seed(to);
        assert_eq!(write(ID, 0, &[0.25f32], 0, 0, 1, 1, 1), 0);
        let blk = if to.scale == 2 { 2 } else { 1 };
        let stride = ds_cache::stride_of(to).unwrap() as usize / 4;
        for (i, &got) in words.iter().enumerate() {
            let (r, c) = (i / stride, i % stride);
            let depth = if r < blk && c < blk { unorm24(0.25) } else { unorm24(d) };
            assert_eq!(got >> 8, depth, "scale {} word ({r}, {c})", to.scale);
        }
        shutdown();
    }
}

/// Depth texels seeded into a 4x draw of an object whose clears were parked
/// from a 1x surface: the texels replace the depth, the parked depth is
/// dropped (not restored later), the parked stencil is restored.
#[test]
fn a_seed_drops_a_depth_clear_parked_at_the_other_scale() {
    let _g = init();
    let one = DsKey { scale: 1, ..KEY };
    let (d, s) = (0.625f32, 0x3cu32);
    draw(one, 8, 8, 1, [false, false], [Some(d.to_bits()), Some(s)]);
    evict_all();
    assert_eq!(ds_cache::parked_len(), 2);
    let texels = vec![0.125f32; 64];
    let sel = select_seeded(Layout::Linear, KEY, &texels, 8, 8, 8).expect("seeded");
    assert_eq!(sel.restore, [None, Some(s)]);
    assert_eq!(ds_cache::planes_of(KEY), Some([Plane::LIVE, Plane::cleared(s)]));
    assert_eq!(ds_cache::parked_len(), 0, "nothing left parked");
    shutdown();
}

/// A rectangle past the surface is refused whole (-EINVAL), nothing written;
/// a pending kick that used the surface is finished first.
#[test]
fn ds_write_checks_the_rectangle_and_waits_for_a_pending_kick() {
    let _g = init();
    let key = DsKey { scale: 1, ..KEY };
    draw(key, 8, 8, 4, [true, true], [None, None]);
    let (words, stride) = seed(key);
    let before: Vec<u32> = words.to_vec();
    let rows = words.len() / stride;
    let src = vec![0u8; 2];
    assert_eq!(write(ID, 1, &src, stride as u32 - 1, 0, 2, 1, 2), -22, "past the right edge");
    assert_eq!(write(ID, 1, &src, 0, rows as u32, 1, 1, 1), -22, "past the last row");
    assert_eq!(words.to_vec(), before, "nothing written");
    let finished = core::cell::Cell::new(0);
    // SAFETY: one row of one byte.
    let rc = unsafe {
        ds_cache::write_plane(
            ID,
            1,
            [9u8].as_ptr() as *const c_void,
            0,
            0,
            1,
            1,
            1,
            GUARD,
            |k| k == 4,
            || {
                finished.set(finished.get() + 1);
                0
            },
        )
    };
    assert_eq!((rc, finished.get()), (0, 1), "kick 4 is pending: finished first");
    assert_eq!(words[0] & 0xff, 9);
    /* a failed finish is the answer, nothing written */
    // SAFETY: as above.
    let rc = unsafe {
        ds_cache::write_plane(ID, 1, [10u8].as_ptr() as *const c_void, 0, 0, 1, 1, 1, GUARD, |_| true, || -5)
    };
    assert_eq!(rc, -5);
    assert_eq!(words[0] & 0xff, 9);
    shutdown();
}

/// A renderbuffer drawn 1x, then 4x, then 1x keeps its depth and stencil
/// through the moves: 1 to 4 broadcasts a pixel into its 2x2 block, 4 to 1
/// takes sample 0 (word (2x, 2y)).
#[test]
fn a_plane_moves_between_1x_and_4x_surfaces() {
    let _g = init();
    let one = DsKey { scale: 1, ..KEY };
    let (w, h) = (37u32, 11u32);
    draw(one, w, h, 1, [true, true], [None, None]);
    let (words1, stride1) = seed(one);
    let before: Vec<u32> = words1.to_vec();
    /* the 4x draw takes the planes over: every pixel fills its block */
    draw(KEY, w, h, 2, [true, true], [None, None]);
    assert_eq!(ds_cache::planes_of(KEY), Some([Plane::LIVE; 2]));
    assert_eq!(ds_cache::planes_of(one), Some([Plane::UNDEFINED; 2]), "the 1x surface gave them up");
    let (mem, bytes) = ds_cache::memory_of(KEY).expect("a 4x surface");
    let stride4 = ds_cache::stride_of(KEY).expect("a 4x surface") as usize / 4;
    // SAFETY: as `seed`: guard + bytes + guard, live until shutdown.
    let w4 = unsafe { core::slice::from_raw_parts_mut((mem.cpu as *mut u8).add(GUARD) as *mut u32, bytes / 4) };
    for y in 0..h as usize {
        for x in 0..w as usize {
            let want = before[y * stride1 + x];
            for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                assert_eq!(w4[(2 * y + dy) * stride4 + 2 * x + dx], want, "4x word ({}, {})", 2 * y + dy, 2 * x + dx);
            }
        }
    }
    /* the 4x draw changes sample 0 of some pixels; the 1x draw gets those */
    let mut want = before.clone();
    for y in 0..h as usize {
        for x in 0..w as usize {
            if (x + y) % 3 == 0 {
                let v = word_at(y + 100, x + 7);
                w4[2 * y * stride4 + 2 * x] = v;
                want[y * stride1 + x] = v;
            }
        }
    }
    draw(one, w, h, 3, [true, true], [None, None]);
    assert_eq!(ds_cache::planes_of(one), Some([Plane::LIVE; 2]));
    assert_eq!(ds_cache::planes_of(KEY), Some([Plane::UNDEFINED; 2]));
    let (mem, bytes) = ds_cache::memory_of(one).expect("a 1x surface");
    // SAFETY: as above.
    let w1 = unsafe { core::slice::from_raw_parts((mem.cpu as *const u8).add(GUARD) as *const u32, bytes / 4) };
    for y in 0..h as usize {
        for x in 0..w as usize {
            assert_eq!(w1[y * stride1 + x], want[y * stride1 + x], "1x word ({y}, {x})");
        }
    }
    /* and the plane reads back through the resolve from the 1x surface */
    let mut out = vec![SENTINEL_S; (w * h) as usize];
    assert_eq!(resolve_stencil(ID, &mut out, w, h, w), 0);
    for y in 0..h as usize {
        for x in 0..w as usize {
            assert_eq!(out[y * w as usize + x], stencil_of(want[y * stride1 + x]), "stencil ({x}, {y})");
        }
    }
    shutdown();
}
