// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The core's use lists against the order Mesa's code gives, and the
//! printer against a NIR Mesa printed.
//!
//! Each use-list case says which lines of Mesa 26.2.1 decide the expected
//! order. A use is named `instr.n` (source `n` of the instruction built as
//! `instr`).

extern crate std;
use std::string::String;
use std::vec;
use std::vec::Vec;

use super::print;
use super::*;
use crate::shaderc::online::arena::Arena;

/// The uses of `d`, `if` uses included, as (user instruction, source
/// number) in list order.
fn uses(sh: &Shader, d: DefId) -> Vec<(InstrId, u32)> {
    sh.foreach_use_including_if(d)
        .map(|s| {
            let Parent::Instr(i) = sh.src_parent(s) else { panic!("an if use") };
            let n = sh.instr_srcs(i).position(|x| x == s).unwrap() as u32;
            (i, n)
        })
        .collect()
}

fn order(sh: &Shader, b: BlockId) -> Vec<InstrId> {
    sh.block_instrs(b).collect()
}

/// a, b: constants; x = fadd a, b; y = fmul a, a; z = ffma b, a, x.
struct Case {
    a: DefId,
    b: DefId,
    x: DefId,
    y: DefId,
    z: DefId,
}

fn build(sh: &mut Shader) -> Case {
    let at = sh.after_impl();
    let mut bld = Builder::at(sh, at);
    let a = bld.imm_f32(1.0).unwrap();
    let b = bld.imm_f32(2.0).unwrap();
    let x = bld.alu(NirOp::Fadd, &[a.into(), b.into()]).unwrap();
    let y = bld.alu(NirOp::Fmul, &[a.into(), a.into()]).unwrap();
    let z = bld.alu(NirOp::Ffma, &[b.into(), a.into(), x.into()]).unwrap();
    Case { a, b, x, y, z }
}

/// Insertion appends each source at the tail of its def's list, in source
/// order, whatever the position in the block: `add_defs_uses`
/// (nir.c:1258-1262) walks `nir_foreach_src` (ALU sources in order,
/// nir_inline_helpers.h:56-60) and `add_use_cb` (nir.c:1231-1238) does
/// `list_addtail`. The def is numbered then (`ssa_alloc++`,
/// nir.c:1241-1256), so a def inserted early in the block gets the next
/// index, not one by position.
#[test]
fn insert_appends_uses_in_source_order() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = build(&mut sh);
    let (xi, yi, zi) = (sh.def_instr(c.x), sh.def_instr(c.y), sh.def_instr(c.z));
    assert_eq!(uses(&sh, c.a), [(xi, 0), (yi, 0), (yi, 1), (zi, 1)]);
    assert_eq!(uses(&sh, c.b), [(xi, 1), (zi, 0)]);
    assert_eq!(uses(&sh, c.x), [(zi, 2)]);
    assert!(sh.def_is_unused(c.z));
    assert_eq!([c.a, c.b, c.x, c.y, c.z].map(|d| sh.def(d).index), [0, 1, 2, 3, 4]);

    /* w = fneg a, inserted before y: its use goes to a's tail. */
    let mut bld = Builder::at(&mut sh, Cursor::BeforeInstr(yi));
    let w = bld.alu(NirOp::Fneg, &[c.a.into()]).unwrap();
    let wi = sh.def_instr(w);
    assert_eq!(uses(&sh, c.a), [(xi, 0), (yi, 0), (yi, 1), (zi, 1), (wi, 0)]);
    assert_eq!(sh.def(w).index, 5);
    let start = sh.start_block();
    let (ai, bi) = (sh.def_instr(c.a), sh.def_instr(c.b));
    assert_eq!(order(&sh, start), [ai, bi, xi, wi, yi, zi]);
    assert_eq!(sh.imp.ssa_alloc, 6);
}

