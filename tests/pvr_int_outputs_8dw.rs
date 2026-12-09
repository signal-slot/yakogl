// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A fragment shader with two RGBA32UI outputs, eight dwords, on the host
//! PowerVR path: the VALUES of both outputs (plan #400, item pvr-modf-mrt;
//! the draw of dEQP-GLES3 `builtin_functions.common.modf` vec3/vec4, whose
//! shader executor writes `o_out0` and `o_out1` as `floatBitsToUint`).
//!
//! A BXS-4-64 pixel has four 32-bit output registers. Output 0 takes them;
//! output 1's four dwords are stored to tile buffer 0 and loaded back by
//! the end-of-tile program `eot2_tb1` (e4f6c202 made the draw;
//! tests/pvr_int_spill.rs and tests/es3_pvr_modf.rs check the program's
//! shape, tests/es3_pvr_int_mixed_gl.rs the kick). Those tests say where
//! each dword goes. This one says what it is:
//!
//! - output 0: the program up to its first tile-buffer store is run through
//!   the host byte model (tests/usc_exec), which gives the four pixel
//!   output registers;
//! - output 1: the byte model has no tile-buffer store, so the same prefix
//!   is run again followed by four pixel-output writes of the temporaries
//!   the program's four `st.tiled` store (built here with
//!   `assemble::build_pixout_write_to`): the registers then hold what the
//!   program hands to the store, dword by dword. Each store is also traced
//!   to tile buffer 0's address pair and to its dword's offset register.
//!
//! Checked with constants (the exact eight dwords, and the same with the
//! two locations declared in the other order), and with dEQP's `modf`
//! executor for vec3 and vec4 at every precision over several input sets:
//! output 0 is what a one-output program of the fraction writes, output 1
//! what a one-output program of the whole part writes, the whole part is
//! whole and the fraction is below one. The back end accepts the draw of
//! two RGBA32UI attachments with that program.
//!
//! HOST-ONLY: no GPU runs and no pixel is read back; the end-of-tile load
//! of the tile buffer is the captured program's and is not modelled.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_int_outputs_8dw
//! ```
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::backend::{GlesDraw, GlesDrawTarget, GLES_SURF_RGBA32UI};
use yakogl::pvr::backend::int_targets_drawn;
use yakogl::pvr::mrt_layout::{layout, EotProgram, Place};
use yakogl::shaderc::online::powervr::assemble::{build_pixout_write_to, tiled_st_comp};
use yakogl::shaderc::online::powervr::chain::compile_fragment_for;
use yakogl::shaderc::online::powervr::decode::{decode_group, Group};
use yakogl::shaderc::online::powervr::encode::encode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::operands::{dsts, srcs, Operand};
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::ShcShader;
use yakogl::target_key::gles_surf_target_key;

mod usc_exec;

/* `regbank` (isa_tables.rs ENUMS) */
const SPECIAL: u32 = 0;
const TEMP: u32 = 1;
const SHARED: u32 = 4;

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What the chain recorded for one fragment shader.
struct Rec {
    blend_key: u32,
    num_outputs: u8,
    num_tile_buffers: u8,
    tile_buffer_sh: u16,
    image: Vec<u8>,
}

/// One fragment shader through the chain under the key of an RGBA32UI
/// target (the key the GL core gives a draw into attachments of that one
/// layout).
fn compile(src: &str) -> Rec {
    let key = gles_surf_target_key(GLES_SURF_RGBA32UI).expect("RGBA32UI has a key");
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l =
            lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("front end: {}\n{src}", e.msg));
        let rec =
            compile_fragment_for(&l.module, &l.reflection, a, key).unwrap_or_else(|e| panic!("chain: {e:?}\n{src}"));
        assert_eq!(rec.blend_key, key, "the record keeps its key");
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        Rec {
            blend_key: rec.blend_key,
            num_outputs: rec.num_outputs,
            num_tile_buffers: rec.num_tile_buffers,
            tile_buffer_sh: rec.tile_buffer_sh,
            image: code.iter().flat_map(|w| w.to_le_bytes()).collect(),
        }
    })
    .unwrap()
}

/// The program's groups with their offsets, in order.
fn groups(image: &[u8]) -> Vec<(usize, Group)> {
    let mut off = 0usize;
    let mut out = Vec::new();
    while off < image.len() {
        let g = decode_group(image, off).expect("decodes");
        out.push((off, g));
        off += g.total;
    }
    out
}

