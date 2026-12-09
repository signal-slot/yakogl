// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-powervr,shaderc-online
//!
//! PowerVR: the tile-buffer output spill of the AM62P board probe's shapes
//! (gl_test 251 `spillprobe`, driver/tools/pvrlab/gl_test_spillprobe.inc)
//! stores each spilled dword from the register after its address pair
//! (plan #337 item fix-spill-h6; the AM62P tile-buffer spill family:
//! `fragment_out.array` int/uint, the half-float arrays, `common.modf`
//! vec3/vec4, the precision matrix cases, the `fragment_out.random` spill
//! seeds). The fix is in `TileStores` (src/shaderc/online/powervr/assemble.rs,
//! commit 11514517c, plan #349 item pvr-tb-spill-fix); tests/pvr_tb_spill_layout.rs
//! pins its store sequence against pco's for the dEQP shapes, and this file
//! pins it for the probe's own shapes, including RGBA8UI beside RGBA32UI.
//!
//! The probe (probe-spill-board, hypothesis H6) drew these shapes with every
//! output dword naming its component, target and pixel. The target in the
//! output registers was right; every spilled target read back zeros or
//! another pixel's or target's dwords, in every arm: tile buffers four
//! times Mesa's size (H1), SLC-cached (H3), the end-of-tile program with 8
//! temporaries (H3), filled instead of zeroed (the stores covered exactly
//! the right buffers, so the addresses were right, H4), and with 96
//! temporaries declared (then exactly zeros). That is what a store that
//! takes its dword from the register after the address pair does when that
//! register was never written: Mesa's pco builds `vec {lo, hi, data}` and
//! names its third register as the data (pco_trans_nir.c:663-691), and
//! yakogl's store had put the address in `scratch + 3`, `+ 4` and named the
//! dword's own temporary instead. At the normal temporary count
//! `scratch + 5` lay past the declared temporaries (another instance's
//! register: moved and other-target dwords); with 96 it was the program's
//! own unwritten register (zeros).
//!
//! Pinned here, for the five probe shapes (2x RGBA32UI, RGBA32UI+RGBA8UI,
//! RGBA8UI+RGBA32UI, 3x RGBA32UI, 4x RGBA32UI), with the probe's own
//! fragment shaders:
//!
//! - every `st.tiled` names as its data the register after its address
//!   pair, written by a move in the same program before the store;
//! - that register is within the temporaries the program declares, so it
//!   is never another instance's;
//! - through the host byte model (tests/usc_exec, which stores the register
//!   after the pair as the board does), at pixels across the 64x64 target,
//!   each spilled target's dwords reach its tile buffer at the pixel's
//!   offset with the self-naming value the probe checks
//!   (`0x5 << 28 | c << 24 | k << 16 | y << 8 | x`).
//!
//! HOST-ONLY: no GPU runs. The board check is single-case gl_test 251 with
//! `spill bad pixels (drawn shapes) = 0` on the AM62P.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_tilebuf_spill_board
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use yakogl::pvr::mrt_layout::{layout, Place};
use yakogl::shaderc::online::powervr::chain::{compile_fragment_targets, TargetPack};
use yakogl::shaderc::online::powervr::decode::{decode_group, Group};
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::operands::{dsts, srcs, Operand};
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::ShcIntRt;

mod usc_exec;

/* `regbank` (isa_tables.rs ENUMS) */
const TEMP: u32 = 1;

/// Output registers a pixel has (CR_USC_PIXEL_OUTPUT_CTRL width 4).
const REGS: u32 = 4;

/// The probe's targets are 64x64 (gl_test's TW x TH).
const SIZE: u32 = 64;

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Rec {
    temps: u16,
    num_tile_buffers: u8,
    tile_buffer_sh: u16,
    /// gl_FragCoord.y's (scale, offset) pair in the shared file, plus one.
    fragcoord_ytf_off1: u16,
    image: Vec<u8>,
}

fn compile(src: &str, targets: &[TargetPack]) -> Rec {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("front end: {}", e.msg));
        let rec = compile_fragment_targets(&l.module, &l.reflection, a, targets)
            .unwrap_or_else(|e| panic!("{targets:?}: chain: {e:?}"));
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        Rec {
            temps: rec.temps,
            num_tile_buffers: rec.num_tile_buffers,
            tile_buffer_sh: rec.tile_buffer_sh,
            fragcoord_ytf_off1: rec.fragcoord_ytf_off1,
            image: code.iter().flat_map(|w| w.to_le_bytes()).collect(),
        }
    })
    .unwrap()
}

