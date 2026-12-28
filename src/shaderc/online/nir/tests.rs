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

use super::parse::printed;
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

/// `nir_shader_clone` (nir_clone.c) links each source as it inserts the
/// copy of its instruction, so the copy's use lists are in program order
/// whatever rewrites made the original's: [`Shader::clone_uses_order`].
#[test]
fn a_clone_has_its_uses_in_program_order() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = build(&mut sh);
    let (xi, yi, zi) = (sh.def_instr(c.x), sh.def_instr(c.y), sh.def_instr(c.z));
    /* y.0 leaves a's list and comes back at its tail */
    sh.src_rewrite(sh.instr_src(yi, 0), c.b);
    sh.src_rewrite(sh.instr_src(yi, 0), c.a);
    assert_eq!(uses(&sh, c.a), [(xi, 0), (yi, 1), (zi, 1), (yi, 0)]);
    sh.clone_uses_order();
    assert_eq!(uses(&sh, c.a), [(xi, 0), (yi, 0), (yi, 1), (zi, 1)]);
    assert_eq!(uses(&sh, c.b), [(xi, 1), (zi, 0)]);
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

/// `nir_instr_free_and_dce` (nir.c:1469-1501) takes a use away at a time, so
/// a def read by the instruction and by one that dies with it is removed
/// once, with the last of them.
#[test]
fn a_def_two_dying_instructions_read_is_removed_once() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let at = sh.after_impl();
    let mut bld = Builder::at(&mut sh, at);
    let a = bld.imm_f32(1.0).unwrap();
    let b = bld.imm_f32(2.0).unwrap();
    let x = bld.alu(NirOp::Fadd, &[a.into(), b.into()]).unwrap();
    let y = bld.alu(NirOp::Ffma, &[x.into(), b.into(), b.into()]).unwrap();
    let start = sh.start_block();
    let yi = sh.def_instr(y);
    sh.instr_free_and_dce(yi);
    assert_eq!(order(&sh, start), []);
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

/// A texture instruction's sources: `nir_tex_instr_remove_src`
/// (nir.c:1007-1021) unlinks the source and moves each later one down
/// (`nir_instr_move_src`, nir.c:1704-1714: out of its list, back at the
/// tail); `nir_tex_instr_add_src` (nir.c:985-1005) moves every source to
/// a new array, so all of them go to their lists' tails, then adds the
/// new one.
#[test]
fn tex_sources_move_to_the_tails_as_mesa_moves_them() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
    let c = build(&mut sh);
    let (xi, yi, zi) = (sh.def_instr(c.x), sh.def_instr(c.y), sh.def_instr(c.z));
    let srcs = [(TexSrcType::Coord, c.a), (TexSrcType::Projector, c.b), (TexSrcType::Bias, c.a)];
    let t = sh.tex_create(Tex::new(TexOp::Txb, SamplerDim::D2, AluType::FLOAT32), &srcs, 4, 32).unwrap();
    let end = sh.after_impl();
    sh.instr_insert(end, t).unwrap();
    assert_eq!(uses(&sh, c.a), [(xi, 0), (yi, 0), (yi, 1), (zi, 1), (t, 0), (t, 2)]);
    assert_eq!(sh.tex_src_index(t, TexSrcType::Bias), Some(2));

    /* the projector goes; the bias moves to place 1 and to a's tail */
    assert_eq!(sh.tex_steal_src(t, TexSrcType::Projector), Some(c.b));
    assert_eq!(uses(&sh, c.b), [(xi, 1), (zi, 0)]);
    assert_eq!(uses(&sh, c.a), [(xi, 0), (yi, 0), (yi, 1), (zi, 1), (t, 0), (t, 1)]);
    assert_eq!(sh.instr_num_srcs(t), 2);
    assert_eq!(sh.src(sh.instr_src(t, 1)).tex_src_type, TexSrcType::Bias);
    assert_eq!(sh.tex_steal_src(t, TexSrcType::Projector), None);

    /* a new lod: the coordinate and the bias move again, in order */
    sh.tex_add_src(t, TexSrcType::Lod, c.x).unwrap();
    assert_eq!(
        sh.instr_srcs(t).map(|s| sh.src(s).tex_src_type).collect::<Vec<_>>(),
        [TexSrcType::Coord, TexSrcType::Bias, TexSrcType::Lod]
    );
    assert_eq!(uses(&sh, c.a), [(xi, 0), (yi, 0), (yi, 1), (zi, 1), (t, 0), (t, 1)]);
    assert_eq!(uses(&sh, c.x), [(zi, 2), (t, 2)]);
    sh.tex_remove_src(t, 0);
    assert_eq!(uses(&sh, c.a), [(xi, 0), (yi, 0), (yi, 1), (zi, 1), (t, 0)]);
    assert_eq!(uses(&sh, c.x), [(zi, 2), (t, 1)]);

    /* clearing them all leaves none (pan_nir_lower_tex's steal_tex_srcs) */
    let mut out = [(TexSrcType::None, DefId::NONE); 4];
    assert_eq!(sh.tex_clear_srcs(t, &mut out), Ok(2));
    assert_eq!(&out[..2], &[(TexSrcType::Bias, c.a), (TexSrcType::Lod, c.x)]);
    assert_eq!(uses(&sh, c.x), [(zi, 2)]);
    assert_eq!(sh.instr_num_srcs(t), 0);
    sh.tex_add_src(t, TexSrcType::Coord, c.y).unwrap();
    assert_eq!(uses(&sh, c.y), [(t, 0)]);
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
            interpolation: 0,
            centroid: false,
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
        interpolation: 0,
        centroid: false,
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
    let text = include_str!("../../../../tools/mali/testdata/fbload_fbload.stderr");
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