fn names(g: &Group) -> Vec<&'static str> {
    g.instrs().filter_map(|(_, ph, r)| ops_for(r, ph).next().map(|o| o.name)).collect()
}

/// A group's sources, s0..s5.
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

/// A two-output program taken apart: the bytes before its first
/// tile-buffer store sequence (everything that computes the outputs and
/// writes the pixel output registers), the pixel output registers that
/// prefix writes, and per `st.tiled`, in order, (the temporary whose dword
/// is moved after the address pair and stored, the
/// shared register of the buffer's address pair, the dword's offset
/// register).
struct Split {
    prefix: Vec<u8>,
    regs: Vec<u32>,
    stores: Vec<(u32, u32, u32)>,
}

fn split(image: &[u8]) -> Split {
    let gs = groups(image);
    /* the store sequence opens with the sample mask's `savmsk` */
    let cut = gs.iter().position(|(_, g)| names(g) == ["savmsk"]).expect("a savmsk opens the stores");
    let regs = gs[..cut]
        .iter()
        .filter(|(_, g)| names(g) == ["mbyp"])
        .filter_map(|(_, g)| {
            let d = group_dsts(g)[0]?;
            (d.bank == SPECIAL && (32..36).contains(&d.index)).then(|| d.index - 32)
        })
        .collect();
    let mut stores = Vec::new();
    for (i, (_, g)) in gs.iter().enumerate() {
        match names(g)[..] {
            ["st.tiled"] => {}
            ["mbyp"] if i > cut => {
                /* after the cut nothing writes a pixel output register */
                let d = group_dsts(g)[0].unwrap();
                assert!(!(d.bank == SPECIAL && (32..36).contains(&d.index)), "a register write after the stores began");
                continue;
            }
            _ => continue,
        }
        assert!(i > cut, "a store before the savmsk");
        let s = group_srcs(g);
        let (data, addr) = (s[0].expect("data in s0"), s[3].expect("address in s3"));
        assert_eq!(data.bank, TEMP, "a stored dword comes from a temporary");
        /* the stored dword sits in the register after the address pair, as
         * pco lays it out and the BXS-4-64 reads it (tests/pvr_tb_spill_layout.rs) */
        assert_eq!(data, Operand { bank: addr.bank, index: addr.index + 2 }, "the data after the address pair");
        assert_eq!(names(&gs[i + 1].1), ["wdf"], "a wdf drains each store");
        /* ... moved there from the temporary the outputs' code left it in */
        let mov = gs[cut..i]
            .iter()
            .rev()
            .find(|(_, g)| group_dsts(g)[0] == Some(data))
            .expect("the move of the stored dword");
        assert_eq!(names(&mov.1), ["mbyp"], "the stored dword is moved, not computed");
        let data = group_srcs(&mov.1)[0].expect("the moved temporary");
        assert_eq!(data.bank, TEMP, "a stored dword comes from a temporary");
        let add = gs[..i]
            .iter()
            .rev()
            .find(|(_, g)| names(g) == ["add64_32"] && group_dsts(g)[0] == Some(addr))
            .expect("the address's add64_32");
        let a = group_srcs(&add.1);
        let (lo, off) = (a[0].unwrap(), a[2].unwrap());
        assert_eq!((lo.bank, off.bank), (SHARED, SPECIAL));
        stores.push((data.index, lo.index, off.index));
    }
    /* no group between the cut and the end writes a stored temporary: what
     * the prefix leaves in it is what the store hands over */
    for (_, g) in &gs[cut..] {
        for d in group_dsts(g).into_iter().flatten() {
            assert!(
                !(d.bank == TEMP && stores.iter().any(|s| s.0 == d.index)),
                "temporary {} is rewritten between the outputs' code and its store",
                d.index
            );
        }
    }
    Split { prefix: image[..gs[cut].0].to_vec(), regs, stores }
}

/// The four pixel output registers after running `image` through the byte
/// model.
fn run(image: &[u8], inp: &usc_exec::Inputs) -> [u32; 4] {
    let out = usc_exec::run_binary(image, inp, true).unwrap_or_else(|e| panic!("byte model: {e}"));
    [0u32, 1, 2, 3].map(|k| *out.get(&k).unwrap_or_else(|| panic!("register {k} not written: {out:?}")))
}

