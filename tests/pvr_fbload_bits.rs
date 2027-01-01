// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR's load of a kept RGBA8 colour buffer (`PVR_INTERNAL_FBLOAD`,
//! src/shaderc/online/powervr/fb_load.rs) copies every bit: run in the byte
//! model (tests/usc_exec) over an 800x600 target with the words
//! `record_frame_quad` binds, upright and flipped, single- and multisampled,
//! pixel output 0 is the texel under the pixel. HOST-ONLY.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_fbload_bits
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use std::collections::BTreeMap;
use yakogl::pvr::internal::{PVR_INTERNAL_FBLOAD, PVR_INTERNAL_TABLE};
use yakogl::shaderc::online::powervr::decode::for_each_group;
use yakogl::shaderc::online::powervr::isa::ops_for;

mod usc_exec;
use usc_exec::{run_binary, set_rgba8_image, Inputs};

const W: u32 = 800;
const H: u32 = 600;

fn program() -> Vec<u8> {
    let sh = &PVR_INTERNAL_TABLE[PVR_INTERNAL_FBLOAD].shader;
    // SAFETY: a row of the generated table points at its `[u32; usc_dw]` static.
    let words = unsafe { std::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) };
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// Pixel output 0 of the load at pixel (x, y) of memory; no other output.
/// `nearest` stays off, so a coordinate off the texel's centre, where a
/// LINEAR sampler would blend, is refused.
fn load(code: &[u8], (x, y): (u32, u32), flip: bool, samples: u32) -> u32 {
    let mut inp = Inputs::new(x * 1024 + y);
    inp.samples = samples;
    let at = |p: u32, f: f32| (p as f32 + f).to_bits();
    let (sx, sy) = if samples == 1 { (0.5, 0.5) } else { (0.375, 0.625) };
    inp.frag_xy = [at(x, 0.5), at(x, sx), at(y, 0.5), at(y, sy)];
    /* u_flip, then gl_FragCoord's pair: both `fragcoord_y_pair` */
    let pair = if flip { [-1.0f32, H as f32] } else { [1.0, 0.0] };
    for (k, v) in pair.iter().chain(&pair).enumerate() {
        inp.shared[20 + k] = v.to_bits();
    }
    let out = run_binary(code, &inp, true).unwrap_or_else(|e| panic!("({x}, {y}) flip {flip}: {e}"));
    assert_eq!(out.keys().collect::<Vec<_>>(), [&0], "({x}, {y}) flip {flip}: pixel output 0 alone");
    out[&0]
}

/// All 256 values of each channel, at the four corners: the texel under the
/// pixel holds the value, a different one in each channel, and every other
/// texel its complement.
#[test]
fn every_value_of_every_channel_comes_back() {
    let code = program();
    for at in [(0, 0), (W - 1, 0), (0, H - 1), (W - 1, H - 1)] {
        for v in 0..=255u8 {
            let want = u32::from_le_bytes([v, v.wrapping_add(85), !v, v.wrapping_mul(3)]);
            set_rgba8_image(Some((W, H, Box::new(move |x, y| if (x, y) == at { want } else { !want }))));
            for flip in [false, true] {
                for samples in [1, 4] {
                    let got = load(&code, at, flip, samples);
                    assert_eq!(got, want, "{at:?} value {v} flip {flip} samples {samples}: {got:#010x} {want:#010x}");
                }
            }
        }
    }
}

/// Every pixel of the first and last row and column reads its own texel: each
/// texel of the image holds its position.
#[test]
fn every_edge_pixel_reads_its_own_texel() {
    let code = program();
    let texel = |x: u32, y: u32| x | y << 16;
    set_rgba8_image(Some((W, H, Box::new(texel))));
    let rows = (0..W).flat_map(|x| [(x, 0), (x, H - 1)]);
    let columns = (0..H).flat_map(|y| [(0, y), (W - 1, y)]);
    for (x, y) in rows.chain(columns) {
        for flip in [false, true] {
            assert_eq!(load(&code, (x, y), flip, 1), texel(x, y), "({x}, {y}) flip {flip}");
        }
    }
}

/// The program is the short one, and its one fetch is in texels: the encoding
/// without `nncoords` would read a normalised coordinate.
#[test]
fn the_load_is_six_groups_with_one_texel_fetch() {
    let mut fetches = Vec::new();
    let n = for_each_group(&program(), |_, g| {
        for (_, phase, r) in g.instrs() {
            if ops_for(r, phase).any(|o| o.name == "smp") {
                let f: BTreeMap<&str, Option<u32>> =
                    ["nncoords", "pplod", "sno"].into_iter().map(|f| (f, r.get(f))).collect();
                fetches.push(f);
            }
        }
        Ok(())
    })
    .expect("decodes");
    assert_eq!(n, 6, "two position reads, the fetch, its wait, the pack, the output move");
    assert_eq!(fetches, [BTreeMap::from([("nncoords", Some(1)), ("pplod", Some(0)), ("sno", Some(0))])]);
}
