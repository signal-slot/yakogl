// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a 64-bit integer colour target beside
//! targets of other pixel sizes, dEQP-GLES3 family `gc-int64-mrt-beside`
//! (`tools/cts/x2-gles3-families/gc-int64-mrt-beside.txt`, issue #24): the
//! `fragment_out` draw with RG32I + R8I + RGB8 attachments, which the back
//! end refused (`-ENOTSUP`, GL_INVALID_OPERATION at glDrawElements).
//!
//! The pixel engine misplaces 64-bit pixels in a LINEAR surface and has one
//! tiling switch for every target of a draw (PE_LOGIC_OP SINGLE_BUFFER), so
//! such a draw renders every target, the 1- and 4-byte ones too, into a
//! 4x4-tiled shadow of its own pixel size (`src/vivante/wide_target.rs`,
//! `backend::wide_targets_of`; docs/notes/gc-int64-mixed-targets.md). On a
//! host OSAL this file checks, through the back end's public functions:
//!
//! - the draw is taken (`wide_targets_of`), with the 64-bit target in any
//!   slot, and what the shadows cannot serve is not (a target without a CPU
//!   view, one storage in two slots, no 64-bit target at all);
//! - the words the PE state takes for it: a page-aligned shadow a target,
//!   the stride of the padded row in the target's own pixels, its own PE
//!   format, SINGLE_BUFFER 3 with a 16-bit-or-narrower target (Mesa's value)
//!   and 2 without;
//! - tiling round-trips each target's bytes at a size that is not
//!   tile-aligned: tiled in before the draw, every pixel back in its own
//!   storage when the kick retires, the row padding untouched.
//!
//! The stream of the whole draw (PE_PIPE_COLOR_ADDR, the 8-RT bank,
//! PE_LOGIC_OP), its write-back through `gc_finish` and the refusals of
//! `gc_draw` are the unit tests of `src/vivante/backend_tests_wide_mrt.rs`,
//! which hand the back end a CPU view of attachments 1 and up themselves;
//! the GL core hands them over in `GlesDraw::target_cpus`, so a draw that
//! comes through the GL core takes the same path (`tests/es3_int_rt_mrt_gc.rs`).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_int64_mrt_mixed
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_void;
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{hw_target_bank_surface, hw_target_list, pe_color_format, wide_targets_of};
use yakogl::vivante::wide_target::{self as wt, Target};

/* ---- the host OSAL: host memory, the CPU address as the GPU address ------ */

unsafe extern "C" fn h_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let cpu = Box::into_raw(vec![0x5au8; size].into_boxed_slice()) as *mut u8;
    // SAFETY: the caller's out-parameter.
    unsafe {
        *out = OsalGpuMem { cpu: cpu as *mut c_void, gpu: cpu as u64, phys: 0, size, impl_: core::ptr::null_mut() };
    }
    0
}

unsafe extern "C" fn h_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor, made by `h_alloc` or empty.
    let m = unsafe { &mut *mem };
    if !m.cpu.is_null() {
        // SAFETY: `h_alloc`'s box of `size` bytes.
        drop(unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(m.cpu as *mut u8, m.size)) });
    }
    *m = OsalGpuMem::ZERO;
    0
}

unsafe extern "C" fn h_cache(_cpu: *mut c_void, _n: usize) {}