/// `nir_src_rewrite` (nir.h:4873-4880): `list_del`, then `list_addtail` on
/// the new def. The source leaves its place in the old list and joins the
/// new list's tail.
#[test]
fn src_rewrite_moves_the_use_to_the_new_tail() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = build(&mut sh);
    let (xi, yi, zi) = (sh.def_instr(c.x), sh.def_instr(c.y), sh.def_instr(c.z));
    sh.src_rewrite(sh.instr_src(yi, 0), c.b);
    assert_eq!(uses(&sh, c.a), [(xi, 0), (yi, 1), (zi, 1)]);
    assert_eq!(uses(&sh, c.b), [(xi, 1), (zi, 0), (yi, 0)]);
    /* Back to a: the tail again, not its old place. */
    sh.src_rewrite(sh.instr_src(yi, 0), c.a);
    assert_eq!(uses(&sh, c.a), [(xi, 0), (yi, 1), (zi, 1), (yi, 0)]);
    assert_eq!(uses(&sh, c.b), [(xi, 1), (zi, 0)]);
}

/// `nir_def_rewrite_uses` (nir.c:1739-1745): `nir_foreach_use_including_if_safe`
/// over the old list, `nir_src_rewrite` on each, so the old uses follow the
/// new def's own uses in their old order and the old def is unused
/// (`nir_def_is_unused`, nir.h:4966).
#[test]
fn rewrite_all_keeps_the_old_order_after_the_new_uses() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = build(&mut sh);
    let (xi, yi, zi) = (sh.def_instr(c.x), sh.def_instr(c.y), sh.def_instr(c.z));
    let at = sh.after_impl();
    let mut bld = Builder::at(&mut sh, at);
    let n = bld.imm_f32(3.0).unwrap();
    let v = bld.alu(NirOp::Fabs, &[n.into()]).unwrap();
    let vi = sh.def_instr(v);
    sh.def_rewrite_uses(c.a, n);
    assert!(sh.def_is_unused(c.a));
    assert_eq!(uses(&sh, n), [(vi, 0), (xi, 0), (yi, 0), (yi, 1), (zi, 1)]);
    assert_eq!(uses(&sh, c.b), [(xi, 1), (zi, 0)]);
}

/// `nir_def_rewrite_uses_after` (nir.h:4936-4939) rewrites the uses not
/// between the old def's instruction and the new def's
/// (`is_instr_between`, nir.c:1770-1789, searched backwards from
/// `after_me`); the skipped ones keep their place, the others go to the
/// new tail in the old list's order (nir.c:1802-1823).
#[test]
fn rewrite_after_skips_the_uses_up_to_the_new_def() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = build(&mut sh);
    let (xi, yi, zi) = (sh.def_instr(c.x), sh.def_instr(c.y), sh.def_instr(c.z));
    /* p = fneg a, then t = fadd a, p, both right after x: a's list is
     * x.0 y.0 y.1 z.1 p.0 t.0. */
    let mut bld = Builder::at(&mut sh, Cursor::AfterInstr(xi));
    let p = bld.alu(NirOp::Fneg, &[c.a.into()]).unwrap();
    let t = bld.alu(NirOp::Fadd, &[c.a.into(), p.into()]).unwrap();
    let (pi, ti) = (sh.def_instr(p), sh.def_instr(t));
    assert_eq!(uses(&sh, c.a), [(xi, 0), (yi, 0), (yi, 1), (zi, 1), (pi, 0), (ti, 0)]);
    /* x, p and t are between a and t (x.0, p.0, t.0 stay on a); y and z
     * come after t. */
    sh.def_rewrite_uses_after(c.a, t);
    assert_eq!(uses(&sh, c.a), [(xi, 0), (pi, 0), (ti, 0)]);
    assert_eq!(uses(&sh, t), [(yi, 0), (yi, 1), (zi, 1)]);
}

