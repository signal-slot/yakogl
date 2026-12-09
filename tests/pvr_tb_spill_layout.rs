// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-powervr,shaderc-online
//!
//! PowerVR: the tile-buffer store of the colour outputs past the pixel's
//! four output registers is laid out as Mesa's pco lays it out (plan #349
//! item pvr-tb-spill-fix; the AM62P tile-buffer spill family
//! tools/cts/am62p-gles3-families/pvr-f16-array-tilebuffer-spill.txt:
//! `fragment_out.array`, `common.modf` vec3/vec4, the precision matrix
//! cases).
//!
//! pco's `trans_store_output_fs` (Mesa 26.2.1, pco_trans_nir.c:629-724)
//! stores each spilled dword as: `add64_32` of the tile buffer's address
//! pair (shared `sh + 2k`, `sh + 2k + 1`) and the pixel's
//! `TILED_ST_COMP_c` into an address pair, a `vec {lo, hi, data}` that puts
//! the dword in the register right after that pair, and `st.tiled` of that
//! vector (data in s0, address in s3, the coverage mask in s4) followed by
//! a `wdf`. The BXS-4-64 takes the stored dword from the register after
//! the address pair: an AM62P probe at d3c73651 read back what that
//! register held (never written) in every spilled attachment while
//! yakogl's store named the dword's own temporary, and drew every 3- and
//! 4-attachment shape right once the dword was moved there.
//!
//! Pinned here, for the eot2_tb1 shape (two RGBA32UI, dEQP's modf
//! executor) and the three- and four-attachment `fragment_out.array`
//! shapes:
//!
//! - per stored dword, in Mesa's order (target by target, dword by dword,
//!   target i's dwords to the tile buffer `mrt_layout::layout` gives it):
//!   the move of the buffer's high dword, the `add64_32` of the buffer's
//!   low dword and `TILED_ST_COMP_c`, the move of the dword into the
//!   register after the address pair, `st.tiled` with s0 = s3 + 2, `wdf`;
//!   then the ending `nop`;
//! - the `st.tiled` fields pco sets (burst 1, 32-bit, DRC 0,
//!   write-through, `srcseldata` s0, `srcseladd` s3, `srcmask` s4);
//! - every temporary the program names is within the record's `temps`, so
//!   the register after the pair is one the program declares;
//! - through the host byte model (tests/usc_exec, which reads the stored
//!   dword from the register after the address pair, as the hardware does,
//!   and refuses any other `srcseldata`): each store's address and value.
//!
//! HOST-ONLY: no GPU runs. The board check of the fix (gl_test 251-255,
//! then dEQP `fragment_out.array` / `fragment_out.random` and the modf and
//! precision matrix cases) waits for an AM62P run at a newer origin/main.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_tb_spill_layout
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use yakogl::pvr::mrt_layout::{layout, Place};
use yakogl::shaderc::online::powervr::assemble::{build_st_tiled, tiled_st_comp};
use yakogl::shaderc::online::powervr::chain::{compile_fragment_targets, TargetPack};
use yakogl::shaderc::online::powervr::decode::{decode_group, Group};
use yakogl::shaderc::online::powervr::encode::encode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::operands::{dsts, srcs, Operand};
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{ShcIntRt, SHC_RT_F16X4};

mod usc_exec;

/* `regbank` (isa_tables.rs ENUMS) */
const SPECIAL: u32 = 0;
const TEMP: u32 = 1;
const SHARED: u32 = 4;

/// Output registers a pixel has (CR_USC_PIXEL_OUTPUT_CTRL width 4).
const REGS: u32 = 4;

fn op(bank: u32, index: u32) -> Operand {
    Operand { bank, index }
}

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Rec {
    temps: u16,
    num_outputs: u8,
    num_tile_buffers: u8,
    tile_buffer_sh: u16,
    image: Vec<u8>,
}

/// `src` through the chain for the per-target list `targets` (draw buffer i
/// written from location i), as the back end asks for a framebuffer's list.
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
            num_outputs: rec.num_outputs,
            num_tile_buffers: rec.num_tile_buffers,
            tile_buffer_sh: rec.tile_buffer_sh,
            image: code.iter().flat_map(|w| w.to_le_bytes()).collect(),
        }
    })
    .unwrap()
}

/* ---- decoding ------------------------------------------------------------------ */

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