/// A loop with a `break` under an `if` and a phi in its header, built as
/// `nir_push_loop`, `nir_push_if` and `nir_jump` build it: the block
/// before enters the header (`link_block_to_non_block`), the body's last
/// block goes back to it (the loop's own edge, moved by `split_block_end`
/// to the block after the `if`), and the `break` leaves the then side for
/// the block after the loop (`nir_handle_add_jump`, nir_control_flow.c:
/// 467-517), so the else side alone enters the block after the `if`. The
/// phi's sources are added last, as a pass that builds one does. The
/// text is the loop of deqp_loops_fs_cond_continue's fragment shader at
/// selection (Mesa 26.2.1 drm-shim, `BIFROST_MESA_DEBUG=shaders`), cut
/// to the counter, its test and the `break`, with `ilt` for `ige_pan`,
/// and padded as Mesa pads a print of five defs.
#[test]
fn a_loop_with_a_break_links_as_mesa() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
    let at = sh.after_impl();
    let mut b = Builder::at(&mut sh, at);
    let zero = b.imm(32, 0).unwrap();
    let one = b.imm(32, 1).unwrap();
    let lp = b.push_loop().unwrap();
    let phi = b.sh.phi_create(1, 32).unwrap();
    b.insert(phi).unwrap();
    let counter = b.sh.instr(phi).def;
    let c = b.alu(NirOp::Ilt, &[one.into(), counter.into()]).unwrap();
    let nif = b.push_if(c).unwrap();
    b.jump(JumpKind::Break).unwrap();
    b.push_else(nif);
    b.pop_if(nif);
    let next = b.alu(NirOp::Iadd, &[counter.into(), one.into()]).unwrap();
    b.pop_loop(lp);
    let latch = sh.instr(sh.def_instr(next)).block;
    let start = sh.start_block();
    sh.phi_add_src(phi, start, zero).unwrap();
    sh.phi_add_src(phi, latch, next).unwrap();
    assert_eq!(uses(&sh, counter), vec![(sh.def_instr(c), 1), (sh.def_instr(next), 0)]);
    let mut text = String::new();
    print::function_impl(&mut sh, "main", &mut text).unwrap();
    let want = "
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x00000001)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        32    %2 = phi b0: %0 (0x0), b4: %4
        1     %3 = ilt %1 (0x1), %2
                   // succs: b2 b3
        if %3 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3
        32    %4 = iadd %2, %1 (0x1)
                   // succs: b1
    }
    block b5:  // preds: b2, succs: b6
    block b6:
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
            interpolation: 0,
            centroid: false,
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

/// A variable of `mode` for the drawn cases.
pub fn var<'a>(sh: &mut Shader<'_, 'a>, mode: u32, vec: u8, precision: u8, name: &'a str) -> VarId {
    let location = if mode == mode::FUNCTION_TEMP { 0 } else { -1 };
    sh.var_create(Var {
        mode,
        ty: Type::vec(BaseType::Float, vec),
        precision,
        location,
        location_frac: 0,
        driver_location: 0,
        interpolation: 0,
        centroid: false,
        name,
    })
    .unwrap()
}

