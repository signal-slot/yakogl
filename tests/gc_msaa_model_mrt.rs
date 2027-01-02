// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The pixel-engine model of `tests/common/gc_msaa_model.rs` follows colour
//! targets 1 to 7 as well as target 0 (issue #24).
//!
//! The back end does not draw several 4x targets yet, so the streams here are
//! written by hand: the register numbers and bits are literals from Mesa
//! 26.2.1 (src/etnaviv/hw/state_3d.xml.h, etnaviv_state.c), not the driver's
//! constants. Each case runs the model on a [`Platform`] of its own and looks
//! at the bytes in the targets' memory. No GL and no back end runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_msaa_model_mrt
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
use yakogl::vivante::layout::{offset, Layout};

/// Two targets' addresses and the bytes each allocation has.
const A: u32 = 0x10_0000;
const B: u32 = 0x20_0000;
const BYTES: usize = 0x2_0000;
/// What the memory holds before a draw.
const OLD: u8 = 0xee;

const MULTI_SAMPLE_CONFIG: u32 = 0x3818;
/// MSAA_SAMPLES 4X and NONE, with MSAA_ENABLES 0xf.
const FOUR: u32 = 0xf2;
const ONE: u32 = 0xf0;

fn platform(addrs: &[u32]) -> Platform {
    let mut p = Platform::default();
    for &a in addrs {
        let word = u64::from_ne_bytes([OLD; 8]);
        p.allocs.insert(a.into(), vec![word; BYTES / 8].into_boxed_slice());
    }
    p
}

/// A stream of one-register LOAD_STATEs and one DRAW_INSTANCED.
fn stream(states: &[(u32, u32)]) -> Vec<u32> {
    let mut w: Vec<u32> = states.iter().flat_map(|&(reg, v)| [0x0801_0000 | (reg >> 2), v]).collect();
    w.extend([0x6000_0000, 0, 0, 0]);
    w
}

/// Target 0's words: PE_COLOR_FORMAT, PE_COLOR_STRIDE, PE_PIPE_COLOR_ADDR,
/// and PE_LOGIC_OP's SINGLE_BUFFER.
fn rt0(format: u32, stride: u32, addr: u32, single: u32) -> Vec<(u32, u32)> {
    vec![(0x142c, format), (0x1434, stride), (0x1460, addr), (0x14a4, single << 8)]
}

/// Target `rt`'s words: PE_RT_PIPE_COLOR_ADDR_8, PE_RT_CONFIG_8 and
/// PE_HALTI5_RT_COLORMASK.
fn bank(rt: u32, config: u32, addr: u32, mask: u32) -> [(u32, u32); 3] {
    let i = rt - 1;
    [(0x14800 + 0x20 * i, addr), (0x14900 + 4 * i, config), (0x14920 + 4 * i, mask)]
}

/// PS_CONTROL's RT_COUNT for `n` targets.
fn count(n: u32) -> (u32, u32) {
    (0x1010, (n - 1) << 8)
}

/// Target 0 super-tiled A8R8G8B8 with every channel; stride 64 samples.
const SUPER0: u32 = 0x0010_2f06;
/// A target past the first, super-tiled A8R8G8B8; stride 128 samples.
const SUPER1: u32 = 0x1460_0200;

/// A layer whose colour names the sample and the target.
fn ramp(k: u8) -> Layer {
    Layer::Paint(Box::new(move |x, y| Some([x as u8, y as u8, k, 0x80 | k])))
}

/// The whole allocation at `addr` must be [`OLD`] but for the `n` x `n`
/// samples, which hold `want(x, y)`.
fn check(p: &mut Platform, addr: u32, l: Layout, stride: u32, n: u32, want: impl Fn(u8, u8) -> Vec<u8>) {
    let mut all = vec![OLD; BYTES];
    for y in 0..n {
        for x in 0..n {
            let px = want(x as u8, y as u8);
            let at = offset(l, x, y, px.len() as u32, stride);
            all[at..at + px.len()].copy_from_slice(&px);
        }
    }
    let got = bytes(p, addr.into(), BYTES);
    if let Some(i) = (0..BYTES).find(|&i| got[i] != all[i]) {
        panic!("target at {addr:#x}, byte {i:#x}: {:#x}, not {:#x}", got[i], all[i]);
    }
}

fn two_super_tiled() -> Vec<(u32, u32)> {
    let mut s = rt0(SUPER0, 0x100, A, 2);
    s.extend(bank(1, SUPER1, B, 0xf0));
    s.extend([count(2), (MULTI_SAMPLE_CONFIG, FOUR)]);
    s
}