/// A field of the group's one instruction.
fn field(g: &Group, name: &str) -> Option<u32> {
    g.instrs().find_map(|(_, _, r)| r.get(name))
}

/* ---- the cases ----------------------------------------------------------------- */

const RGBA16F: TargetPack = TargetPack::Class(SHC_RT_F16X4);
const fn uint(channels: u8) -> TargetPack {
    TargetPack::Int(ShcIntRt { channels, bits: 32, signed: false })
}

/// Element k of an integer case: distinct per element and component.
fn uint_elem(k: usize) -> [u32; 4] {
    let k = k as u32;
    [0x1000 * k + 1, 0xdead_0000 + k, 0x0bad_0000 | k << 4, 0xffff_fff0 - k]
}

/// Element k of a float case: four components, every one exact as a half.
fn float_elem(k: usize) -> [f32; 4] {
    let k = k as f32;
    [k + 0.5, -(k + 1.0), 0.25 * k, 2.0 + k]
}

fn half(x: f32) -> u32 {
    u32::from(usc_exec::f32_to_f16(x))
}

/// dEQP's array shape, `layout(location = 0) out highp <ty> out0[n]`,
/// element k a constant.
fn const_array(ty: &str, n: usize, elem: impl Fn(usize) -> String) -> String {
    let mut s = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
    s += &format!("layout(location = 0) out highp {ty} out0[{n}];\nvoid main() {{\n");
    for k in 0..n {
        s += &format!("  out0[{k}] = {ty}({});\n", elem(k));
    }
    s + "}\n"
}

struct Case {
    what: &'static str,
    program: &'static str,
    targets: Vec<TargetPack>,
    dwords: Vec<u8>,
    src: String,
    /// The dwords element k hands its target.
    want: fn(usize) -> Vec<u32>,
}

fn uints(n: usize, comps: usize, program: &'static str, what: &'static str) -> Case {
    let ty = if comps == 2 { "uvec2" } else { "uvec4" };
    let src =
        const_array(ty, n, |k| uint_elem(k)[..comps].iter().map(|x| format!("{x}u")).collect::<Vec<_>>().join(", "));
    Case {
        what,
        program,
        targets: vec![uint(comps as u8); n],
        dwords: vec![comps as u8; n],
        src,
        want: if comps == 2 { |k| uint_elem(k)[..2].to_vec() } else { |k| uint_elem(k).to_vec() },
    }
}

fn rgba16f(n: usize, program: &'static str, what: &'static str) -> Case {
    let src = const_array("vec4", n, |k| float_elem(k).iter().map(|x| format!("{x:?}")).collect::<Vec<_>>().join(", "));
    Case {
        what,
        program,
        targets: vec![RGBA16F; n],
        dwords: vec![2; n],
        src,
        want: |k| {
            let v = float_elem(k);
            vec![half(v[0]) | half(v[1]) << 16, half(v[2]) | half(v[3]) << 16]
        },
    }
}

/// eot2_tb1 (the smallest layout the AM62P defect shows in), and the
/// three- and four-attachment `fragment_out.array` shapes.
fn cases() -> Vec<Case> {
    vec![
        uints(2, 4, "eot2_tb1", "2 x RGBA32UI (common.modf vec4)"),
        uints(3, 4, "eot3_tb12", "array.uint.rgba32ui_highp_uvec4 (3 x RGBA32UI)"),
        uints(4, 4, "eot4_tb3", "4 x RGBA32UI (precision mat4)"),
        uints(4, 2, "eot4_tb2", "4 x RG32UI uvec2"),
        rgba16f(3, "eot3_tb", "array.float.rgba16f_highp_vec4 (3 x RGBA16F)"),
    ]
}

/// Mesa's store order for `dwords`: per spilled target in emit order, per
/// dword, (the element it comes from, the dword, the tile buffer).
fn mesa_order(what: &str, dwords: &[u8]) -> Vec<(usize, u16, u8)> {
    let l = layout(dwords).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let mut out = Vec::new();
    for (i, &d) in dwords.iter().enumerate() {
        if let Place::TileBuffer { index } = l.place[i] {
            out.extend((0..u16::from(d)).map(|c| (i, c, index)));
        }
    }
    out
}

/// One decoded store: the address pair, the data register, the shared
/// register of the buffer's low dword, the offset register.
#[derive(Debug)]
struct Store {
    addr: Operand,
    data: Operand,
    lo: Operand,
    off: Operand,
}