/// `store_deref` with Mesa's indices.
pub fn store(b: &mut Builder, deref: DefId, value: DefId, comps: u8, wrmask: i32) {
    let ix = [Ix::Set(NirIndex::WriteMask, wrmask), Ix::Set(NirIndex::Access, 0)];
    b.intrinsic(NirIntrinsic::StoreDeref, comps, 0, &[deref, value], &ix).unwrap();
}

/// `load_deref` with Mesa's indices.
pub fn load(b: &mut Builder, deref: DefId, comps: u8) -> DefId {
    b.intrinsic(NirIntrinsic::LoadDeref, comps, 32, &[deref], &[Ix::Set(NirIndex::Access, 0)]).unwrap()
}

/// The vertex shader `gl_Position = vec4(a_pos.xy, u_w, 1.0);` (a_pos a
/// vec3 attribute, u_w a float uniform) as Mesa 26.2.1 has it after
/// `nir_lower_var_copies` in the linker (the dump drawn with
/// `NIR_DEBUG=print_vs` on the drm-shim): the constructor `vec_ctor` and
/// the constant `const_temp` are function temporaries, written by masked
/// stores.
pub(super) fn vec_ctor(sh: &mut Shader) {
    let a_pos = var(sh, mode::SHADER_IN, 3, 1, "a_pos");
    let pos = var(sh, mode::SHADER_OUT, 4, 1, "gl_Position");
    let u_w = var(sh, mode::UNIFORM, 1, 1, "u_w");
    let vec_ctor = var(sh, mode::FUNCTION_TEMP, 4, 1, "vec_ctor");
    let const_temp = var(sh, mode::FUNCTION_TEMP, 1, 0, "const_temp");
    let at = sh.after_impl();
    let mut b = Builder::at(sh, at);
    let d0 = b.deref_var(const_temp).unwrap();
    let d1 = b.imm_f32(1.0).unwrap();
    store(&mut b, d0, d1, 1, 0x1);
    let d2 = b.deref_var(vec_ctor).unwrap();
    let d3 = b.deref_var(const_temp).unwrap();
    let d4 = load(&mut b, d3, 1);
    let d5 = b.alu_comps(NirOp::Mov, 4, &[AluSrc::swz(d4, &[0, 0, 0, 0])]).unwrap();
    store(&mut b, d2, d5, 4, 0x8);
    let d6 = b.deref_var(vec_ctor).unwrap();
    let d7 = b.deref_var(a_pos).unwrap();
    let d8 = load(&mut b, d7, 3);
    let d9 = b.alu_comps(NirOp::Mov, 2, &[AluSrc::swz(d8, &[0, 1])]).unwrap();
    let d10 = b.alu_comps(NirOp::Mov, 4, &[AluSrc::swz(d9, &[0, 1, 0, 0])]).unwrap();
    store(&mut b, d6, d10, 4, 0x3);
    let d11 = b.deref_var(vec_ctor).unwrap();
    let d12 = b.deref_var(u_w).unwrap();
    let d13 = load(&mut b, d12, 1);
    let d14 = b.alu_comps(NirOp::Mov, 4, &[AluSrc::swz(d13, &[0, 0, 0, 0])]).unwrap();
    store(&mut b, d11, d14, 4, 0x4);
    let d15 = b.deref_var(pos).unwrap();
    let d16 = b.deref_var(vec_ctor).unwrap();
    let d17 = load(&mut b, d16, 4);
    store(&mut b, d15, d17, 4, 0xf);
}