#[test]
fn two_4x_targets_each_get_their_own_samples() {
    let mut p = platform(&[A, B]);
    /* 40 pixels are 80 samples: target 1 reaches its second super-tile and
     * its second super-tile row, where the stride counts */
    p.extent = Some((40, 40));
    p.layers.extend([ramp(1), ramp(2)]);
    let mut s = rt0(SUPER0, 0x200, A, 2);
    /* a wider target 1: 192 samples a row */
    s.extend(bank(1, 0x1460_0300, B, 0xf0));
    s.extend([count(2), (MULTI_SAMPLE_CONFIG, FOUR)]);
    run_model(&stream(&s), &mut p);
    assert!(p.layers.is_empty());
    assert_eq!(p.ms_draws, [u64::from(A)]);
    for (k, addr, stride) in [(1u8, A, 0x200), (2, B, 0x300)] {
        for (x, y) in (0..80).flat_map(|y| (0..80).map(move |x| (x, y))) {
            let at = u64::from(addr) + offset(Layout::SuperTiled, x, y, 4, stride) as u64;
            assert_eq!(bytes(&mut p, at, 4), [k, y as u8, x as u8, 0x80 | k], "target {k}, sample ({x}, {y})");
        }
        /* by hand: the next 4x4 tile, the tile below, the next super-tile and
         * the first one of the next super-tile row */
        for (x, y, at) in [(4u8, 0u8, 64), (0, 4, 128), (64, 0, 0x4000), (0, 64, 64 * stride)] {
            assert_eq!(bytes(&mut p, u64::from(addr + at), 4), [k, y, x, 0x80 | k], "target {k} at {at:#x}");
        }
    }
}

#[test]
fn nothing_outside_the_samples_changes_and_padding_is_per_target() {
    let mut p = platform(&[A, B]);
    p.layers.extend([ramp(1), ramp(2)]);
    run_model(&stream(&two_super_tiled()), &mut p);
    check(&mut p, A, Layout::SuperTiled, 0x100, 32, |x, y| vec![1, y, x, 0x81]);
    check(&mut p, B, Layout::SuperTiled, 0x200, 32, |x, y| vec![2, y, x, 0x82]);

    /* the garbage fills each target's own padding: 64 and 128 samples a row */
    p.pad_garbage = Some([9; 4]);
    p.layers.extend([ramp(1), ramp(2)]);
    run_model(&stream(&two_super_tiled()), &mut p);
    for (addr, stride) in [(A, 0x100u32), (B, 0x200)] {
        let len = (stride * 64) as usize;
        let all = bytes(&mut p, addr.into(), BYTES);
        assert!(all[..len].iter().all(|&b| b != OLD), "target {addr:#x}: padding left out");
        assert!(all[len..].iter().all(|&b| b == OLD), "target {addr:#x}: past its storage");
    }
}

#[test]
fn the_format_is_each_targets_own() {
    let mut p = platform(&[A, B]);
    /* R8G8B8A8 integer in target 0 (FORMAT_EXT 0x19), R5G6B5 in target 1 */
    let mut s = rt0(0x1910_2f10, 0x100, A, 3);
    s.extend(bank(1, 0x1440_0080, B, 0xf0));
    s.extend([count(2), (MULTI_SAMPLE_CONFIG, FOUR)]);
    p.layers.extend([ramp(1), all([0xff, 0x80, 0x08, 0xff])]);
    run_model(&stream(&s), &mut p);
    check(&mut p, A, Layout::SuperTiled, 0x100, 32, |x, y| vec![x, y, 1, 0x81]);
    /* R 31, G 32, B 1 */
    check(&mut p, B, Layout::SuperTiled, 0x80, 32, |_, _| vec![0x01, 0xfc]);
}

#[test]
fn single_sampled_targets_are_drawn_when_the_test_asks() {
    /* SINGLE_BUFFER 1: linear rows; 2: 4x4 tiles */
    for (single, l) in [(1, Layout::Linear), (2, Layout::Tiled)] {
        let mut s = rt0(0x0001_0f06, 0x40, A, single);
        s.extend(bank(1, 0x0060_0080, B, 0x1f0));
        s.extend([count(2), (MULTI_SAMPLE_CONFIG, ONE)]);

        let mut p = platform(&[A, B]);
        p.layers.extend([ramp(1), ramp(2)]);
        run_model(&stream(&s), &mut p);
        assert_eq!((p.layers.len(), p.target_draws.len()), (2, 0), "{l:?}: not asked for");

        p.single_sampled = true;
        run_model(&stream(&s), &mut p);
        assert!(p.layers.is_empty() && p.ms_draws.is_empty());
        check(&mut p, A, l, 0x40, 16, |x, y| vec![1, y, x, 0x81]);
        check(&mut p, B, l, 0x80, 16, |x, y| vec![2, y, x, 0x82]);
    }
}

