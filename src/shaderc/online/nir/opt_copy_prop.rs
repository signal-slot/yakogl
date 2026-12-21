// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_copy_propagate.c
// Upstream-Copyright: Copyright (C) 2014 Intel Corporation (nir_opt_copy_propagate.c,
//    nir_opt_dce.c, nir_opt_cse.c, nir_opt_constant_folding.c, nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_copy_prop`: the uses of a `mov` or `vecN` read its source
//! instead, and the copy goes when nothing reads it any more.
//!
//! Panfrost runs it in `bi_optimize_loop` (bifrost_nir.c:230, :255), the
//! late loop (:341, :368) and after `nir_lower_load_const_to_scalar`
//! (:1286); the GLSL linker in `gl_nir_opts` (docs/notes/mali-shader-nir.md
//! 5.1 L3, 5.4, 5.5).
//!
//! The walk is Mesa's: every block in program order
//! (`nir_foreach_block`), every instruction with the next one saved
//! (`nir_foreach_instr_safe`), every use of the copy with the next one
//! saved (`nir_foreach_use_including_if_safe`). An `if` condition is
//! rewritten like any use that is not an ALU source. The pass has no shape
//! it refuses.

use super::super::{Defect, MaliError};
use super::{
    metadata, op_is_vec, op_vec, AluSrc, Builder, Cursor, InstrId, Kind, NirOp, Parent, PassError, Shader, SrcId,
};

/// `nir_op_is_vec_or_mov`.
fn is_vec_or_mov(op: NirOp) -> bool {
    op == NirOp::Mov || op_is_vec(op)
}

/// Source `n` of an ALU instruction with its swizzle.
fn alu_src(sh: &Shader, alu: InstrId, n: u32) -> AluSrc {
    let s = sh.instr_src(alu, n);
    AluSrc { def: sh.src_def(s), swizzle: sh.src(s).swizzle }
}

/// `is_swizzleless_move` (nir_opt_copy_propagate.c:35-57).
fn is_swizzleless_move(sh: &Shader, copy: InstrId, op: NirOp) -> bool {
    let num_comp = sh.def(sh.instr(copy).def).comps;
    let src0 = alu_src(sh, copy, 0);
    if sh.def(src0.def).comps != num_comp {
        return false;
    }
    if op == NirOp::Mov {
        (0..num_comp).all(|i| src0.swizzle[i as usize] == i)
    } else {
        (0..num_comp as u32).all(|i| {
            let s = alu_src(sh, copy, i);
            s.swizzle[0] == i as u8 && s.def == src0.def
        })
    }
}

/// `merge_vec_and_mov` (:59-74): a new `vecN` after the `mov`, of the
/// `vec`'s sources the `mov` reads, takes the `mov`'s uses.
fn merge_vec_and_mov(sh: &mut Shader, mov: InstrId, vec: InstrId) -> Result<(), PassError> {
    let num_comp = sh.def(sh.instr(mov).def).comps;
    let swz = sh.src(sh.instr_src(mov, 0)).swizzle;
    let mut srcs = [AluSrc::from(sh.instr(mov).def); 16];
    for i in 0..num_comp as usize {
        srcs[i] = alu_src(sh, vec, swz[i] as u32);
    }
    /* Every valid component count has a vecN (nir_op_vec, nir.c:3231-3246). */
    let op = op_vec(num_comp as u32).ok_or(PassError::Mali(MaliError::Defect(Defect::IrIndex)))?;
    let mut b = Builder::at(sh, Cursor::AfterInstr(mov));
    let new = b.alu(op, &srcs[..num_comp as usize])?;
    let old = sh.instr(mov).def;
    sh.def_rewrite_uses(old, new);
    Ok(())
}

/// `copy_propagate_alu` (:76-130): the ALU source `use_of_copy` of `user`
/// reads through the copy.
fn copy_propagate_alu(
    sh: &mut Shader,
    use_of_copy: SrcId,
    user: InstrId,
    copy: InstrId,
    op: NirOp,
) -> Result<bool, PassError> {
    let src_idx = sh.instr_srcs(user).position(|s| s == use_of_copy).unwrap_or(0) as u32;
    let num_use_components = sh.ssa_alu_instr_src_components(user, src_idx) as usize;
    let mut swizzle = sh.src(use_of_copy).swizzle;
    let new_use_src;
    if op == NirOp::Mov {
        let c = alu_src(sh, copy, 0);
        new_use_src = c.def;
        /* Propagate the mov swizzle to the use. */
        for s in swizzle.iter_mut().take(num_use_components) {
            *s = c.swizzle[*s as usize];
        }
    } else {
        /* "copy" is vecN. */
        new_use_src = alu_src(sh, copy, swizzle[0] as u32).def;
        for i in 1..num_use_components {
            if alu_src(sh, copy, swizzle[i] as u32).def != new_use_src {
                let Kind::Alu { op: user_op, .. } = sh.instr(user).kind else { return Ok(false) };
                if user_op == NirOp::Mov {
                    /* A vecN of different defs read by a mov: they merge into
                     * a new vecN. */
                    merge_vec_and_mov(sh, user, copy)?;
                    return Ok(true);
                }
                /* Two lanes from different defs: no propagation. */
                return Ok(false);
            }
        }
        for s in swizzle.iter_mut().take(num_use_components) {
            *s = alu_src(sh, copy, *s as u32).swizzle[0];
        }
    }
    sh.src_mut(use_of_copy).swizzle = swizzle;
    sh.src_rewrite(use_of_copy, new_use_src);
    Ok(true)
}