/// The printer writes the function temporaries' `decl_var` lines and the
/// derefs, loads and stores as Mesa printed [`vec_ctor`].
#[test]
fn the_printer_writes_locals_as_mesa_printed_them() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    vec_ctor(&mut sh);
    let want = "
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &vec_ctor (function_temp highp vec4)
    32     %3 = deref_var &const_temp (function_temp float)
    32     %4 = @load_deref (%3) (access=none)
    32x4   %5 = mov %4.xxxx
                @store_deref (%2, %5) (wrmask=w, access=none)
    32     %6 = deref_var &vec_ctor (function_temp highp vec4)
    32     %7 = deref_var &a_pos (shader_in highp vec3)
    32x3   %8 = @load_deref (%7) (access=none)
    32x2   %9 = mov %8.xy
    32x4  %10 = mov %9.xyxx
                @store_deref (%6, %10) (wrmask=xy, access=none)
    32    %11 = deref_var &vec_ctor (function_temp highp vec4)
    32    %12 = deref_var &u_w (uniform highp float)
    32    %13 = @load_deref (%12) (access=none)
    32x4  %14 = mov %13.xxxx
                @store_deref (%11, %14) (wrmask=z, access=none)
    32    %15 = deref_var &gl_Position (shader_out highp vec4)
    32    %16 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %17 = @load_deref (%16) (access=none)
                @store_deref (%15, %17) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
    assert_eq!(printed(&mut sh), want);
}

/// The vertex shader `gl_Position = vec4(a_pos.xy, u_w, 1.0);
/// v = vec4(u_w, a_pos.z, a_pos.y, 2.0);` after `nir_lower_var_copies` in
/// the linker (drawn as [`vec_ctor`]): two constructors, so two locals of
/// each name, which Mesa's printer names `vec_ctor#0` and `const_temp#1`.
pub(super) fn two_vec_ctors(sh: &mut Shader) {
    let a_pos = var(sh, mode::SHADER_IN, 3, 1, "a_pos");
    let pos = var(sh, mode::SHADER_OUT, 4, 1, "gl_Position");
    let v = var(sh, mode::SHADER_OUT, 4, 1, "v");
    let u_w = var(sh, mode::UNIFORM, 1, 1, "u_w");
    let ctor0 = var(sh, mode::FUNCTION_TEMP, 4, 1, "vec_ctor");
    let temp0 = var(sh, mode::FUNCTION_TEMP, 1, 0, "const_temp");
    let ctor1 = var(sh, mode::FUNCTION_TEMP, 4, 1, "vec_ctor");
    let temp1 = var(sh, mode::FUNCTION_TEMP, 1, 0, "const_temp");
    let at = sh.after_impl();
    let mut b = Builder::at(sh, at);
    let splat = |b: &mut Builder, d: DefId| b.alu_comps(NirOp::Mov, 4, &[AluSrc::swz(d, &[0, 0, 0, 0])]).unwrap();
    let d = b.deref_var(temp0).unwrap();
    let c = b.imm_f32(1.0).unwrap();
    store(&mut b, d, c, 1, 0x1);
    let d = b.deref_var(temp1).unwrap();
    let c = b.imm_f32(2.0).unwrap();
    store(&mut b, d, c, 1, 0x1);
    /* gl_Position */
    let d = b.deref_var(ctor0).unwrap();
    let t = b.deref_var(temp0).unwrap();
    let t = load(&mut b, t, 1);
    let t = splat(&mut b, t);
    store(&mut b, d, t, 4, 0x8);
    let d = b.deref_var(ctor0).unwrap();
    let a = b.deref_var(a_pos).unwrap();
    let a = load(&mut b, a, 3);
    let a = b.alu_comps(NirOp::Mov, 2, &[AluSrc::swz(a, &[0, 1])]).unwrap();
    let a = b.alu_comps(NirOp::Mov, 4, &[AluSrc::swz(a, &[0, 1, 0, 0])]).unwrap();
    store(&mut b, d, a, 4, 0x3);
    let d = b.deref_var(ctor0).unwrap();
    let u = b.deref_var(u_w).unwrap();
    let u = load(&mut b, u, 1);
    let u = splat(&mut b, u);
    store(&mut b, d, u, 4, 0x4);
    let o = b.deref_var(pos).unwrap();
    let d = b.deref_var(ctor0).unwrap();
    let l = load(&mut b, d, 4);
    store(&mut b, o, l, 4, 0xf);
    /* v */
    let d = b.deref_var(ctor1).unwrap();
    let t = b.deref_var(temp1).unwrap();
    let t = load(&mut b, t, 1);
    let t = splat(&mut b, t);
    store(&mut b, d, t, 4, 0x8);
    let d = b.deref_var(ctor1).unwrap();
    let u = b.deref_var(u_w).unwrap();
    let u = load(&mut b, u, 1);
    let u = splat(&mut b, u);
    store(&mut b, d, u, 4, 0x1);
    for (lane, mask) in [(2u8, 0x2), (1, 0x4)] {
        let d = b.deref_var(ctor1).unwrap();
        let a = b.deref_var(a_pos).unwrap();
        let a = load(&mut b, a, 3);
        let a = b.alu_comps(NirOp::Mov, 1, &[AluSrc::swz(a, &[lane])]).unwrap();
        let a = splat(&mut b, a);
        store(&mut b, d, a, 4, mask);
    }
    let o = b.deref_var(v).unwrap();
    let d = b.deref_var(ctor1).unwrap();
    let l = load(&mut b, d, 4);
    store(&mut b, o, l, 4, 0xf);
}

