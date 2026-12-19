// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Invariant outputs (issue #11251; docs/notes/mali-shader-nir.md section
//! 4.3, the row "invariance spread to temporaries"). Paths under `src/` of
//! Mesa 26.2.1.
//!
//! Mesa makes an invariant output's computation exact in two steps, both
//! before NIR:
//!
//! 1. `propagate_invariance` (compiler/glsl/propagate_invariance.cpp:
//!    60-131), run first and last in `do_common_optimization`
//!    (glsl_parser_extras.cpp:2597, :2612): every variable an assignment
//!    to an invariant variable reads becomes invariant, to a fixpoint. The
//!    compile runs `do_common_optimization` once (`opt_shader`, :2291);
//!    the temporaries `do_mat_op_to_vec` makes after it (:2318: its
//!    `flattening_tmp` and `mat_op_to_vec`, lower_mat_op_to_vec.cpp:96,
//!    :346-347) are never invariant, so a matrix product's terms are fast
//!    math even on the way to an invariant output.
//! 2. glsl_to_nir's `visit(ir_assignment)` (glsl_to_nir.cpp:1899-1902)
//!    sets the builder's `fp_math_ctrl` to `exact | preserve_nan |
//!    preserve_inf` when the left-hand side's variable is invariant, else
//!    to fast math; each operation adds its own bits to it and puts it
//!    back (:2145, :2614), and `nir_builder_alu_instr_finish_and_insert`
//!    keeps the bits the opcode takes (nir_builder.c:74). Nothing resets it
//!    between assignments, so an `if` condition, which is no assignment,
//!    is built with the last assignment's bits.
//!
//! An output is invariant as ast_to_hir marks it: declared so (`invariant
//! gl_Position;`, `invariant varying ...`), or a varying under `#pragma
//! STDGL invariant(all)`, which Mesa applies where it applies a
//! declaration's qualifiers (ast_to_hir.cpp:4415-4418) and so never to a
//! built-in output (`ir::Invariance`).
//!
//! The translation's output is that NIR in the deref form, each
//! assignment its instructions since the previous `store_deref` and its
//! own `store_deref` (mod.rs). [`exact`] rebuilds both steps on it: the
//! assignments' segments, the propagation over their variables, then the
//! bits on each segment's ALU instructions. A `store_deref` of a
//! `load_const` alone is `nir_lower_variable_initializers`' (mod.rs
//! `Tx::initializers`), no assignment of glsl_to_nir: it leaves the
//! builder's bits as they were. The rule passes after the translation honour the bits as Mesa's do:
//! nir_search skips a rule whose `fp_math_ctrl` exclusion meets an
//! instruction's (search.rs, nir_search.c:332-335), so an exact `fadd` of
//! an `fmul` is no `ffma` (`~fadd` in nir_opt_algebraic.py's late rules).
//!
//! Refused by name: an invariant output in a stage with a user-defined
//! function call. Mesa keeps the call to `nir_inline_functions`, so the
//! body's assignments are another function's in glsl_to_nir, whose
//! variables `propagate_invariance` reaches only through the call's
//! return value (an `ir_call`, no assignment); not built.

use super::*;
use crate::shaderc::online::ir::{Invariance, IoDecl};

/// Whether ast_to_hir makes output `d` invariant (the module's doc).
fn marked(d: &IoDecl<'_>) -> bool {
    match d.invariant {
        Invariance::No => false,
        Invariance::Declared => true,
        Invariance::Pragma => !d.name.starts_with("gl_"),
    }
}

/// Whether the stage has an output Mesa makes invariant.
pub(in super::super) fn any(m: &Module<'_>) -> bool {
    m.outputs.iter().any(marked)
}

/// The variables `do_mat_op_to_vec` makes after `propagate_invariance`.
fn after_propagation(name: &str) -> bool {
    matches!(name, "flattening_tmp" | "mat_op_to_vec")
}

/// One assignment of glsl_to_nir, or the instructions between two that
/// none holds (an `if` condition): its instructions from `first` up to
/// `end` (exclusive, `NONE` for the block's end), in one block.
#[derive(Clone, Copy)]
struct Segment {
    first: InstrId,
    end: InstrId,
    /// The left-hand side's variable; `NONE` for no assignment.
    lhs: VarId,
    /// glsl_to_nir's assignment: not an initializer's store (it sets the
    /// builder's bits).
    sets_bits: bool,
}

