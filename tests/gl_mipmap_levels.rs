// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//!
//! glGenerateMipmap's CPU filter on odd (NPOT) steps (plan #435 item
//! mipmap-levels-fix). The T6's panthor-gltest --sweep case 250 miplevels
//! (driver/tools/pvrlab/gl_test.c `case_miplevels`) failed on levels 4..7
//! of an 800x600 chain while a 256x256 chain was exact: the Mali back end
//! makes no chain itself (`generate_mipmap: None`), so the GL core's CPU
//! loop in src/gl/texture.rs filters it, and that loop took a truncating
//! 2x2 box on an odd side (75 -> 37: texels 2x and 2x + 1, the last row
//! dropped), shifting every footprint after it. The loop now takes the
//! bilinear sample on the odd steps of a plain RGBA8 chain
//! (`mip_step_gpu_sample`); this file pins that through the API.
//!
//! The rule (gl_test.c `miplevels_axis` / `miplevels_compare`, the bilinear
//! sample Mesa's u_gen_mipmap blit takes): destination texel x of a level
//! dn wide samples the level above (n wide) at u = (x + 0.5) n / dn - 0.5,
//! the floor and the next texel (clamped to the edge) weighted by the
//! fraction, rows the same way; in exact integers v = S / D, D = 4 dw dh,
//! rounded half up. On an even step the weights are 1/4 and this is the 2x2
//! box, so a 256x256 chain is unchanged.
//!
//! What it pins: an 800x600 RGBA8 chain of noise (every byte independent,
//! as case 250 draws it) and a 256x256 one, both through the API into a
//! stand-in back end with the Mali's level layout (`mip_level_align` 64, no
//! `generate_mipmap`), and the same on a packed layout (align 0). Every
//! level is the rule applied to the stored level above it: byte for byte on
//! an even step (the box), within one (case 250's pass, `t.maxd <= 1`) on an
//! odd step, where the loop's f32 weights may round a tie the other way. The
//! odd levels of 800x600 are not the truncating box (the old bytes), its
//! even levels are. The expected bytes are computed here from the rule, not
//! taken from the code.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test gl_mipmap_levels
//! ```