/// Two locals of one name print as `get_name` names them: the second
/// gets `#0`, the next such one `#1` (one counter).
#[test]
fn the_printer_names_locals_as_mesa_does() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    two_vec_ctors(&mut sh);
    let got = printed(&mut sh);
    let want_head = "
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor#0
    decl_var  INTERP_MODE_NONE none float const_temp#1
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#1 (function_temp float)
    32     %3 = load_const (0x40000000 = 2.000000)
                @store_deref (%2, %3 (2.000000)) (wrmask=x, access=none)
";
    let want_tail = "
    32    %28 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %29 = deref_var &a_pos (shader_in highp vec3)
    32x3  %30 = @load_deref (%29) (access=none)
    32    %31 = mov %30.z
    32x4  %32 = mov %31.xxxx
                @store_deref (%28, %32) (wrmask=y, access=none)
    32    %33 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %34 = deref_var &a_pos (shader_in highp vec3)
    32x3  %35 = @load_deref (%34) (access=none)
    32    %36 = mov %35.y
    32x4  %37 = mov %36.xxxx
                @store_deref (%33, %37) (wrmask=z, access=none)
    32    %38 = deref_var &v (shader_out highp vec4)
    32    %39 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32x4  %40 = @load_deref (%39) (access=none)
                @store_deref (%38, %40) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
    assert!(got.starts_with(want_head), "{got}");
    assert!(got.ends_with(want_tail), "{got}");
}

/// `exec_node_move` moves an instruction in its block's list and leaves
/// the use lists as they were (nir_opt_move.c:96-114).
#[test]
fn exec_node_move_keeps_the_use_lists() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = build(&mut sh);
    let (ai, bi, xi, yi, zi) =
        (sh.def_instr(c.a), sh.def_instr(c.b), sh.def_instr(c.x), sh.def_instr(c.y), sh.def_instr(c.z));
    let uses_a = uses(&sh, c.a);
    sh.exec_node_move(Cursor::BeforeInstr(zi), yi).unwrap();
    assert_eq!(order(&sh, sh.start_block()), [ai, bi, xi, yi, zi]);
    sh.exec_node_move(Cursor::BeforeInstr(xi), bi).unwrap();
    sh.exec_node_move(Cursor::BeforeInstr(ai), zi).unwrap();
    assert_eq!(order(&sh, sh.start_block()), [zi, ai, bi, xi, yi]);
    let b = sh.start_block();
    sh.exec_node_move(Cursor::AfterBlock(b), zi).unwrap();
    sh.exec_node_move(Cursor::AfterBlock(b), xi).unwrap();
    assert_eq!(order(&sh, sh.start_block()), [ai, bi, yi, zi, xi]);
    assert_eq!(uses(&sh, c.a), uses_a);
    assert_eq!(sh.block_last_instr(b), xi);
    assert_eq!(sh.block_first_instr(b), ai);
}