fn groups(image: &[u8]) -> Vec<Group> {
    let mut off = 0usize;
    let mut out = Vec::new();
    while off < image.len() {
        let g = decode_group(image, off).expect("decodes");
        off += g.total;
        out.push(g);
    }
    out
}

fn names(g: &Group) -> Vec<&'static str> {
    g.instrs().filter_map(|(_, ph, r)| ops_for(r, ph).next().map(|o| o.name)).collect()
}

fn group_srcs(g: &Group) -> [Option<Operand>; 6] {
    let mut out = [None; 6];
    for r in [g.lower.as_ref(), g.upper.as_ref()].into_iter().flatten() {
        for (o, s) in out.iter_mut().zip(srcs(r)) {
            if s.is_some() {
                *o = s;
            }
        }
    }
    out
}

fn group_dsts(g: &Group) -> [Option<Operand>; 2] {
    g.dst.as_ref().map(dsts).unwrap_or([None; 2])
}

/* ---- the probe's shapes (gl_test_spillprobe.inc) ------------------------------- */

const fn uint(bits: u8) -> TargetPack {
    TargetPack::Int(ShcIntRt { channels: 4, bits, signed: false })
}

/// The probe's fragment shader for `n` targets: output dword c of target k
/// at pixel (x, y) is `0x5 << 28 | c << 24 | k << 16 | y << 8 | x`.
fn probe_fs(n: usize) -> String {
    let mut s = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
    for k in 0..n {
        s += &format!("layout(location = {k}) out uvec4 o{k};\n");
    }
    s += "void main()\n{\n    uvec2 p = uvec2(gl_FragCoord.xy);\n";
    s += "    uint b = 0x50000000u | (p.y << 8) | p.x;\n";
    s += "    uvec4 q = uvec4(b, b | 0x01000000u, b | 0x02000000u, b | 0x03000000u);\n";
    for k in 0..n {
        s += &format!("    o{k} = q | uvec4({:#x}u);\n", k << 16);
    }
    s + "}\n"
}

/// What the probe reads back: dword c of target k at (x, y).
fn want(c: u32, k: u32, x: u32, y: u32) -> u32 {
    0x5000_0000 | c << 24 | k << 16 | y << 8 | x
}

struct Shape {
    what: &'static str,
    /// Bits per channel of each target, in draw-buffer order.
    bits: Vec<u8>,
}

impl Shape {
    fn targets(&self) -> Vec<TargetPack> {
        self.bits.iter().map(|&b| uint(b)).collect()
    }
    /// Output dwords of each target: four for RGBA32UI, one for RGBA8UI.
    fn dwords(&self) -> Vec<u8> {
        self.bits.iter().map(|&b| if b == 32 { 4 } else { 1 }).collect()
    }
    /// The dword the store of target k's dword d holds at (x, y).
    fn stored(&self, k: usize, d: u16, x: u32, y: u32) -> u32 {
        let k32 = k as u32;
        if self.bits[k] == 32 {
            want(u32::from(d), k32, x, y)
        } else {
            /* an RGBA8UI target keeps each component's low byte, R first */
            (0..4).map(|c| (want(c, k32, x, y) & 0xff) << (8 * c)).fold(0, |a, b| a | b)
        }
    }
}

fn shapes() -> Vec<Shape> {
    vec![
        Shape { what: "2x rgba32ui", bits: vec![32, 32] },
        Shape { what: "rgba32ui+rgba8ui", bits: vec![32, 8] },
        Shape { what: "rgba8ui+rgba32ui", bits: vec![8, 32] },
        Shape { what: "3x rgba32ui", bits: vec![32, 32, 32] },
        Shape { what: "4x rgba32ui", bits: vec![32, 32, 32, 32] },
    ]
}

/// Per spilled target in emit order, per dword: (target, dword, tile buffer).
fn spilled(s: &Shape) -> Vec<(usize, u16, u8)> {
    let l = layout(&s.dwords()).unwrap_or_else(|e| panic!("{}: {e:?}", s.what));
    let mut out = Vec::new();
    for (k, &d) in s.dwords().iter().enumerate() {
        if let Place::TileBuffer { index } = l.place[k] {
            out.extend((0..u16::from(d)).map(|c| (k, c, index)));
        }
    }
    out
}

/* ---- the pins ------------------------------------------------------------------ */