/// `copy_propagate` (:132-141): a use that is not an ALU source.
fn copy_propagate(sh: &mut Shader, use_of_copy: SrcId, copy: InstrId, op: NirOp) -> bool {
    if !is_swizzleless_move(sh, copy, op) {
        return false;
    }
    let d = sh.src_def(sh.instr_src(copy, 0));
    sh.src_rewrite(use_of_copy, d);
    true
}

/// `copy_prop_instr` (:143-167).
fn copy_prop_instr(sh: &mut Shader, copy: InstrId) -> Result<bool, PassError> {
    let Kind::Alu { op, .. } = sh.instr(copy).kind else { return Ok(false) };
    if !is_vec_or_mov(op) {
        return Ok(false);
    }
    let def = sh.instr(copy).def;
    let mut progress = false;
    let mut s = sh.first_use(def);
    while !s.is_none() {
        let next = sh.next_use(s);
        progress |= match sh.src_parent(s) {
            Parent::Instr(user) if matches!(sh.instr(user).kind, Kind::Alu { .. }) => {
                copy_propagate_alu(sh, s, user, copy, op)?
            }
            _ => copy_propagate(sh, s, copy, op),
        };
        s = next;
    }
    if progress && sh.def_is_unused(def) {
        sh.instr_remove(copy);
    }
    Ok(progress)
}