/// The store sequence of `rec`: everything after the first `savmsk` (the
/// mask, computed once), then per dword exactly the five groups pco's store
/// makes, then the ending `nop`.
fn stores(what: &str, rec: &Rec) -> Vec<Store> {
    let gs = groups(&rec.image);
    let cut = gs.iter().position(|g| names(g) == ["savmsk"]).unwrap_or_else(|| panic!("{what}: a savmsk"));
    /* the six mask groups: savmsk.vm, savmsk.icm, pck.cov, shr, tstz, csel */
    let first = cut + 6;
    let mask = group_dsts(&gs[first - 1])[0].expect("the mask's csel writes it");
    let body = &gs[first..];
    assert_eq!(names(body.last().unwrap()), ["nop"], "{what}: a nop ends the program");
    let body = &body[..body.len() - 1];
    assert_eq!(body.len() % 5, 0, "{what}: five groups a stored dword");
    let mut out = Vec::new();
    for (j, q) in body.chunks(5).enumerate() {
        let seq: Vec<Vec<&str>> = q.iter().map(names).collect();
        assert_eq!(seq[1], ["add64_32"], "{what}: store {j}: {seq:?}");
        assert_eq!(seq[3], ["st.tiled"], "{what}: store {j}: {seq:?}");
        assert_eq!(seq[4], ["wdf"], "{what}: store {j}: a wdf drains it");
        /* the buffer's high dword, moved to a temporary */
        let hi = group_dsts(&q[0])[0].expect("the high dword's move");
        assert_eq!(hi.bank, TEMP);
        let hi_from = group_srcs(&q[0])[0].unwrap();
        /* add64_32 {lo, hi} + TILED_ST_COMP_c into the address pair */
        let a = group_srcs(&q[1]);
        let (lo, hi_in, off) = (a[0].unwrap(), a[1].unwrap(), a[2].unwrap());
        assert_eq!(hi_in, hi, "{what}: store {j}: the moved high dword");
        assert_eq!((lo.bank, hi_from.bank, off.bank), (SHARED, SHARED, SPECIAL));
        assert_eq!(hi_from.index, lo.index + 1, "{what}: store {j}: the buffer's pair");
        let addr = group_dsts(&q[1])[0].unwrap();
        assert_eq!(group_dsts(&q[1])[1], Some(op(addr.bank, addr.index + 1)), "{what}: the pair's high dword");
        /* pco's vec {lo, hi, data}: the dword into the register after the pair */
        assert_eq!(seq[2], ["mbyp"], "{what}: store {j}: the dword is moved");
        let data = group_dsts(&q[2])[0].unwrap();
        assert_eq!(data, op(addr.bank, addr.index + 2), "{what}: store {j}: the data after the address pair");
        let from = group_srcs(&q[2])[0].unwrap();
        assert_eq!(from.bank, TEMP, "{what}: store {j}: from a temporary");
        /* st.tiled: s0 the data, s3 the address, s4 the mask */
        let s = group_srcs(&q[3]);
        assert_eq!((s[0], s[3], s[4]), (Some(data), Some(addr), Some(mask)), "{what}: store {j}");
        for (f, v) in [("srcseldata", 0), ("srcseladd", 3), ("srcmask", 4), ("burstlen", 1), ("drc", 0)] {
            assert_eq!(field(&q[3], f), Some(v), "{what}: store {j}: {f}");
        }
        assert_eq!(q[3].hdr.get("olchk"), Some(1), "{what}: store {j}: olchk");
        out.push(Store { addr, data, lo, off });
    }
    out
}

/// The highest temporary a program names, plus one.
fn temps_named(image: &[u8]) -> u32 {
    let mut n = 0;
    for g in groups(image) {
        for o in group_srcs(&g).into_iter().chain(group_dsts(&g)).flatten() {
            if o.bank == TEMP {
                n = n.max(o.index + 1);
            }
        }
    }
    n
}