/// `nir_instr_remove` (nir.c:1363-1376): `remove_defs_uses` unlinks each
/// source; the others keep their order and the def its index. Inserting
/// it again (`nir_instr_move`, nir.c:1312-1342: remove, then insert) puts
/// its sources at the tails; the index stays because `add_ssa_def_cb`
/// numbers only an unnumbered def (nir.c:1245).
#[test]
fn remove_unlinks_and_move_appends_again() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = build(&mut sh);
    let (ai, bi, xi, yi, zi) =
        (sh.def_instr(c.a), sh.def_instr(c.b), sh.def_instr(c.x), sh.def_instr(c.y), sh.def_instr(c.z));
    sh.instr_remove(yi);
    assert_eq!(uses(&sh, c.a), [(xi, 0), (zi, 1)]);
    let start = sh.start_block();
    assert_eq!(order(&sh, start), [ai, bi, xi, zi]);
    sh.instr_insert(Cursor::AfterInstr(bi), yi).unwrap();
    assert_eq!(uses(&sh, c.a), [(xi, 0), (zi, 1), (yi, 0), (yi, 1)]);
    assert_eq!(order(&sh, start), [ai, bi, yi, xi, zi]);
    assert_eq!(sh.def(c.y).index, 3);
    assert_eq!(sh.imp.ssa_alloc, 5);

    /* Moving x to the end: its sources leave and rejoin at the tails. */
    assert!(sh.instr_move(Cursor::AfterBlock(start), xi).unwrap());
    assert_eq!(uses(&sh, c.a), [(zi, 1), (yi, 0), (yi, 1), (xi, 0)]);
    assert_eq!(uses(&sh, c.b), [(zi, 0), (xi, 1)]);
    assert_eq!(order(&sh, start), [ai, bi, yi, zi, xi]);
    /* A move to where it already is changes nothing. */
    assert!(!sh.instr_move(Cursor::AfterBlock(start), xi).unwrap());
    assert_eq!(uses(&sh, c.a), [(zi, 1), (yi, 0), (yi, 1), (xi, 0)]);
}

/// A phi's sources are linked when it is inserted, in list order
/// (`nir_phi_instr_add_src` only appends to the phi's list, nir.c:1052;
/// `nir_foreach_src` walks it, nir_inline_helpers.h:105-111); a source
/// added to a phi already in a block is linked at once, as Mesa's callers
/// do (nir_control_flow.c:222-223).
#[test]
fn phi_sources_link_in_list_order() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = build(&mut sh);
    let start = sh.start_block();
    let phi = sh.phi_create(1, 32).unwrap();
    sh.phi_add_src(phi, start, c.b).unwrap();
    sh.phi_add_src(phi, start, c.a).unwrap();
    assert_eq!(uses(&sh, c.a).len(), 4);
    sh.instr_insert(Cursor::BeforeBlock(start), phi).unwrap();
    let (xi, zi) = (sh.def_instr(c.x), sh.def_instr(c.z));
    assert_eq!(uses(&sh, c.b), [(xi, 1), (zi, 0), (phi, 0)]);
    assert_eq!(*uses(&sh, c.a).last().unwrap(), (phi, 1));
    sh.phi_add_src(phi, start, c.x).unwrap();
    assert_eq!(uses(&sh, c.x), [(zi, 2), (phi, 2)]);
    assert_eq!(sh.block_first_instr(start), phi);
}

/// `foreach_use` leaves out `if` uses, which no step 1 shader has: on a
/// def with instruction uses only, both walks agree.
#[test]
fn foreach_use_is_the_instruction_uses() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = build(&mut sh);
    let all: Vec<SrcId> = sh.foreach_use_including_if(c.a).collect();
    let instr: Vec<SrcId> = sh.foreach_use(c.a).collect();
    assert_eq!(all, instr);
    assert_eq!(sh.foreach_if_use(c.a).count(), 0);
}