/// Every `st.tiled` of every probe shape stores the register after its
/// address pair, a register the program wrote and declares.
#[test]
fn probe_shapes_store_the_register_after_the_address_pair() {
    for s in shapes() {
        let order = spilled(&s);
        assert!(!order.is_empty(), "{}: the shape spills", s.what);
        let rec = compile(&probe_fs(s.bits.len()), &s.targets());
        let gs = groups(&rec.image);
        let mut n = 0;
        for (i, g) in gs.iter().enumerate() {
            if names(g) != ["st.tiled"] {
                continue;
            }
            n += 1;
            let src = group_srcs(g);
            let (data, addr) = (src[0].expect("data in s0"), src[3].expect("address in s3"));
            assert_eq!(addr.bank, TEMP, "{}: store {n}: the address pair is in temporaries", s.what);
            assert_eq!(
                data,
                Operand { bank: addr.bank, index: addr.index + 2 },
                "{}: store {n}: the data is the register after the address pair (H6)",
                s.what
            );
            assert!(
                data.index < u32::from(rec.temps),
                "{}: store {n}: t{} is past the {} declared temporaries (another instance's register)",
                s.what,
                data.index,
                rec.temps
            );
            let put = gs[..i].iter().rev().find(|p| group_dsts(p)[0] == Some(data));
            let put = put.unwrap_or_else(|| panic!("{}: store {n}: nothing writes t{} first", s.what, data.index));
            assert_eq!(names(put), ["mbyp"], "{}: store {n}: the dword is moved there", s.what);
        }
        assert_eq!(n, order.len(), "{}: one st.tiled per spilled dword", s.what);
    }
}

/// Through the byte model, at pixels across the 64x64 target, every spilled
/// dword reaches its tile buffer at the pixel's offset with the self-naming
/// value gl_test 251 checks.
#[test]
fn probe_shapes_store_the_self_naming_dwords() {
    const PIXELS: [(u32, u32); 4] = [(0, 0), (17, 5), (40, 33), (SIZE - 1, SIZE - 1)];
    let tile_buffer = |k: u8| 0x80_3E00_0000u64 + 0x8000 * u64::from(k);
    for s in shapes() {
        let rec = compile(&probe_fs(s.bits.len()), &s.targets());
        let order = spilled(&s);
        let buffers = order.iter().map(|o| o.2).max().map_or(0, |m| m + 1);
        assert_eq!(rec.num_tile_buffers, buffers, "{}: one tile buffer per spilled target", s.what);
        for &(x, y) in &PIXELS {
            let mut inp = usc_exec::sentinel_inputs(1.0e30);
            let sh = usize::from(rec.tile_buffer_sh);
            for k in 0..buffers {
                let b = tile_buffer(k);
                inp.shared[sh + 2 * usize::from(k)] = b as u32;
                inp.shared[sh + 2 * usize::from(k) + 1] = (b >> 32) as u32;
            }
            /* gl_FragCoord.y unflipped: y * 1.0 + 0.0 */
            assert!(rec.fragcoord_ytf_off1 > 0, "{}: the shader reads gl_FragCoord.y", s.what);
            let ytf = usize::from(rec.fragcoord_ytf_off1 - 1);
            inp.shared[ytf] = 1.0f32.to_bits();
            inp.shared[ytf + 1] = 0.0f32.to_bits();
            let (xp, yp) = ((x as f32 + 0.5).to_bits(), (y as f32 + 0.5).to_bits());
            inp.frag_xy = [xp, xp, yp, yp];
            inp.samples = 1;
            inp.savmsk = 1;
            let comp = usc_exec::tiled_st_comp_of(y * SIZE + x, REGS);
            usc_exec::set_tile_store(usc_exec::TileStore { comp, icm: 0 });
            usc_exec::take_tile_stores();
            let r = usc_exec::run_binary(&rec.image, &inp, true);
            usc_exec::set_tile_store(usc_exec::TILE_STORE_DEFAULT);
            r.unwrap_or_else(|e| panic!("{}: ({x}, {y}): {e}", s.what));
            let got: Vec<(u64, u32)> = usc_exec::take_tile_stores().iter().map(|t| (t.0, t.1)).collect();
            let want: Vec<(u64, u32)> = order
                .iter()
                .map(|&(k, d, tb)| (tile_buffer(tb) + u64::from(comp[usize::from(d)]), s.stored(k, d, x, y)))
                .collect();
            assert_eq!(got, want, "{}: ({x}, {y})", s.what);
        }
    }
}