/// Every spilled dword is stored as pco stores it: the five groups, the
/// buffer and offset in Mesa's order, the dword in the register after the
/// address pair, within the temporaries the program declares.
#[test]
fn each_spilled_dword_is_stored_as_pco_stores_it() {
    for c in cases() {
        let l = layout(&c.dwords).unwrap();
        assert_eq!(l.program.name(), c.program, "{}: the end-of-tile program", c.what);
        let rec = compile(&c.src, &c.targets);
        assert_eq!(u32::from(rec.num_outputs), REGS, "{}", c.what);
        let order = mesa_order(c.what, &c.dwords);
        let spilled = order.iter().map(|o| o.2).max().map_or(0, |m| m + 1);
        assert_eq!(rec.num_tile_buffers, spilled, "{}: one tile buffer per spilled target", c.what);
        let got = stores(c.what, &rec);
        assert_eq!(got.len(), order.len(), "{}: one store per spilled dword", c.what);
        for (s, &(_, comp, tb)) in got.iter().zip(&order) {
            assert_eq!(s.lo.index, u32::from(rec.tile_buffer_sh) + 2 * u32::from(tb), "{}: {s:?}", c.what);
            assert_eq!(s.off.index, u32::from(tiled_st_comp(comp)), "{}: {s:?}", c.what);
        }
        /* one address block for every store, pco's three registers */
        assert!(got.windows(2).all(|w| w[0].addr == w[1].addr && w[0].data == w[1].data), "{}", c.what);
        let named = temps_named(&rec.image);
        assert!(named <= u32::from(rec.temps), "{}: names {named} temporaries, declares {}", c.what, rec.temps);
        assert!(got[0].data.index < u32::from(rec.temps), "{}", c.what);
    }
}

/// Run through the byte model at a few pixels of the tile, every store goes
/// to its buffer at the pixel's offset of its dword, with the dword its
/// element was given, under the single sample's mask.
#[test]
fn each_store_hands_its_dword_to_its_buffer() {
    const PIXELS: [u32; 3] = [0, 17, 255];
    let tile_buffer = |k: u8| 0x80_3E00_0000u64 + 0x8000 * u64::from(k);
    for c in cases() {
        let rec = compile(&c.src, &c.targets);
        let order = mesa_order(c.what, &c.dwords);
        let spilled = rec.num_tile_buffers;
        for &p in &PIXELS {
            let mut inp = usc_exec::sentinel_inputs(1.0e30);
            let sh = usize::from(rec.tile_buffer_sh);
            for k in 0..spilled {
                let b = tile_buffer(k);
                inp.shared[sh + 2 * usize::from(k)] = b as u32;
                inp.shared[sh + 2 * usize::from(k) + 1] = (b >> 32) as u32;
            }
            inp.samples = 1;
            inp.savmsk = 1;
            let comp = usc_exec::tiled_st_comp_of(p, REGS);
            usc_exec::set_tile_store(usc_exec::TileStore { comp, icm: 0 });
            usc_exec::take_tile_stores();
            let r = usc_exec::run_binary(&rec.image, &inp, true);
            usc_exec::set_tile_store(usc_exec::TILE_STORE_DEFAULT);
            r.unwrap_or_else(|e| panic!("{}: pixel {p}: {e}", c.what));
            let got = usc_exec::take_tile_stores();
            let want: Vec<(u64, u32)> = order
                .iter()
                .map(|&(i, d, tb)| (tile_buffer(tb) + u64::from(comp[usize::from(d)]), (c.want)(i)[usize::from(d)]))
                .collect();
            assert_eq!(got.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>(), want, "{}: pixel {p}", c.what);
            assert!(got.iter().all(|s| s.2 & 1 == 1), "{}: pixel {p}: the single sample's mask", c.what);
        }
    }
}

/// The byte model refuses an `st.tiled` whose data is not the register
/// after its address pair: the hardware would store that register, so a
/// program laid out otherwise must not pass on the host.
#[test]
fn the_model_refuses_data_away_from_the_address_pair() {
    let mask = op(TEMP, 2);
    for (data, ok) in [(op(TEMP, 10), false), (op(TEMP, 4), false), (op(TEMP, 5), true)] {
        let g = build_st_tiled(data, op(TEMP, 3), mask).expect("builds");
        let mut image = vec![0u8; g.total];
        assert_eq!(encode_group(&g, &mut image, 0).expect("encodes"), g.total);
        let r = usc_exec::run_binary(&image, &usc_exec::sentinel_inputs(1.0e30), true);
        let refused = matches!(&r, Err(e) if e.contains("not the register after its address pair"));
        assert_eq!(refused, !ok, "data in t{}: {r:?}", data.index);
    }
}