/// Running out of scratch is a refusal, at any point: making the shader,
/// or any instruction after.
#[test]
fn out_of_scratch_is_a_refusal() {
    let mut buf = vec![0u8; 16];
    let arena = Arena::new(&mut buf);
    assert!(matches!(Shader::new(&arena, Stage::Vertex), Err(MaliError::OutOfScratch)));

    let mut buf = vec![0u8; 4096];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let at = sh.after_impl();
    let mut bld = Builder::at(&mut sh, at);
    let mut last = bld.imm_f32(0.0).unwrap();
    let err = loop {
        match bld.alu(NirOp::Fneg, &[last.into()]) {
            Ok(d) => last = d,
            Err(e) => break e,
        }
    };
    assert_eq!(err, MaliError::OutOfScratch);
    /* What was made before stays consistent. */
    let n = sh.block_instrs(sh.start_block()).count();
    assert!(n > 1);
    assert_eq!(sh.imp.ssa_alloc as usize, n);
}

/// An opcode outside `REACHABLE` is a refusal (the note's section 3.3,
/// rule 2), and nothing is made: `fsin` is reachable, `fsin_mdg` (a
/// Midgard opcode) is not.
#[test]
fn an_unreachable_opcode_is_a_refusal() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let at = sh.after_impl();
    let mut bld = Builder::at(&mut sh, at);
    let a = bld.imm_f32(1.0).unwrap();
    assert!(NirOp::Fsin.is_reachable() && !NirOp::FsinMdg.is_reachable());
    bld.alu(NirOp::Fsin, &[a.into()]).unwrap();
    assert_eq!(bld.alu(NirOp::FsinMdg, &[a.into()]), Err(MaliError::Arithmetic));
    assert_eq!(sh.block_instrs(sh.start_block()).count(), 2);
    assert!(REACHABLE.iter().all(|op| op.is_reachable()));
}

