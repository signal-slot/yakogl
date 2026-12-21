// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2015 Broadcom
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_load_const_to_scalar.c
// Upstream-Copyright: Copyright (C) 2015 Broadcom (nir_lower_load_const_to_scalar.c,
//    nir_opt_undef.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_load_const_to_scalar`: a vector `load_const` becomes one
//! scalar `load_const` per component and a `vecN` of them.
//!
//! Panfrost runs it in `bifrost_postprocess_nir` (bifrost_nir.c:1089) and
//! at the start of compilation (:1282) (docs/notes/mali-shader-nir.md
//! 5.3 C21, 5.5). The walk is every block in program order, every
//! instruction with the next one saved; the new instructions go before
//! the old one, which then goes (`nir_def_replace`).
//!
//! Refused by name, before the shader changes: a constant of more than
//! four components (`nir_vec` of [`super::nir_builder::vec`] takes up to
//! four).

use super::nir_builder::vec;
use super::{metadata, Builder, Cursor, DefId, InstrId, Kind, PassError, Shader};

const PASS: &str = "nir_lower_load_const_to_scalar";

/// `lower_load_const_instr_scalar` (nir_lower_load_const_to_scalar.c:38-62).
fn lower_load_const_instr_scalar(sh: &mut Shader, lower: InstrId) -> Result<bool, PassError> {
    let def = sh.instr(lower).def;
    let (comps, bits) = (sh.def(def).comps as usize, sh.def(def).bits);
    if comps == 1 {
        return Ok(false);
    }
    let mut values = [0u64; 4];
    values[..comps].copy_from_slice(sh.const_values(lower));
    let mut b = Builder::at(sh, Cursor::BeforeInstr(lower));
    /* The individual loads, then a vector of them. */
    let mut loads = [DefId::NONE; 4];
    for (l, &v) in loads.iter_mut().zip(&values[..comps]) {
        *l = b.load_const(bits, &[v])?;
    }
    let v = vec(&mut b, &loads[..comps])?;
    /* nir_def_replace */
    sh.def_rewrite_uses(def, v);
    sh.instr_remove(lower);
    Ok(true)
}

/// `nir_lower_load_const_to_scalar` (:64-90): true when a constant split.
pub fn lower_load_const_to_scalar(sh: &mut Shader) -> Result<bool, PassError> {
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            if matches!(sh.instr(i).kind, Kind::LoadConst { .. }) && sh.def(sh.instr(i).def).comps > 4 {
                return Err(PassError::Refused { pass: PASS, shape: "a constant of more than four components" });
            }
        }
        b = sh.block_cf_tree_next(b);
    }

    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            let next = sh.instr_next(i);
            if matches!(sh.instr(i).kind, Kind::LoadConst { .. }) {
                progress |= lower_load_const_instr_scalar(sh, i)?;
            }
            i = next;
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}

#[cfg(test)]
mod tests {
    use super::super::parse::{check, run};
    use super::super::{PassError, Stage};
    use super::lower_load_const_to_scalar;

    /// A 16-bit vec4 constant becomes four scalar constants and a `vec4`
    /// before its use. deqp_arith_other_ball_vs_none (fragment), the 2nd
    /// nir_lower_load_const_to_scalar of the stream.
    #[test]
    fn a_vector_constant_splits() {
        check(Stage::Fragment, BALL_BEFORE, Some(BALL_AFTER), &mut lower_load_const_to_scalar);
    }

    /// Scalar constants only: no progress, as Mesa printed no NIR after the
    /// 2nd nir_lower_load_const_to_scalar of algfold_negneg (fragment).
    #[test]
    fn scalar_constants_stay() {
        check(Stage::Fragment, NEGNEG_SAME, None, &mut lower_load_const_to_scalar);
    }

    /// A constant of eight components is refused before any change (a
    /// hand-made shader; ES 2 has none).
    #[test]
    fn a_constant_wider_than_four_is_refused() {
        const WIDE: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x3f800000)
    32x8  %1 = load_const (0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7)
               // succs: b1
    block b1:
}
";
        assert_eq!(
            run(Stage::Vertex, WIDE, &mut lower_load_const_to_scalar),
            Err(PassError::Refused {
                pass: "nir_lower_load_const_to_scalar",
                shape: "a constant of more than four components"
            })
        );
    }

    const BALL_BEFORE: &str = r"impl main {
    block b0:  // preds:
    32    %0 = @load_cumulative_coverage_pan
    16    %1 = load_const (0x3c00 = 1.000000 = 15360)
    32    %2 = @atest_pan (%0, %1 (0x3c00))
    64    %3 = @load_blend_descriptor_pan (base=0)
    16x4  %4 = load_const (0x3800, 0x0000, 0x3800, 0x3c00) = (0.500000, 0.000000, 0.500000, 1.000000) = (14336, 0, 14336, 15360)
               @blend_pan (%2, %3, %4 (0x3800, 0x0, 0x3800, 0x3c00)) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
               // succs: b1
    block b1:
}
";
    const BALL_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = @load_cumulative_coverage_pan
    16    %1 = load_const (0x3c00 = 1.000000 = 15360)
    32    %2 = @atest_pan (%0, %1 (0x3c00))
    64    %3 = @load_blend_descriptor_pan (base=0)
    16    %4 = load_const (0x3800 = 0.500000 = 14336)
    16    %5 = load_const (0x0000 = 0.000000)
    16    %6 = load_const (0x3800 = 0.500000 = 14336)
    16    %7 = load_const (0x3c00 = 1.000000 = 15360)
    16x4  %8 = vec4 %4 (0x3800), %5 (0x0), %6 (0x3800), %7 (0x3c00)
               @blend_pan (%2, %3, %8) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
               // succs: b1
    block b1:
}
";
    const NEGNEG_SAME: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32x2  %1 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    16x2  %2 = f2f16 %1
    32    %3 = @load_cumulative_coverage_pan
    16    %4 = load_const (0x3c00 = 1.000000)
    32    %5 = @atest_pan (%3, %4 (1.000000))
    64    %6 = @load_blend_descriptor_pan (base=0)
    16    %7 = load_const (0x0000 = 0.000000)
    16x4  %8 = vec4 %2.x, %2.y, %7 (0x0), %4 (0x3c00)
               @blend_pan (%5, %6, %8) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
               // succs: b1
    block b1:
}
";
}
