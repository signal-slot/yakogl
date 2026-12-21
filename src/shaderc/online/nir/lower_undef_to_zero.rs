// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_undef_to_zero.c
// Upstream-Copyright: Copyright (C) 2019 Collabora, Ltd. (nir_lower_undef_to_zero.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_undef_to_zero`: every `undef` becomes a zero constant of its
//! size, in its place.
//!
//! Panfrost calls it with no filter after `bi_optimize_loop`
//! (bifrost_nir.c:273, docs/notes/mali-shader-nir.md 5.4). The walk is
//! `nir_shader_instructions_pass`: every block in program order, every
//! instruction with the next one saved. The pass has no shape it refuses.

use super::nir_builder::instructions_pass;
use super::{metadata, Builder, Cursor, InstrId, Kind, PassError, Shader};

/// `lower_undef_instr_to_zero` (nir_lower_undef_to_zero.c:41-59) without a
/// filter.
fn lower_undef_instr_to_zero(sh: &mut Shader, i: InstrId) -> Result<bool, PassError> {
    if !matches!(sh.instr(i).kind, Kind::Undef) {
        return Ok(false);
    }
    let def = sh.instr(i).def;
    let (comps, bits) = (sh.def(def).comps as usize, sh.def(def).bits);
    /* The cursor nir_instr_remove gives (nir.h:4807-4818). */
    let prev = sh.instr_prev(i);
    let cursor = if prev.is_none() { Cursor::BeforeBlock(sh.instr(i).block) } else { Cursor::AfterInstr(prev) };
    sh.instr_remove(i);
    /* nir_imm_zero */
    let zero = Builder::at(sh, cursor).load_const(bits, &[0u64; 16][..comps])?;
    sh.def_rewrite_uses(def, zero);
    Ok(true)
}

/// `nir_lower_undef_to_zero(shader, NULL)` (:61-68): true when an `undef`
/// went.
pub fn lower_undef_to_zero(sh: &mut Shader) -> Result<bool, PassError> {
    instructions_pass(sh, metadata::CONTROL_FLOW, &mut lower_undef_instr_to_zero)
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    use super::super::Stage;
    use super::lower_undef_to_zero;

    /// An `undef` becomes a zero constant in its place.
    /// vsarith_partial_varying (fragment), the 2nd nir_lower_undef_to_zero
    /// of the stream.
    #[test]
    fn an_undef_becomes_zero() {
        check(Stage::Fragment, PARTIAL_BEFORE, Some(PARTIAL_AFTER), &mut lower_undef_to_zero);
    }

    /// No `undef`: no progress, as Mesa printed no NIR after the 2nd
    /// nir_lower_undef_to_zero of chain_min_mulone (fragment).
    #[test]
    fn no_undef_no_progress() {
        check(Stage::Fragment, MULONE_SAME, None, &mut lower_undef_to_zero);
    }

    const PARTIAL_BEFORE: &str = r"impl main {
    block b0:   // preds:
    16x4   %0 = undefined
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000 = 0.000000)
    32x4   %3 = @load_var_buf_pan (%2 (0x0), %1) (src_type=float32, io location=32 slots=1)
    16     %4 = f2fmp %3.y
    16     %5 = f2fmp %3.z
    16     %6 = f2fmp %3.w
    32     %7 = @load_cumulative_coverage_pan
    32     %8 = @atest_pan (%7, %6)
    16x4   %9 = vec4 %4, %0.y, %5, %6
    64    %10 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%8, %10, %9) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    const PARTIAL_AFTER: &str = r"impl main {
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x0000) = (0.000000, 0.000000, 0.000000, 0.000000)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000 = 0.000000)
    32x4   %3 = @load_var_buf_pan (%2 (0x0), %1) (src_type=float32, io location=32 slots=1)
    16     %4 = f2fmp %3.y
    16     %5 = f2fmp %3.z
    16     %6 = f2fmp %3.w
    32     %7 = @load_cumulative_coverage_pan
    32     %8 = @atest_pan (%7, %6)
    16x4   %9 = vec4 %4, %0 (0x0, 0x0, 0x0, 0x0).y, %5, %6
    64    %10 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%8, %10, %9) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    const MULONE_SAME: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    16    %2 = f2fmp %1
    16    %3 = load_const (0x0000 = 0.000000)
    16    %4 = load_const (0x3c00 = 1.000000)
    32    %5 = @load_cumulative_coverage_pan
    32    %6 = @atest_pan (%5, %4 (1.000000))
    16x4  %7 = vec4 %2, %3 (0x0), %3 (0x0), %4 (0x3c00)
    64    %8 = @load_blend_descriptor_pan (base=0)
               @blend_pan (%6, %8, %7) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
               // succs: b1
    block b1:
}
";
}