/// The vertex shader `gl_Position = vec4(a_pos.xy, u_w, 1.0);` as Mesa
/// 26.2.1 has it before `nir_opt_sink` and `nir_opt_move` in
/// `bifrost_postprocess_nir` (bifrost_nir.c:889-890; the dump drawn with
/// `NIR_DEBUG=print_vs` on the drm-shim): IO lowered, the uniform a
/// `load_ubo`, the dead derefs still there.
pub(super) fn c4_before(sh: &mut Shader) {
    let float32 = AluType::FLOAT32.0 as i32;
    let mk = |sh: &mut Shader, mode, location, name| {
        sh.var_create(Var {
            mode,
            ty: Type::vec(BaseType::Float, 4),
            precision: 1,
            location,
            location_frac: 0,
            driver_location: 0,
            interpolation: 0,
            centroid: false,
            name,
        })
        .unwrap()
    };
    /* VERT_ATTRIB_GENERIC0 and VARYING_SLOT_POS (shader_enums.h). */
    let a_pos = mk(sh, mode::SHADER_IN, 15, "a_pos");
    let pos = mk(sh, mode::SHADER_OUT, 0, "gl_Position");
    let at = sh.after_impl();
    let mut b = Builder::at(sh, at);
    let one = b.imm_f32(1.0).unwrap();
    b.deref_var(a_pos).unwrap();
    let z = b.imm(32, 0).unwrap();
    let input = b
        .intrinsic(
            NirIntrinsic::LoadInput,
            4,
            32,
            &[z],
            &[
                Ix::Set(NirIndex::Base, 16777216),
                Ix::Set(NirIndex::Range, 1),
                Ix::Set(NirIndex::Component, 0),
                Ix::Set(NirIndex::DestType, float32),
                Ix::Io(IoSemantics { location: 15, num_slots: 1, ..Default::default() }),
            ],
        )
        .unwrap();
    let z = b.imm(32, 0).unwrap();
    let ubo = b
        .intrinsic(
            NirIntrinsic::LoadUbo,
            1,
            32,
            &[z, z],
            &[
                Ix::Set(NirIndex::Access, 0),
                Ix::Set(NirIndex::AlignMul, 1073741824),
                Ix::Set(NirIndex::AlignOffset, 0),
                Ix::Set(NirIndex::RangeBase, 0),
                Ix::Set(NirIndex::Range, 4),
            ],
        )
        .unwrap();
    let v = b
        .alu_comps(NirOp::Vec4, 4, &[AluSrc::swz(input, &[0]), AluSrc::swz(input, &[1]), ubo.into(), one.into()])
        .unwrap();
    b.deref_var(pos).unwrap();
    let z = b.imm(32, 0).unwrap();
    b.intrinsic(
        NirIntrinsic::StoreOutput,
        4,
        0,
        &[v, z],
        &[
            Ix::Set(NirIndex::Base, 0),
            Ix::Set(NirIndex::Range, 1),
            Ix::Set(NirIndex::WriteMask, 0xf),
            Ix::Set(NirIndex::Component, 0),
            Ix::Set(NirIndex::SrcType, float32),
            Ix::Io(IoSemantics { location: 0, num_slots: 1, ..Default::default() }),
        ],
    )
    .unwrap();
}

/// A function temporary's `decl_var` line and the deref of a matrix's
/// column, as Mesa printed them: the lines of the vertex shader
/// `uniform mat4 u_mvp; void main() { vec4 t = u_mvp[2]; gl_Position = t; }`
/// before `nir_lower_vars_to_ssa` (drawn on the drm-shim with
/// NIR_DEBUG=print_vs: `decl_var  INTERP_MODE_NONE none highp vec4 t`, the
/// int `const_temp`, and `deref_array &(*%5)[%4] (uniform highp vec4)  //
/// &u_mvp[%4]` after the index's read), the column stored to `t` instead of
/// `gl_Position`, the defs numbered as `nir_print_shader` numbers them
/// (`index_ssa_defs`).
#[test]
fn the_printer_writes_function_temporaries_and_a_matrix_column() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let var = |mode, base, vec, cols, precision, name| Var {
        mode,
        ty: Type { base, vec, cols, unsized_array: false, array: 0 },
        precision,
        location: -1,
        location_frac: 0,
        driver_location: 0,
        interpolation: 0,
        centroid: false,
        name,
    };
    let t = sh.var_create(var(mode::FUNCTION_TEMP, BaseType::Float, 4, 1, 1, "t")).unwrap();
    let k = sh.var_create(var(mode::FUNCTION_TEMP, BaseType::Int, 1, 1, 0, "const_temp")).unwrap();
    let u = sh.var_create(var(mode::UNIFORM, BaseType::Float, 4, 4, 1, "u_mvp")).unwrap();
    let at = sh.after_impl();
    let mut b = Builder::at(&mut sh, at);
    let dt = b.deref_var(t).unwrap();
    let dk = b.deref_var(k).unwrap();
    let i = b.intrinsic(NirIntrinsic::LoadDeref, 1, 32, &[dk], &[Ix::Set(NirIndex::Access, 0)]).unwrap();
    let du = b.deref_var(u).unwrap();
    let col = b.sh.deref_array_create(du, i).unwrap();
    b.insert(col).unwrap();
    let dc = b.sh.instr(col).def;
    let v = b.intrinsic(NirIntrinsic::LoadDeref, 4, 32, &[dc], &[Ix::Set(NirIndex::Access, 0)]).unwrap();
    let wr = [Ix::Set(NirIndex::WriteMask, 0xf), Ix::Set(NirIndex::Access, 0)];
    b.intrinsic(NirIntrinsic::StoreDeref, 4, 32, &[dt, v], &wr).unwrap();
    sh.index_ssa_defs();
    let mut got = String::new();
    print::function_impl(&mut sh, "main", &mut got).unwrap();
    let want = "
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 t
    decl_var  INTERP_MODE_NONE none int const_temp
    block b0:  // preds:
    32    %0 = deref_var &t (function_temp highp vec4)
    32    %1 = deref_var &const_temp (function_temp int)
    32    %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u_mvp (uniform highp mat4)
    32    %4 = deref_array &(*%3)[%2] (uniform highp vec4)  // &u_mvp[%2]
    32x4  %5 = @load_deref (%4) (access=none)
               @store_deref (%0, %5) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}