static HOST_OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(h_alloc),
    gpu_free: Some(h_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(h_cache),
    cache_invd: Some(h_cache),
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

/// The shadows are one static of the process: every test takes this lock,
/// installs the host OSAL and starts with no shadow.
static SHADOWS: Mutex<()> = Mutex::new(());

struct Host(#[allow(dead_code)] MutexGuard<'static, ()>);

fn host() -> Host {
    let guard = SHADOWS.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: serialised by the lock above; the ops are a static.
    unsafe { osal_set_ops(&HOST_OSAL) };
    wt::release_all();
    Host(guard)
}

impl Drop for Host {
    fn drop(&mut self) {
        wt::release_all();
    }
}

/* ---- the family's framebuffer ------------------------------------------- */

/// RG32I, R8I and RGB8 (which the GL core stores as XRGB8888).
const FORMATS: [u8; 3] = [GLES_SURF_RG32I, GLES_SURF_R8I, GLES_SURF_XRGB8888];

/// Not tile-aligned: the shadows are padded to 32x16.
const W: u32 = 17;
const H: u32 = 13;
const PADDED_W: u32 = 32;
const PADDED_H: u32 = 16;

fn bpp(format: u8) -> u32 {
    gles_surf_bytes_per_pixel(format)
}

/// A storage's row: one pixel wider than the target, so the copies must
/// keep to the pixels.
fn pitch(format: u8) -> u32 {
    (W + 1) * bpp(format)
}

/// Byte `i` of pixel (x, y) of the target in slot `k`, generation `g`.
fn byte(k: usize, x: u32, y: u32, i: u32, g: u8) -> u8 {
    (x * 7 + y * 31 + i * 3) as u8 ^ (k as u8 * 0x41) ^ g
}

/// The linear image of the target in slot `k`, the row padding 0xee.
fn image(formats: &[u8], k: usize, g: u8) -> Vec<u8> {
    let f = formats[k];
    let mut v = vec![0xeeu8; (pitch(f) * H) as usize];
    for y in 0..H {
        for x in 0..W {
            for i in 0..bpp(f) {
                v[(y * pitch(f) + x * bpp(f) + i) as usize] = byte(k, x, y, i, g);
            }
        }
    }
    v
}

/// A framebuffer of `formats`: its storages (generation 1) and the draw
/// record the GL core builds for it, slot `k` at GPU address `gpu(k)`.
struct Fb {
    formats: Vec<u8>,
    bufs: Vec<Vec<u8>>,
    draw: GlesDraw,
}

fn gpu(k: usize) -> u64 {
    0x4000_0000 + 0x10_0000 * k as u64
}

fn fb(formats: &[u8]) -> Fb {
    let mut bufs: Vec<Vec<u8>> = (0..formats.len()).map(|k| image(formats, k, 1)).collect();
    let mut d = GlesDraw::ZERO;
    (d.target_gpu, d.target_w, d.target_h, d.target_format) = (gpu(0), W, H, formats[0]);
    d.target_cpu = bufs[0].as_mut_ptr() as *mut c_void;
    d.target_pitch = W + 1;
    d.num_targets = formats.len() as u8;
    for (k, &format) in formats.iter().enumerate() {
        d.targets[k] = GlesDrawTarget { gpu: gpu(k), w: W, h: H, format, out_shift: 0 };
    }
    Fb { formats: formats.to_vec(), bufs, draw: d }
}

impl Fb {
    /// The CPU view and row pitch of GL slot `slot`'s storage, as the GL
    /// core would hand them over.
    fn view(&self, slot: u8) -> Option<(*mut u8, u32)> {
        let k = slot as usize;
        Some((self.bufs[k].as_ptr() as *mut u8, pitch(self.formats[k])))
    }

    fn targets(&self) -> Vec<Target> {
        wide_targets_of(&self.draw, |s| self.view(s)).expect("every target takes a shadow").list().to_vec()
    }
}

/// Byte offset of pixel (x, y) in a 4x4-tiled surface `tw` pixels wide of
/// `bpp`-byte pixels: tiles row-major, pixels row-major inside a tile.
fn tiled_at(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    let tile = (y / 4) * (tw / 4) + x / 4;
    ((tile * 16 + (y % 4) * 4 + x % 4) * bpp) as usize
}

/* ---- the tests ----------------------------------------------------------- */

#[test]
fn a_64_bit_integer_target_beside_narrower_ones_takes_one_shadow_a_target() {
    let _host = host();
    for order in [[0usize, 1, 2], [1, 0, 2], [2, 1, 0], [1, 2, 0]] {
        let formats = order.map(|i| FORMATS[i]);
        let f = fb(&formats);
        let w = wide_targets_of(&f.draw, |s| f.view(s)).unwrap_or_else(|| panic!("{order:?}: taken"));
        assert_eq!(w.n, 3);
        for (k, t) in w.list().iter().enumerate() {
            let want = Target {
                gpu: gpu(k),
                cpu: f.bufs[k].as_ptr() as *mut u8,
                w: W,
                h: H,
                pitch: pitch(formats[k]),
                bpp: bpp(formats[k]),
            };
            assert_eq!(*t, want, "{order:?} slot {k}");
        }
    }
    assert_eq!(FORMATS.map(bpp), [8, 1, 4], "64, 8 and 32 bits a pixel");
}

#[test]
fn what_the_shadows_cannot_serve_is_not_taken() {
    let _host = host();
    let f = fb(&FORMATS);
    for missing in 0..3u8 {
        let view = |s: u8| if s == missing { None } else { f.view(s) };
        assert!(wide_targets_of(&f.draw, view).is_none(), "slot {missing} has no CPU view");
    }
    /* the views the GL core hands over today: attachment 0's only */
    assert!(wide_targets_of(&f.draw, |s| if s == 0 { f.view(0) } else { None }).is_none());

    let mut twice = fb(&FORMATS);
    twice.draw.targets[2].gpu = gpu(1);
    assert!(wide_targets_of(&twice.draw, |s| twice.view(s)).is_none(), "one storage in two slots");

    let narrow = fb(&[GLES_SURF_RGBA8888, GLES_SURF_R8I, GLES_SURF_XRGB8888]);
    assert!(wide_targets_of(&narrow.draw, |s| narrow.view(s)).is_none(), "no 64-bit target: the linear path");

    /* a draw buffer set to GL_NONE is no hardware target: the rest is taken */
    let mut gap = fb(&FORMATS);
    gap.draw.targets[1].gpu = 0;
    let w = wide_targets_of(&gap.draw, |s| gap.view(s)).expect("RG32I + RGB8");
    assert_eq!((w.n, w.t[1].gpu, w.t[1].bpp), (2, gpu(2), 4));
}

#[test]
fn the_pe_state_names_a_tiled_shadow_a_target_in_its_own_pixel_size() {
    let _host = host();
    let f = fb(&FORMATS);
    let targets = f.targets();
    assert_eq!(wt::prepare_targets(&targets, || panic!("no finish with free slots")), 0);
    let bound = wt::bind_targets(&targets, 7).expect("one shadow a target");
    let hw = hw_target_list(&f.draw);
    assert_eq!(hw.n, 3);
    let mut addrs = Vec::new();
    for (rt, &ht) in hw.list().iter().enumerate() {
        let format = FORMATS[rt];
        /* the words RT `rt` takes: PE_PIPE_COLOR_ADDR / PE_COLOR_STRIDE for
         * RT0, the 8-RT bank's address and RT_CONFIG for the others */
        let (addr, stride, pe) = hw_target_bank_surface(&f.draw, ht, Some(&bound[rt]));
        assert_eq!(addr, bound[rt].gpu);
        assert_eq!(addr % 4096, 0, "RT{rt}: the shadow starts on a page");
        assert!((0..3).all(|k| addr != gpu(k)), "RT{rt}: never a linear storage");
        assert_eq!(stride, PADDED_W * bpp(format), "RT{rt}: the padded row in its own pixels");
        assert_eq!(stride, wt::target_stride(&targets[rt]));
        assert_eq!(pe, pe_color_format(format).0, "RT{rt}: its own PE format");
        assert_eq!(bound[rt].plane1, 0, "no 128-bit plane");
        addrs.push(addr);
    }
    addrs.sort_unstable();
    addrs.dedup();
    assert_eq!(addrs.len(), 3, "a shadow of its own each");
    /* without the shadows the bank names the storages, linear */
    let (addr, stride, _) = hw_target_bank_surface(&f.draw, hw.list()[1], None);
    assert_eq!(addr, gpu(1));
    assert!(stride < PADDED_W);

    /* one switch for the draw: 3 with the 8-bit target, 2 without */
    assert_eq!(wt::single_buffer_of(&targets), 3);
    assert_eq!(wt::single_buffer_of(&[targets[0], targets[2]]), 2);
    assert_eq!(wt::single_buffer_of(&targets[..1]), 2, "the one-target shadow's value");
}

#[test]
fn tiling_round_trips_each_targets_bytes() {
    let _host = host();
    let mut f = fb(&FORMATS);
    let targets = f.targets();
    let (tiled0, untiled0) = wt::counts();
    assert_eq!(wt::prepare_targets(&targets, || panic!("no finish with free slots")), 0);
    let bound = wt::bind_targets(&targets, 3).expect("one shadow a target");
    let pixels: u64 = FORMATS.iter().map(|&f| u64::from(W * H * bpp(f))).sum();
    assert_eq!(wt::counts(), (tiled0 + pixels, untiled0), "the pixels, not the padding");

    /* tiled in: every pixel at its 4x4-tiled place, the padding zero */
    for (k, b) in bound[..3].iter().enumerate() {
        let n = bpp(FORMATS[k]);
        // SAFETY: the shadow holds the padded size (`h_alloc`'s address).
        let shadow = unsafe { core::slice::from_raw_parts(b.gpu as *const u8, (PADDED_W * PADDED_H * n) as usize) };
        for y in 0..PADDED_H {
            for x in 0..PADDED_W {
                for i in 0..n {
                    let want = if x < W && y < H { byte(k, x, y, i, 1) } else { 0 };
                    assert_eq!(shadow[tiled_at(x, y, PADDED_W, n) + i as usize], want, "target {k} ({x},{y}) byte {i}");
                }
            }
        }
    }

    /* the GPU renders generation 2 into every shadow, and the storages are
     * wiped: only the write-back can restore them */
    for (k, b) in bound[..3].iter().enumerate() {
        let n = bpp(FORMATS[k]);
        for y in 0..H {
            for x in 0..W {
                for i in 0..n {
                    // SAFETY: inside the shadow.
                    unsafe { *(b.gpu as *mut u8).add(tiled_at(x, y, PADDED_W, n) + i as usize) = byte(k, x, y, i, 2) };
                }
            }
        }
    }
    for (k, buf) in f.bufs.iter_mut().enumerate() {
        for y in 0..H {
            let row = (y * pitch(FORMATS[k])) as usize;
            buf[row..row + (W * bpp(FORMATS[k])) as usize].fill(0);
        }
    }
    wt::retire(|kick| kick == 3);
    assert_eq!(wt::counts().1, untiled0, "the kick is still pending: nothing comes back");
    assert!(wt::narrow_newer(&[]), "the R8I and RGB8 shadows are the newer copies");
    wt::retire(|_| false);
    assert_eq!(wt::counts(), (tiled0 + pixels, untiled0 + pixels));
    assert!(!wt::narrow_newer(&[]));
    for (k, buf) in f.bufs.iter().enumerate().take(3) {
        assert_eq!(*buf, image(&FORMATS, k, 2), "target {k}: every pixel back, the row padding untouched");
    }

    /* in and straight back out, nothing drawn: bit for bit */
    assert_eq!(wt::prepare_targets(&targets, || panic!("no finish")), 0);
    wt::bind_targets(&targets, 4).expect("bound");
    wt::retire(|_| false);
    for (k, buf) in f.bufs.iter().enumerate().take(3) {
        assert_eq!(*buf, image(&FORMATS, k, 2), "target {k}");
    }
}
