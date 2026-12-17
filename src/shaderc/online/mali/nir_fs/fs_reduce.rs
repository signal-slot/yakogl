// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lanes of a fragment vector `!=` that Mesa's reduction decides
//! without a compare: a float `!=` lane of two constants, which
//! [`super::fne_mixed`] leaves (the walk's `Fne` arm, [`instr_builtin`]).

use super::*;

/// One lane of `x != y` that [`super::fne_mixed::fne_mixed`] did not take;
/// `None` when the operands are no form measured here.
///
/// GLSL's `a != b` of two vectors is one `bany_fnequalN`, which
/// `nir_lower_alu_width`'s `lower_reduction` (nir_lower_alu_width.c)
/// scalarises into one `fneu` per lane and an `ior` chain. A lane of two
/// constants (dEQP's random shaders build vectors of constants and
/// varyings: `vec4(a, -4, n, o) != vec4(0, -6, -7.75, c) - vec4(-0.5, -3,
/// f, q)`, lane y is `-4.0 != -3.0`) is then folded
/// (nir_opt_constant_folding.c), and a true lane makes the `ior` chain,
/// so the `if`, constant (the walk's `Bany` arm, [`instr_int`], folds the
/// chain through [`Fs::mask_op`]). The fold is `fneu`'s: unordered or not
/// equal, so a NaN lane is true (`!(x == y)`).
///
/// The references `tools/mali/testdata/deqp_fs_reduce_*`
/// (tests/mali_fs_reduce.rs): `cond_{fragment,combined}_{35,64}` and
/// `bs_0` are byte-equal to Mesa 26.2.1 with this lane.
pub(super) fn fne_lane(_f: &mut Fs<'_>, x: Val, y: Val, _at: usize) -> Result<Option<Val>, MaliError> {
    if let (Val::Const(_), Val::Const(_)) = (x, y) {
        let Some(Val::Const(eq)) = nir::fold_int(AluOp::Feq, x, y) else { return Err(MaliError::ConstantFold) };
        return Ok(Some(Val::Const(!eq)));
    }
    Ok(None)
}