";
    assert_eq!(got, want);
}

/// `nir_undef` (nir_builder.h:359-370) puts the `undef` at the top of the
/// impl, wherever the cursor is (`nir_builder_instr_insert_at_top`,
/// nir_builder.c:514-525); the cursor moves after it only when it was at
/// the top (`nir_cursors_equal`, so the start of an empty block is its
/// end).
#[test]
fn undef_goes_to_the_top_of_the_impl() {
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let start = sh.start_block();
    let at = sh.after_impl();
    let mut b = Builder::at(&mut sh, at);
    let x = b.imm_f32(1.0).unwrap();
    let u = b.undef(4, 32).unwrap();
    let y = b.alu(NirOp::Fadd, &[x.into(), AluSrc::swz(u, &[0])]).unwrap();
    let (xi, ui, yi) = (sh.def_instr(x), sh.def_instr(u), sh.def_instr(y));
    assert_eq!(order(&sh, start), [ui, xi, yi]);

    /* At the top, the cursor follows the new undef. */
    let top = sh.before_impl();
    let mut b = Builder::at(&mut sh, top);
    let v = b.undef(1, 32).unwrap();
    let w = b.imm_f32(2.0).unwrap();
    let (vi, wi) = (sh.def_instr(v), sh.def_instr(w));
    assert_eq!(order(&sh, start), [vi, wi, ui, xi, yi]);

    /* An empty block's start is its end: the cursor follows too. */
    let mut buf2 = vec![0u8; 1 << 16];
    let arena2 = Arena::new(&mut buf2);
    let mut sh2 = Shader::new(&arena2, Stage::Vertex).unwrap();
    let at = sh2.after_impl();
    let mut b = Builder::at(&mut sh2, at);
    let p = b.undef(1, 32).unwrap();
    let q = b.imm_f32(3.0).unwrap();
    let start2 = sh2.start_block();
    assert_eq!(order(&sh2, start2), [sh2.def_instr(p), sh2.def_instr(q)]);
}

/// An IO intrinsic's comment is the name `nir_lower_io` gave it
/// (`nir_intrinsic_instr::name`, printed first, nir_print.c:1895-1898),
/// not a variable found by location. Mesa's NIR of vsattr_matcol (vertex)
/// after its 4th nir_opt_constant_folding, cut to two loads: the second
/// column of the mat2 `m` moved to VERT_ATTRIB_GENERIC2, where `b` is
/// declared, and is still `m`.
#[test]
fn an_intrinsic_keeps_the_name_lower_io_gave_it() {
    const MATCOL: &str = r"decl_var shader_in INTERP_MODE_NONE none highp mat2 m (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 b (VERT_ATTRIB_GENERIC2.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32x2  %1 = @load_input (%0 (0x0)) (base=1, range=2, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // m
    32x4  %2 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // b
               // succs: b1
    block b1:
}
";
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = super::parse::shader(&arena, Stage::Vertex, MATCOL);
    assert_eq!(printed(&mut sh), super::parse::impl_of(MATCOL));
}