/// `nir_opt_copy_prop` (:168-194): true when a use was rewritten.
pub fn opt_copy_prop(sh: &mut Shader) -> Result<bool, PassError> {
    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            let next = sh.instr_next(i);
            progress |= copy_prop_instr(sh, i)?;
            i = next;
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    use super::super::Stage;
    use super::opt_copy_prop;

    /// A `vec4` of one def's four lanes in order is a move: the store reads
    /// the def. alu_flatlast (fragment), the 9th nir_opt_copy_prop of the
    /// stream.
    #[test]
    fn a_swizzleless_vec_is_a_move() {
        check(Stage::Fragment, FLATLAST_BEFORE, Some(FLATLAST_AFTER), &mut opt_copy_prop);
    }

    /// A `vec4` read by a `mov` whose lanes come from two defs: a new `vec4`
    /// after the `mov` takes the `mov`'s uses (`merge_vec_and_mov`), the old
    /// ones stay. chain_min_mulone (fragment), the 4th nir_opt_copy_prop.
    #[test]
    fn a_mov_of_a_mixed_vec_merges_into_a_new_vec() {
        check(Stage::Fragment, MULONE_BEFORE, Some(MULONE_AFTER), &mut opt_copy_prop);
    }

    /// A `mov` of one lane of a `vec4`, and an ALU use of the `mov`: the
    /// swizzles compose and both copies go.
    /// deqp_audit_v1_uniform_initial_float_vs (fragment), the 7th
    /// nir_opt_copy_prop.
    #[test]
    fn swizzles_compose_through_a_vec_and_a_mov() {
        check(Stage::Fragment, FLOAT_INITIAL_BEFORE, Some(FLOAT_INITIAL_AFTER), &mut opt_copy_prop);
    }

    /// The copies after an `if` (every block is walked).
    /// deqp_ctrlflow_vs_varying_one_side (vertex), the 3rd
    /// nir_opt_copy_prop.
    #[test]
    fn copies_after_an_if() {
        check(Stage::Vertex, ONE_SIDE_BEFORE, Some(ONE_SIDE_AFTER), &mut opt_copy_prop);
    }

    /// A `vec4` of two defs read by a store is no copy: no progress, as Mesa
    /// printed no NIR after the 2nd nir_opt_copy_prop of chain_min_mulone
    /// (fragment).
    #[test]
    fn a_mixed_vec_read_by_a_store_stays() {
        check(Stage::Fragment, MULONE_SAME, None, &mut opt_copy_prop);
    }

    const FLATLAST_BEFORE: &str = r"decl_var shader_in INTERP_MODE_FLAT none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 fragColor (FRAG_RESULT_DATA0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec4)
    32x4  %1 = @load_deref (%0) (access=none)
    32x4  %2 = vec4 %1.x, %1.y, %1.z, %1.w
    32    %3 = deref_var &fragColor (shader_out mediump vec4)
               @store_deref (%3, %2) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";

    const FLATLAST_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec4)
    32x4  %1 = @load_deref (%0) (access=none)
    32    %2 = deref_var &fragColor (shader_out mediump vec4)
               @store_deref (%2, %1) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";

    const MULONE_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp float u_x (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x3  %0 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32    %1 = deref_var &u_x (uniform highp float)
    32    %2 = @load_deref (%1) (access=none)
    32x4  %3 = vec4 %2, %0 (0x0, 0x0, 0x3f800000).x, %0 (0x0, 0x0, 0x3f800000).y, %0 (0x0, 0x0, 0x3f800000).z
    32x4  %4 = mov %3
    32    %5 = load_const (0x00000000)
               @store_output (%4, %5 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
               // succs: b1
    block b1:
}
";

    const MULONE_AFTER: &str = r"impl main {
    block b0:  // preds:
    32x3  %0 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32    %1 = deref_var &u_x (uniform highp float)
    32    %2 = @load_deref (%1) (access=none)
    32x4  %3 = vec4 %2, %0 (0x0, 0x0, 0x3f800000).x, %0 (0x0, 0x0, 0x3f800000).y, %0 (0x0, 0x0, 0x3f800000).z
    32x4  %4 = mov %3
    32x4  %5 = vec4 %2, %0 (0x0, 0x0, 0x3f800000).x, %0 (0x0, 0x0, 0x3f800000).y, %0 (0x0, 0x0, 0x3f800000).z
    32    %6 = load_const (0x00000000)
               @store_output (%5, %6 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
               // succs: b1
    block b1:
}
";

    const FLOAT_INITIAL_BEFORE: &str = r"decl_var shader_in INTERP_MODE_FLAT none mediump float VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = undefined
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump float)
    32     %3 = @load_deref (%2) (access=none)
    32x4   %4 = vec4 %3, %0, %0, %0
    32     %5 = mov %4.x
    16     %6 = f2fmp %5
    16     %7 = load_const (0x3c00 = 1.000000)
    16x4   %8 = vec4 %6, %6, %6, %7 (0x3c00)
    32x4   %9 = f2f32 %8
    32    %10 = deref_var &gl_FragColor (shader_out mediump vec4)
                @store_deref (%10, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

    const FLOAT_INITIAL_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = undefined
    32    %1 = load_const (0x00000000 = 0.000000)
    32    %2 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump float)
    32    %3 = @load_deref (%2) (access=none)
    16    %4 = f2fmp %3
    16    %5 = load_const (0x3c00 = 1.000000)
    16x4  %6 = vec4 %4, %4, %4, %5 (0x3c00)
    32x4  %7 = f2f32 %6
    32    %8 = deref_var &gl_FragColor (shader_out mediump vec4)
               @store_deref (%8, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";

    const ONE_SIDE_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none bool u_false (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 dEQP_Position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &u_false (uniform bool)
    1      %1 = @load_deref (%0) (access=none)
                // succs: b1 b2
    if %1 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32     %2 = load_const (0x00000000)
    32x4   %3 = @load_input (%2 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // dEQP_Position
    32x4   %4 = mov %3
    32     %5 = load_const (0x00000000)
    32     %6 = mov %4.x
                @store_output (%6, %5 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32     %7 = mov %4.y
                @store_output (%7, %5 (0x0)) (base=0, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32     %8 = mov %4.z
                @store_output (%8, %5 (0x0)) (base=0, range=0, wrmask=x, component=2, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32     %9 = mov %4.w
                @store_output (%9, %5 (0x0)) (base=0, range=0, wrmask=x, component=3, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
                // succs: b4
    block b4:
}
";

    const ONE_SIDE_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = deref_var &u_false (uniform bool)
    1     %1 = @load_deref (%0) (access=none)
               // succs: b1 b2
    if %1 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
    32    %2 = load_const (0x00000000)
    32x4  %3 = @load_input (%2 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // dEQP_Position
    32    %4 = load_const (0x00000000)
    32    %5 = mov %3.x
               @store_output (%5, %4 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %6 = mov %3.y
               @store_output (%6, %4 (0x0)) (base=0, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %7 = mov %3.z
               @store_output (%7, %4 (0x0)) (base=0, range=0, wrmask=x, component=2, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %8 = mov %3.w
               @store_output (%8, %4 (0x0)) (base=0, range=0, wrmask=x, component=3, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
               // succs: b4
    block b4:
}
";

    const MULONE_SAME: &str = r"decl_var uniform INTERP_MODE_NONE none highp float u_x (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x3  %0 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32    %1 = load_const (0x3f800000 = 1.000000 = 1065353216)
    32    %2 = deref_var &u_x (uniform highp float)
    32    %3 = @load_deref (%2) (access=none)
    32    %4 = fcanonicalize %3
    32    %5 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %6 = vec4 %4, %0 (0x0, 0x0, 0x3f800000).x, %0 (0x0, 0x0, 0x3f800000).y, %0 (0x0, 0x0, 0x3f800000).z
               @store_deref (%5, %6) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
}