/// The vertex shader of `fbload_fbload` at selection, as Mesa printed it
/// (tools/mali/testdata/fbload_fbload.stderr:20-57), built by hand.
fn fbload(sh: &mut Shader) {
    let a_pos = sh
        .var_create(Var {
            mode: mode::SHADER_IN,
            ty: Type::vec(BaseType::Float, 4),
            precision: 1,
            location: 15,
            location_frac: 0,
            driver_location: 0,
            name: "a_pos",
        })
        .unwrap();
    let _ = a_pos;
    sh.var_create(Var {
        mode: mode::SHADER_OUT,
        ty: Type::vec(BaseType::Float, 4),
        precision: 1,
        location: 0,
        location_frac: 0,
        driver_location: 0,
        name: "gl_Position",
    })
    .unwrap();
    let at = sh.after_impl();
    let mut b = Builder::at(sh, at);
    let x = |d: DefId, c: u8| AluSrc::swz(d, &[c]);
    let io = IoSemantics { location: 15, num_slots: 1, ..Default::default() };
    let d0 = b.imm(32, 0).unwrap();
    let d1 = b
        .intrinsic(
            NirIntrinsic::LoadInput,
            4,
            32,
            &[d0],
            &[
                Ix::Set(NirIndex::Base, 16777216),
                Ix::Set(NirIndex::Range, 1),
                Ix::Set(NirIndex::Component, 0),
                Ix::Set(NirIndex::DestType, AluType::FLOAT32.0 as i32),
                Ix::Io(io),
            ],
        )
        .unwrap();
    let d2 = b.alu_comps(NirOp::Frcp, 1, &[x(d1, 3)]).unwrap();
    let d3 = b.imm(32, 0xc7000000).unwrap();
    let d4 = b.alu(NirOp::Fmax, &[d2.into(), d3.into()]).unwrap();
    let d5 = b.imm(32, 0x47000000).unwrap();
    let d6 = b.alu(NirOp::Fmin, &[d4.into(), d5.into()]).unwrap();
    let d7 = b.alu_comps(NirOp::Fmul, 1, &[x(d1, 0), d6.into()]).unwrap();
    let d8 = b.alu_comps(NirOp::Fmul, 1, &[x(d1, 1), d6.into()]).unwrap();
    let d9 = b.alu_comps(NirOp::Fmul, 1, &[x(d1, 2), d6.into()]).unwrap();
    let d10 = b.imm(32, 1).unwrap();
    let ubo = |off: i32| {
        [
            Ix::Set(NirIndex::Access, 0),
            Ix::Set(NirIndex::AlignMul, 1073741824),
            Ix::Set(NirIndex::AlignOffset, off),
            Ix::Set(NirIndex::RangeBase, 0),
            Ix::Set(NirIndex::Range, 4),
        ]
    };
    let d11 = b.intrinsic(NirIntrinsic::LoadUbo, 3, 32, &[d10, d0], &ubo(0)).unwrap();
    let d12 = b.imm(32, 16).unwrap();
    let d13 = b.intrinsic(NirIntrinsic::LoadUbo, 3, 32, &[d10, d12], &ubo(16)).unwrap();
    let d14 = b.alu_comps(NirOp::Ffma, 1, &[d7.into(), x(d11, 0), x(d13, 0)]).unwrap();
    let d15 = b.alu_comps(NirOp::Ffma, 1, &[d8.into(), x(d11, 1), x(d13, 1)]).unwrap();
    let d16 = b.alu_comps(NirOp::Ffma, 1, &[d9.into(), x(d11, 2), x(d13, 2)]).unwrap();
    let d17 = b.intrinsic(NirIntrinsic::LoadIdvsOutputBufIndexPan, 0, 32, &[], &[]).unwrap();
    let d18 = b.imm(32, 0x3d000000).unwrap();
    let d19 = b.intrinsic(NirIntrinsic::LeaBufPan, 0, 32, &[d18, d17], &[]).unwrap();
    let d20 = b.alu(NirOp::Pack64_2x32, &[d19.into()]).unwrap();
    /* ACCESS_ISTREAM_PAN (shader_enums.h:1283). */
    let store = [
        Ix::Set(NirIndex::WriteMask, 1),
        Ix::Set(NirIndex::Access, 1 << 21),
        Ix::Set(NirIndex::AlignMul, 4),
        Ix::Set(NirIndex::AlignOffset, 0),
    ];
    let none = b.intrinsic(NirIntrinsic::StoreGlobal, 1, 0, &[d14, d20], &store).unwrap();
    assert!(none.is_none());
    for (value, offset) in [(d15, 4), (d16, 8), (d6, 12)] {
        let k = b.imm(64, offset).unwrap();
        let addr = b.alu(NirOp::Iadd, &[k.into(), d20.into()]).unwrap();
        b.intrinsic(NirIntrinsic::StoreGlobal, 1, 0, &[value, addr], &store).unwrap();
    }
}

/// The printer writes Mesa's lines byte for byte: the `impl main` block of
/// fbload_fbload.stderr (lines 20-57, which hold the instruction lines
/// 21-50), from the NIR above.
#[test]
fn the_printer_writes_fbload_as_mesa_printed_it() {
    let text = include_str!("../../../../../tools/mali/testdata/fbload_fbload.stderr");
    let start = text.find("\nimpl main {\n").unwrap();
    let end = start + text[start..].find("}\n\n").unwrap() + 3;
    let want = &text[start..end];
    let lines: Vec<&str> = text.lines().collect();
    assert!(want.contains(&lines[20..50].join("\n")));

    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    fbload(&mut sh);
    assert_eq!(sh.imp.ssa_alloc, 27);
    let mut got = String::new();
    print::function_impl(&mut sh, "main", &mut got).unwrap();
    assert_eq!(got, want);
}