/// The variable at the root of deref `i`.
fn var_of(sh: &Shader<'_, '_>, mut i: InstrId) -> Result<VarId, PassError> {
    for _ in 0..16 {
        let Kind::Deref(d) = sh.instr(i).kind else {
            return Err(shape("an invariant output's access through a value that is not a deref"));
        };
        if d.deref_type == DerefType::Var {
            return Ok(d.var);
        }
        i = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
    }
    Err(shape("an invariant output's access through a deref chain too long"))
}

/// The deref source `n` of intrinsic `i`.
fn deref_src(sh: &Shader<'_, '_>, i: InstrId, n: u32) -> Result<VarId, PassError> {
    var_of(sh, sh.def_instr(sh.src_def(sh.instr_src(i, n))))
}

/// The segments of the shader in program order (`nir_foreach_block`).
fn segments<'a>(sh: &Shader<'_, 'a>, arena: &Arena<'a>) -> Result<&'a [Segment], PassError> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let mut out = AVec::new();
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut first = sh.block_first_instr(b);
        let mut read = false;
        for i in sh.block_instrs(b) {
            match sh.instr(i).kind {
                Kind::Alu { .. } => read = true,
                Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => read = true,
                Kind::Intrinsic { op: NirIntrinsic::StoreDeref | NirIntrinsic::CopyDeref, .. } => {
                    let lhs = deref_src(sh, i, 0)?;
                    let copy = matches!(sh.instr(i).kind, Kind::Intrinsic { op: NirIntrinsic::CopyDeref, .. });
                    let end = sh.instr_next(i);
                    out.push(arena, Segment { first, end, lhs, sets_bits: read || copy }).map_err(oom)?;
                    first = end;
                    read = false;
                }
                _ => {}
            }
        }
        if !first.is_none() {
            out.push(arena, Segment { first, end: InstrId::NONE, lhs: VarId::NONE, sets_bits: false }).map_err(oom)?;
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(out.into_slice())
}

/// Mesa's `exact` on the translated stage `sh` of module `m`: `outputs`
/// the output variables by declaration, `calls` whether the stage has a
/// user-defined function call (the module's doc).
pub(super) fn exact<'a>(
    sh: &mut Shader<'_, 'a>,
    m: &Module<'_>,
    outputs: &[VarId],
    calls: bool,
    arena: &Arena<'a>,
) -> Result<(), PassError> {
    if !any(m) {
        return Ok(());
    }
    if calls {
        return Err(shape("an invariant output beside a user-defined function call (Mesa's exact in the called body)"));
    }
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let inv = arena.alloc_filled(sh.num_vars() as usize, false).map_err(oom)?;
    for (d, &v) in m.outputs.iter().zip(outputs) {
        if marked(d) && !v.is_none() {
            inv[v.0 as usize] = true;
        }
    }
    let segs = segments(sh, arena)?;
    /* propagate_invariance, to its fixpoint; the later temporaries pass
     * it on, as the expression they were cut from did */
    loop {
        let mut progress = false;
        for &s in segs {
            if s.lhs.is_none() || !inv[s.lhs.0 as usize] {
                continue;
            }
            let mut i = s.first;
            while !i.is_none() && i != s.end {
                /* the variable a load or a copy reads */
                let n = match sh.instr(i).kind {
                    Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => Some(0),
                    Kind::Intrinsic { op: NirIntrinsic::CopyDeref, .. } => Some(1),
                    _ => None,
                };
                if let Some(n) = n {
                    let v = deref_src(sh, i, n)?;
                    if !inv[v.0 as usize] {
                        inv[v.0 as usize] = true;
                        progress = true;
                    }
                }
                i = sh.instr_next(i);
            }
        }
        if !progress {
            break;
        }
    }
    /* glsl_to_nir.cpp:1899-1902, the bits kept until the next assignment */
    let mut bits = fp::FAST_MATH;
    for &s in segs {
        if s.sets_bits {
            let x = s.lhs.0 as usize;
            bits = if inv[x] && !after_propagation(sh.var(s.lhs).name) {
                fp::EXACT | fp::PRESERVE_NAN | fp::PRESERVE_INF
            } else {
                fp::FAST_MATH
            };
        }
        if bits == fp::FAST_MATH {
            continue;
        }
        let mut i = s.first;
        while !i.is_none() && i != s.end {
            if let Kind::Alu { op, ref mut fp_math_ctrl, .. } = sh.instr_mut(i).kind {
                *fp_math_ctrl |= bits & op.info().valid_fp_math_ctrl;
            }
            i = sh.instr_next(i);
        }
    }
    Ok(())
}