/// Output 0 (the registers the program writes) and output 1 (the
/// temporaries its four stores hand to tile buffer 0, read through four
/// register writes appended to the prefix) of a two-RGBA32UI program.
fn both_outputs(rec: &Rec, inp: &usc_exec::Inputs) -> ([u32; 4], [u32; 4]) {
    assert_eq!((rec.num_outputs, rec.num_tile_buffers), (4, 1), "r0-r3 and one tile buffer");
    let s = split(&rec.image);
    assert_eq!(s.regs, [0, 1, 2, 3], "output 0's dwords, in order");
    assert_eq!(s.stores.len(), 4, "output 1's four dwords are stored");
    for (k, &(_, pair, off)) in s.stores.iter().enumerate() {
        assert_eq!(pair, u32::from(rec.tile_buffer_sh), "dword {k}: tile buffer 0's address pair");
        assert_eq!(off, u32::from(tiled_st_comp(k as u16)), "dword {k}: its offset register");
    }
    let out0 = run(&s.prefix, inp);
    let mut probe = s.prefix.clone();
    for (k, &(temp, _, _)) in s.stores.iter().enumerate() {
        let g = build_pixout_write_to(k as u16, temp as u16, false).expect("a pixel output write");
        let at = probe.len();
        probe.resize(at + g.total, 0);
        assert_eq!(encode_group(&g, &mut probe, at).expect("encodes"), g.total);
        /* the probe reads the temporary the store reads */
        let back = decode_group(&probe, at).expect("decodes");
        assert_eq!(group_srcs(&back)[0], Some(Operand { bank: TEMP, index: temp }));
        assert_eq!(group_dsts(&back)[0], Some(Operand { bank: SPECIAL, index: 32 + k as u32 }));
    }
    (out0, run(&probe, inp))
}

/// A one-output program's four registers.
fn one_output(src: &str, inp: &usc_exec::Inputs) -> [u32; 4] {
    let rec = compile(src);
    assert_eq!((rec.num_outputs, rec.num_tile_buffers), (4, 0), "one RGBA32UI: registers only");
    run(&rec.image, inp)
}

const A: [u32; 4] = [0x1111_1111, 0x2222_2222, 0x3333_3333, 0x4444_4444];
const B: [u32; 4] = [0x5555_5555, 0x6666_6666, 0x7777_7777, 0x8888_8888];

fn uvec4(v: [u32; 4]) -> String {
    format!("uvec4({:#x}u, {:#x}u, {:#x}u, {:#x}u)", v[0], v[1], v[2], v[3])
}

/// Two constant outputs: the eight dwords are exactly the shader's, output
/// 0 in the registers and output 1 in the tile-buffer stores, whichever
/// order the locations are declared and assigned in.
#[test]
fn two_constant_rgba32ui_outputs_keep_all_eight_dwords() {
    let inp = usc_exec::sentinel_inputs(1.0e30);
    let in_order = format!(
        "#version 300 es\nprecision highp float;\nprecision highp int;\n\
         layout(location = 0) out highp uvec4 o0;\nlayout(location = 1) out highp uvec4 o1;\n\
         void main() {{\n  o0 = {};\n  o1 = {};\n}}\n",
        uvec4(A),
        uvec4(B)
    );
    assert_eq!(both_outputs(&compile(&in_order), &inp), (A, B), "locations in order");
    let reversed = format!(
        "#version 300 es\nprecision highp float;\nprecision highp int;\n\
         layout(location = 1) out highp uvec4 second;\nlayout(location = 0) out highp uvec4 first;\n\
         void main() {{\n  second = {};\n  first = {};\n}}\n",
        uvec4(B),
        uvec4(A)
    );
    assert_eq!(both_outputs(&compile(&reversed), &inp), (A, B), "location 1 declared and assigned first");
    /* and the other way round, so neither output is a fixed pattern */
    let swapped = in_order.replace("o0 = ", "o1 = ").replacen("o1 = ", "o0 = ", 2).replacen("o0 = ", "o1 = ", 1);
    assert!(swapped.contains(&format!("o1 = {}", uvec4(A))) && swapped.contains(&format!("o0 = {}", uvec4(B))));
    assert_eq!(both_outputs(&compile(&swapped), &inp), (B, A), "values swapped");
}