/// Constants in each interpretation `print_const_from_load` gives, and
/// glibc's `%f` and `%e` (each value checked with printf(3) of glibc).
#[test]
fn constants_print_as_glibc_formats_them() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
    let at = sh.after_impl();
    let mut b = Builder::at(&mut sh, at);
    /* Untyped: hex, float, signed, decimal as each applies. */
    b.imm(32, 0xffff_ffff).unwrap();
    b.load_const(32, &[0x3f80_0000, 12]).unwrap();
    b.imm(64, 5e-7f64.to_bits()).unwrap();
    b.imm(32, 0x4b18_9680).unwrap(); /* 1e7 */
    b.imm(32, 0x7f7f_ffff).unwrap(); /* FLT_MAX */
    b.imm(16, 0x3c00).unwrap();
    b.imm(32, 0x7fc0_0000).unwrap();
    b.imm(32, 0xff80_0000).unwrap();
    b.imm(32, 0x3c00_0000).unwrap(); /* 1/128 = 0.0078125: a tie, to even */
    b.imm(32, 0x3cc0_0000).unwrap(); /* 3/128 = 0.0234375: a tie, to even */
    let mut got = String::new();
    print::function_impl(&mut sh, "main", &mut got).unwrap();
    let want = "
impl main {
    block b0:   // preds:
    32     %0 = load_const (0xffffffff = -nan = -1 = 4294967295)
    32x2   %1 = load_const (0x3f800000, 0x0000000c) = (1.000000, 0.000000) = (1065353216, 12)
    64     %2 = load_const (0x3ea0c6f7a0b5ed8d = 0.000000 = 4512825593480736141)
    32     %3 = load_const (0x4b189680 = 1.000000e+07 = 1259902592)
    32     %4 = load_const (0x7f7fffff = 3.402823e+38 = 2139095039)
    16     %5 = load_const (0x3c00 = 1.000000 = 15360)
    32     %6 = load_const (0x7fc00000 = nan = 2143289344)
    32     %7 = load_const (0xff800000 = -inf = -8388608 = 4286578688)
    32     %8 = load_const (0x3c000000 = 0.007812 = 1006632960)
    32     %9 = load_const (0x3cc00000 = 0.023438 = 1019215872)
                // succs: b1
    block b1:
}

";
    assert_eq!(got, want);
}

/// `nir_push_if` at the end of the impl and again after the `if`: the
/// block at the cursor is split (`split_block_end`), the `if` sits between
/// the halves, its condition joins the def's use list at the tail
/// (`update_if_uses`), and the blocks link as `insert_non_block` does
/// (nir_control_flow.c:399-408, :546-557, :603-627). The text is the shape
/// pan_nir_lower_vs_outputs leaves (the psiz_copy_attr pair's vertex shader
/// after that pass, NIR_DEBUG=print_vs on Mesa 26.2.1's drm-shim), cut down
/// to the tests and one load in each `if`.
#[test]
fn push_if_splits_the_block_and_links_both_sides() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let at = sh.after_impl();
    let mut b = Builder::at(&mut sh, at);
    let out = b.intrinsic(NirIntrinsic::LoadShaderOutputPan, 1, 32, &[], &[]).unwrap();
    for bit in [1u64, 2] {
        let m = b.imm(32, bit).unwrap();
        let t = b.alu(NirOp::Iand, &[out.into(), m.into()]).unwrap();
        let z = b.imm(32, 0).unwrap();
        let c = b.alu(NirOp::Ine, &[t.into(), z.into()]).unwrap();
        let nif = b.push_if(c).unwrap();
        b.intrinsic(NirIntrinsic::LoadIdvsOutputBufIndexPan, 1, 32, &[], &[]).unwrap();
        b.pop_if(nif);
        let ib = b.sh.if_blocks(nif);
        assert_eq!(b.sh.foreach_use_including_if(c).collect::<Vec<_>>().len(), 1);
        assert!(b.sh.src_is_if(b.sh.first_use(c)));
        assert_eq!(b.sh.block(ib.last_then).succ, b.sh.block(ib.last_else).succ);
    }
    let mut text = String::new();
    print::function_impl(&mut sh, "main", &mut text).unwrap();
    let want = "