#[test]
fn a_super_tiled_target_may_be_single_sampled() {
    let mut p = platform(&[A, B]);
    let mut s = two_super_tiled();
    s.push((MULTI_SAMPLE_CONFIG, ONE));
    p.layers.extend([ramp(1), ramp(2)]);
    run_model(&stream(&s), &mut p);
    check(&mut p, A, Layout::SuperTiled, 0x100, 16, |x, y| vec![1, y, x, 0x81]);
    check(&mut p, B, Layout::SuperTiled, 0x200, 16, |x, y| vec![2, y, x, 0x82]);
}

#[test]
fn a_masked_target_is_left_alone_and_takes_no_layer() {
    for masked in [0, 1] {
        let mut p = platform(&[A, B]);
        let mut s = two_super_tiled();
        s.push(if masked == 0 { (0x142c, SUPER0 & !0xf00) } else { (0x14920, 0) });
        p.layers.extend([ramp(7)]);
        run_model(&stream(&s), &mut p);
        assert!(p.layers.is_empty());
        let drawn = |n| move |x, y| if n { vec![7, y, x, 0x87] } else { vec![OLD; 4] };
        check(&mut p, A, Layout::SuperTiled, 0x100, 32, drawn(masked != 0));
        check(&mut p, B, Layout::SuperTiled, 0x200, 32, drawn(masked != 1));
    }
}

#[test]
fn all_eight_targets_are_followed_and_rt_count_ends_them() {
    let addrs: Vec<u32> = (1..=8).map(|k| k * A).collect();
    let mut s = rt0(SUPER0, 0x100, addrs[0], 2);
    for rt in 1..8 {
        s.extend(bank(rt, 0x1460_0100, addrs[rt as usize], 0xf0));
    }
    s.push((MULTI_SAMPLE_CONFIG, FOUR));
    for n in [1, 3, 8] {
        let mut p = platform(&addrs);
        s.push(count(n));
        p.layers.extend((0..n).map(|k| ramp(k as u8)));
        run_model(&stream(&s), &mut p);
        assert!(p.layers.is_empty(), "{n} targets");
        assert_eq!(p.target_draws[0].len(), n as usize);
        for (k, &addr) in addrs.iter().enumerate() {
            let (k, on) = (k as u8, k < n as usize);
            let want = |x, y| if on { vec![k, y, x, 0x80 | k] } else { vec![OLD; 4] };
            check(&mut p, addr, Layout::SuperTiled, 0x100, 32, want);
        }
    }
}

#[test]
fn a_reload_reads_each_targets_own_storage() {
    const SRC: u32 = 0x30_0000;
    let mut p = platform(&[A, B, SRC]);
    /* two linear images of 16 x 16 pixels, one after the other */
    for i in 0..512u32 {
        bytes(&mut p, u64::from(SRC + 4 * i), 4).copy_from_slice(&i.to_le_bytes());
    }
    p.layers.extend([0, 0x400].map(|o| Layer::Broadcast { src: u64::from(SRC + o) }));
    run_model(&stream(&two_super_tiled()), &mut p);
    let pixel =
        |base: u32| move |x: u8, y: u8| (base + u32::from(y / 2) * 16 + u32::from(x / 2)).to_le_bytes().to_vec();
    check(&mut p, A, Layout::SuperTiled, 0x100, 32, pixel(0));
    check(&mut p, B, Layout::SuperTiled, 0x200, 32, pixel(256));
}

#[test]
#[should_panic(expected = "target 1: SUPER_TILED and SUPER_TILED_NEW go together")]
fn one_super_tile_bit_alone_is_refused() {
    let mut s = two_super_tiled();
    s.push((0x14900, SUPER1 & !0x0400_0000));
    run_model(&stream(&s), &mut platform(&[A, B]));
}

#[test]
#[should_panic(expected = "target 1: register 0x14900 was not written")]
fn an_enabled_target_without_words_is_refused() {
    let mut s = rt0(SUPER0, 0x100, A, 2);
    s.extend([count(2), (MULTI_SAMPLE_CONFIG, FOUR)]);
    run_model(&stream(&s), &mut platform(&[A, B]));
}