/// dEQP's fragment executor for `modf` of `ty` at `prec` (VK-GL-CTS
/// `glsShaderExecUtil.cpp`, Apache-2.0, Copyright (c) 2014 The Android Open
/// Source Project): `body` computes `out0` and `out1`, written as their
/// bits to the integer outputs `outputs` names.
fn executor(ty: &str, prec: &str, body: &str, outputs: &[&str]) -> String {
    let uty = if ty == "vec3" { "uvec3" } else { "uvec4" };
    let mut s = format!("#version 300 es\nin {prec} {ty} vtx_out_in0;\n");
    for (i, _) in outputs.iter().enumerate() {
        s += &format!("layout(location = {i}) out highp {uty} o_out{i};\n");
    }
    s += &format!("void main (void)\n{{\n\t{prec} {ty} in0 = vtx_out_in0;\n\t{prec} {ty} out0;\n\t{prec} {ty} out1;\n");
    s += &format!("\t{body}\n");
    for (i, v) in outputs.iter().enumerate() {
        s += &format!("\to_out{i} = floatBitsToUint({v});\n");
    }
    s + "}\n"
}

/// `common.modf.vec3_*_fragment` and `vec4_*_fragment`: output 0 holds the
/// fraction and output 1 the whole part, each what a one-output program of
/// that expression writes for the same inputs.
#[test]
fn modf_executor_writes_the_fraction_and_stores_the_whole_part() {
    let modf = "out0 = modf(in0, out1);";
    for prec in ["lowp", "mediump", "highp"] {
        for (ty, n) in [("vec3", 3usize), ("vec4", 4)] {
            let two = compile(&executor(ty, prec, modf, &["out0", "out1"]));
            let frac_src = executor(ty, prec, modf, &["out0"]);
            let whole_src = executor(ty, prec, modf, &["out1"]);
            let mut differed = false;
            for seed in 1..=8u32 {
                let name = format!("{ty} {prec} seed {seed}");
                let inp = usc_exec::Inputs::new(seed);
                let (out0, out1) = both_outputs(&two, &inp);
                let (frac, whole) = (one_output(&frac_src, &inp), one_output(&whole_src, &inp));
                assert_eq!(out0[..n], frac[..n], "{name}: output 0 is the fraction");
                assert_eq!(out1[..n], whole[..n], "{name}: output 1 is the whole part");
                for k in 0..n {
                    let (f, w) = (f32::from_bits(out0[k]), f32::from_bits(out1[k]));
                    assert!(w.is_finite() && w.fract() == 0.0, "{name}: whole part {w} of channel {k}");
                    assert!(f.abs() < 1.0, "{name}: fraction {f} of channel {k}");
                    assert!(f == 0.0 || w == 0.0 || f.is_sign_negative() == w.is_sign_negative(), "{name}: signs");
                }
                differed |= out0[..n] != out1[..n];
            }
            assert!(differed, "{ty} {prec}: the two outputs never differed, the check says nothing");
        }
    }
}

/// The back end draws two RGBA32UI attachments with that program (and the
/// layout's end-of-tile program is the two-target one that loads tile
/// buffer 0 back), not without a program.
#[test]
fn two_rgba32ui_attachments_are_drawn_with_the_program() {
    let l = layout(&[4, 4]).expect("two RGBA32UI have a layout");
    assert_eq!(l.place[..2], [Place::Register { first: 0 }, Place::TileBuffer { index: 0 }]);
    assert_eq!((l.output_regs, l.tile_buffers, l.program), (4, 1, EotProgram::Eot2Tb1));
    let rec = compile(&executor("vec4", "highp", "out0 = modf(in0, out1);", &["out0", "out1"]));
    let fs = ShcShader {
        blend_key: rec.blend_key,
        num_outputs: rec.num_outputs,
        num_tile_buffers: rec.num_tile_buffers,
        tile_buffer_sh: rec.tile_buffer_sh,
        ..ShcShader::ZERO
    };
    let mut d = GlesDraw::ZERO;
    d.target_gpu = 0x1000;
    d.target_format = GLES_SURF_RGBA32UI;
    d.num_targets = 2;
    for (i, t) in d.targets[..2].iter_mut().enumerate() {
        *t = GlesDrawTarget { gpu: 0x1000 * (i as u64 + 1), w: 64, h: 64, format: GLES_SURF_RGBA32UI, out_shift: 0 };
    }
    d.index_count = 3;
    d.color_write = true;
    d.color_mask = 0xf;
    d.fs = &fs;
    assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()));
    assert!(int_targets_drawn(&d, None).is_err(), "no program, no draw");
}