impl main {
    block b0:   // preds:
    32     %0 = @load_shader_output_pan
    32     %1 = load_const (0x00000001)
    32     %2 = iand %0, %1 (0x1)
    32     %3 = load_const (0x00000000)
    1      %4 = ine %2, %3 (0x0)
                // succs: b1 b2
    if %4 {
        block b1:   // preds: b0
        32     %5 = @load_idvs_output_buf_index_pan
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32     %6 = load_const (0x00000002)
    32     %7 = iand %0, %6 (0x2)
    32     %8 = load_const (0x00000000)
    1      %9 = ine %7, %8 (0x0)
                // succs: b4 b5
    if %9 {
        block b4:   // preds: b3
        32    %10 = @load_idvs_output_buf_index_pan
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}

";
    assert_eq!(text, want);
}

/// `nir_store_var` cuts the write mask to the value's components; when
/// nothing is left, `_nir_build_store_deref` writes them all
/// (nir_builder_opcodes_h.py:139-141).
#[test]
fn store_var_masks_as_the_generated_builder() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
    let v = sh
        .var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty: Type::vec(BaseType::Float, 2),
            precision: 0,
            location: 0,
            location_frac: 0,
            driver_location: 0,
            name: "t",
        })
        .unwrap();
    let at = sh.after_impl();
    let mut b = Builder::at(&mut sh, at);
    let value = b.load_const(32, &[0, 0]).unwrap();
    super::nir_builder::store_var(&mut b, v, value, 0b1010).unwrap();
    super::nir_builder::store_var(&mut b, v, value, 0b1000).unwrap();
    let stores: Vec<i32> = sh.block_instrs(sh.start_block()).filter_map(|i| sh.index(i, NirIndex::WriteMask)).collect();
    assert_eq!(stores, [0b10, 0b11]);
}

/// `nir_index_ssa_defs` (nir.c:2205-2219) numbers the defs in block order,
/// whatever order they were inserted in, and sets `ssa_alloc` to the count.
#[test]
fn index_ssa_defs_numbers_in_program_order() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = build(&mut sh);
    let yi = sh.def_instr(c.y);
    let mut bld = Builder::at(&mut sh, Cursor::BeforeInstr(yi));
    let w = bld.alu(NirOp::Fneg, &[c.a.into()]).unwrap();
    assert_eq!(sh.def(w).index, 5);
    sh.instr_remove(sh.def_instr(c.z));
    sh.index_ssa_defs();
    assert_eq!([c.a, c.b, c.x, w, c.y].map(|d| sh.def(d).index), [0, 1, 2, 3, 4]);
    assert_eq!(sh.imp.ssa_alloc, 5);
}

/// A swizzle channel past the source's components is clamped only when it
/// reads past them (nir_builder.c:112-120 on the identity channels); one
/// the caller set inside the source is kept, as `nir_mov_alu` keeps it
/// (glsl_to_nir's `mov %9.xyxx` of a vec2).
#[test]
fn alu_create_keeps_a_swizzle_inside_the_source() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let at = sh.after_impl();
    let mut b = Builder::at(&mut sh, at);
    let v = b.load_const(32, &[0, 1]).unwrap();
    let m = b.alu_comps(NirOp::Mov, 4, &[AluSrc::swz(v, &[0, 1, 0, 0])]).unwrap();
    let n = b.alu_comps(NirOp::Mov, 4, &[v.into()]).unwrap();
    let swz = |sh: &Shader, d: DefId| sh.src(sh.instr_src(sh.def_instr(d), 0)).swizzle;
    assert_eq!(swz(&sh, m)[..4], [0, 1, 0, 0]);
    assert_eq!(swz(&sh, n)[..4], [0, 1, 1, 1]);
}