#![cfg(all(feature = "host-test", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, gles_texfmt_bytes, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::state::{glGetError, glPixelStorei};
use yakogl::gl::texture::{glBindTexture, glDeleteTextures, glGenTextures, glGenerateMipmap, glTexImage2D};
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and back ends that make one */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_draw(_d: *const GlesDraw) -> i32 {
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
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

const fn backend_table(name: &'static core::ffi::CStr, mip_level_align: u32) -> YakoglBackend {
    YakoglBackend {
        name: name.as_ptr() as *const c_char,
        native_attrib_formats: 0,
        rt_rgba8888_is_bgra: false,
        mip_level_align,
        compressed_blocks_in_rows: false,
        native_layered_textures: false,
        front_facing_shader_variant: false,
        etc1_decoded_at_upload: false,
        init: Some(b_init),
        shutdown: None,
        draw: Some(b_draw),
        flush: Some(b_ok),
        finish: Some(b_ok),
        finish_previous: None,
        kick_id: None,
        kick_pending: None,
        heap_base: Some(b_heap_base),
        counters: None,
        texture_released: None,
        surface_swapped: None,
        texture_uploaded: None,
        max_instance_divisor: 1,
        wait_kick: None,
        samples_texel_copies: false,
        attachment_gone: None,
        depth_resolve: None,
        query_begin: None,
        query_end: None,
        query_result: None,
        generate_mipmap: None,
        return_mipmap_chain: None,
        linear_row_align: 0,
        uniforms_host_only: false,
        ds_write: None,
        stencil_resolve: None,
        max_samples: 0,
        max_index_size: 0,
    }
}

/// The Mali's layout: every level at level 0's pitch (src/mali/backend.rs
/// MIP_LEVEL_ALIGN), and no GPU chain.
static MALI_LIKE: YakoglBackend = backend_table(c"mip-levels-mali-like", 64);
static PACKED: YakoglBackend = backend_table(c"mip-levels-packed", 0);

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context(b: &'static YakoglBackend) -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: both tables are statics; the lock serialises the tests.
    unsafe {
        ONCE.call_once(|| {
            osal_set_ops(&OSAL);
            backend::g_backend = &PACKED;
            assert!(!context::gl_context_create(8, 8).is_null());
        });
        backend::g_backend = b;
        glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

/* ---- the rule ------------------------------------------------------------ */

/// One axis of the step from `n0` texels to `n1` (gl_test.c
/// `miplevels_axis`): output texel i reads texels lo, hi with weights
/// (den - fr, fr) / den, den = 2 n1.
fn axis(n0: usize, n1: usize) -> Vec<(usize, usize, u64)> {
    (0..n1)
        .map(|i| {
            let num = (2 * i + 1) * n0 - n1;
            let den = 2 * n1;
            let lo = num / den;
            (lo, if lo + 1 < n0 { lo + 1 } else { n0 - 1 }, (num % den) as u64)
        })
        .collect()
}

/// Level (w1 x h1) from the level above (w0 x h0), RGBA8 rows packed: the
/// bilinear sample at each texel centre, S / D rounded half up.
fn rule_step(prev: &[u8], (w0, h0): (usize, usize), (w1, h1): (usize, usize)) -> Vec<u8> {
    let (xs, ys) = (axis(w0, w1), axis(h0, h1));
    let (dx, dy) = (2 * w1 as u64, 2 * h1 as u64);
    let d = dx * dy;
    let mut out = vec![0u8; w1 * h1 * 4];
    for (y, &(ylo, yhi, fy)) in ys.iter().enumerate() {
        for (x, &(xlo, xhi, fx)) in xs.iter().enumerate() {
            let taps = [
                ((ylo * w0 + xlo) * 4, (dx - fx) * (dy - fy)),
                ((ylo * w0 + xhi) * 4, fx * (dy - fy)),
                ((yhi * w0 + xlo) * 4, (dx - fx) * fy),
                ((yhi * w0 + xhi) * 4, fx * fy),
            ];
            for ch in 0..4 {
                let s: u64 = taps.iter().map(|&(p, wt)| wt * u64::from(prev[p + ch])).sum();
                out[(y * w1 + x) * 4 + ch] = ((2 * s + d) / (2 * d)) as u8;
            }
        }
    }
    out
}

/// The truncating 2x2 box the loop took before (texels 2x, 2x + 1 and rows
/// 2y, 2y + 1; a side of 1 not halved), for the "odd levels changed" check.
fn old_box_step(prev: &[u8], (w0, h0): (usize, usize), (w1, h1): (usize, usize)) -> Vec<u8> {
    let (sx, sy) = (if w0 > 1 { 2 } else { 1 }, if h0 > 1 { 2 } else { 1 });
    let n = (sx * sy) as u32;
    let mut out = vec![0u8; w1 * h1 * 4];
    for y in 0..h1 {
        for x in 0..w1 {
            for ch in 0..4 {
                let mut s = 0u32;
                for j in 0..sy {
                    for i in 0..sx {
                        s += u32::from(prev[((y * sy + j) * w0 + x * sx + i) * 4 + ch]);
                    }
                }
                out[(y * w1 + x) * 4 + ch] = ((s + n / 2) / n) as u8;
            }
        }
    }
    out
}

/* ---- the driver ---------------------------------------------------------- */

/// xorshift32, as case 250 seeds its noise.
fn noise(w: usize, h: usize) -> Vec<u8> {
    let mut s: u32 = 0x9e37_79b9 ^ (w as u32 * 4099 + h as u32);
    let mut out = Vec::with_capacity(w * h * 4);
    for _ in 0..w * h {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Every level of the chain of a `w` x `h` RGBA8 noise texture after
/// glGenerateMipmap, rows packed, level 0 first.
fn chain(b: &'static YakoglBackend, w: usize, h: usize) -> Vec<(usize, usize, Vec<u8>)> {
    let _g = context(b);
    let img = noise(w, h);
    let mut name = 0;
    // SAFETY: plain GL calls; `img` holds w*h RGBA8 texels.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            w as GLsizei,
            h as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            img.as_ptr() as *const c_void,
        );
        assert_eq!(glGetError(), GL_NO_ERROR, "{w}x{h} upload");
        glGenerateMipmap(GL_TEXTURE_2D);
        assert_eq!(glGetError(), GL_NO_ERROR, "{w}x{h} glGenerateMipmap");
    }
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Texture, name).expect("a texture name");
    let t = c.texture_object(slot).expect("a texture object");
    assert_eq!(gles_texfmt_bytes(t.texfmt), 4, "RGBA8 storage");
    let levels = (usize::BITS - w.max(h).leading_zeros()) as usize;
    assert_eq!(t.chain_levels as usize, levels, "{w}x{h}: the whole chain is held");
    // SAFETY: the texture owns its live allocation; no kick runs on the host.
    let mem = unsafe { core::slice::from_raw_parts(t.mem.cpu as *const u8, t.mem.size) };
    let mut out = Vec::new();
    for l in 0..levels {
        let (lw, lh) = ((w >> l).max(1), (h >> l).max(1));
        let (off, pitch) = (t.level_off[l] as usize, t.level_pitch_at(l as u32) as usize * 4);
        let mut bytes = Vec::with_capacity(lw * lh * 4);
        for y in 0..lh {
            bytes.extend_from_slice(&mem[off + y * pitch..off + y * pitch + lw * 4]);
        }
        out.push((lw, lh, bytes));
    }
    assert_eq!(out[0].2, img, "{w}x{h}: level 0 is the upload");
    // SAFETY: a name made above.
    unsafe { glDeleteTextures(1, &name) };
    out
}

/// Each level against the rule applied to the stored level above it: exact
/// on an even step, within one on an odd one (gl_test.c case 250 passes a
/// level at max |d| <= 1). Returns the levels (n >= 1) whose bytes are not
/// the old truncating box of the level above.
fn check(b: &'static YakoglBackend, w: usize, h: usize) -> Vec<usize> {
    let levels = chain(b, w, h);
    let mut changed = Vec::new();
    for n in 1..levels.len() {
        let (w0, h0, ref prev) = levels[n - 1];
        let (w1, h1, ref got) = levels[n];
        let odd = (w0 > 1 && w0 % 2 == 1) || (h0 > 1 && h0 % 2 == 1);
        let tol = if odd { 1 } else { 0 };
        let want = rule_step(prev, (w0, h0), (w1, h1));
        if let Some(i) = (0..got.len()).find(|&i| (i32::from(got[i]) - i32::from(want[i])).abs() > tol) {
            let p = i / 4;
            panic!(
                "{w}x{h} level {n} ({w1}x{h1}): texel ({}, {}) channel {} is {}, the rule gives {} (tolerance {tol})",
                p % w1,
                p / w1,
                i % 4,
                got[i],
                want[i]
            );
        }
        if old_box_step(prev, (w0, h0), (w1, h1)) != *got {
            changed.push(n);
        }
    }
    changed
}

/// The 800x600 chain's odd steps are levels 4 (100x75 -> 50x37), 5, 6, 7 and
/// 9 (3x2 -> 1x1); there the chain is not the old box, elsewhere it is.
const ODD_800X600: [usize; 5] = [4, 5, 6, 7, 9];

#[test]
fn an_800x600_chain_is_the_bilinear_rule_at_every_level_on_the_malis_layout() {
    assert_eq!(check(&MALI_LIKE, 800, 600), ODD_800X600);
}

#[test]
fn an_800x600_chain_is_the_bilinear_rule_at_every_level_on_packed_levels() {
    assert_eq!(check(&PACKED, 800, 600), ODD_800X600);
}

#[test]
fn a_256x256_chain_is_the_2x2_box_unchanged() {
    assert!(check(&MALI_LIKE, 256, 256).is_empty());
    assert!(check(&PACKED, 256, 256).is_empty());
}

#[test]
fn odd_tails_take_the_centre_texel_not_the_first_pair() {
    /* 3x1 -> 1x1 samples texel 1 alone (u = 1.0); 5x3 -> 2x1 reads
     * fractions 0.75 and 0.25 */
    for (w, h) in [(3, 1), (1, 3), (5, 3), (75, 37), (257, 255)] {
        check(&PACKED, w, h);
        check(&MALI_LIKE, w, h);
    }
}
