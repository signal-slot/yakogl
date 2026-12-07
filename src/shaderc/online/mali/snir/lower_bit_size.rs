// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// SPDX-FileCopyrightText: 2020, 2026 Collabora Ltd.
// SPDX-FileCopyrightText: 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_bit_size.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_nir.c (bi_lower_bit_size)
// Upstream-Copyright: Copyright (C) 2018 Intel Corporation (nir_lower_bit_size.c)
// Upstream-Copyright: Copyright (C) 2020, 2026 Collabora Ltd., Copyright (C) 2022 Alyssa Rosenzweig
//    and Copyright (C) 2025 Arm Ltd. (bifrost_nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_bit_size` with panfrost's callback `bi_lower_bit_size`
//! (bifrost_nir.c:34-98) on v10, step S7b: the transcendental operations
//! of a 16-bit source run at 32 bits.

use super::nir_builder::{instructions_pass, mov_alu};
use super::{metadata, AluSrc, Builder, Cursor, DefId, InstrId, Kind, NirOp, PassError, Shader};

type R<T> = Result<T, PassError>;

const PASS: &str = "nir_lower_bit_size";

/// `bi_lower_bit_size` on v10 for an ALU instruction: 32 for `fexp2`,
/// `flog2`, `fpow`, `fsin` and `fcos` of a source other than 32-bit
/// (and for `bit_count` and `bitfield_reverse`, which are refused here:
/// `bit_count` is outside `REACHABLE`, and `bitfield_reverse`'s lowering
/// (`u2u32`, then a shift down, nir_lower_bit_size.c:144-151) is not
/// ported), 0 otherwise.
/// The rounding and integer cases of :51-74 are for v11 and up.
fn bi_lower_bit_size(sh: &Shader, i: InstrId) -> R<u8> {
    let Kind::Alu { op, .. } = sh.instr(i).kind else { return Ok(0) };
    let src_bits = || sh.def(sh.src_def(sh.instr_src(i, 0))).bits;
    match op {
        NirOp::Fexp2 | NirOp::Flog2 | NirOp::Fpow | NirOp::Fsin | NirOp::Fcos => {
            Ok(if src_bits() == 32 { 0 } else { 32 })
        }
        NirOp::BitCount | NirOp::BitfieldReverse if src_bits() != 32 => {
            Err(PassError::Refused { pass: PASS, shape: "a bit-count or bit-reverse operation of other than 32 bits" })
        }
        _ => Ok(0),
    }
}

/// `lower_alu_instr` (nir_lower_bit_size.c:78-180) for a float operation
/// of unsized sources and result: each source (`nir_ssa_for_alu_src`, a
/// `mov` when it is swizzled) is converted to `bit_size`
/// (`nir_convert_to_bit_size`: `f2f32`), the operation runs at that size,
/// and its result is converted back (`f2f16`) and takes the old
/// result's uses (`nir_def_replace`). The new instructions take the old
/// one's `fp_math_ctrl`. The builder folds constants (`lower_impl` sets
/// `b.constant_fold_alu`, :328): a constant source becomes a converted
/// constant, and an operation of constants the constant it computes. It
/// builds only 16- and 32-bit float operations, none of `fold::REFUSED`.
fn lower_alu_instr(sh: &mut Shader, alu: InstrId, bit_size: u8) -> R<()> {
    let Kind::Alu { op, fp_math_ctrl, .. } = sh.instr(alu).kind else { unreachable!("an ALU instruction") };
    let old = sh.instr(alu).def;
    let dst_bit_size = sh.def(old).bits;
    let n = op.info().num_inputs as usize;
    let mut b = Builder::at(sh, Cursor::BeforeInstr(alu));
    b.constant_fold_alu = true;
    b.fp_math_ctrl = fp_math_ctrl;
    let mut srcs = [DefId::NONE; 4];
    for (k, s) in srcs.iter_mut().enumerate().take(n) {
        let src = *b.sh.src(b.sh.instr_src(alu, k as u32));
        let def = b.sh.src_def(b.sh.instr_src(alu, k as u32));
        let comps = b.sh.ssa_alu_instr_src_components(alu, k as u32) as u8;
        let d = mov_alu(&mut b, AluSrc { def, swizzle: src.swizzle }, comps)?;
        *s = b.alu(conversion(bit_size)?, &[d.into()])?;
    }
    let mut asrcs = [AluSrc::from(srcs[0]); 4];
    for k in 0..n {
        asrcs[k] = srcs[k].into();
    }
    let lowered = b.alu(op, &asrcs[..n])?;
    let dst = b.alu(conversion(dst_bit_size)?, &[lowered.into()])?;
    /* nir_def_replace */
    sh.def_rewrite_uses(old, dst);
    sh.instr_remove(alu);
    Ok(())
}

/// The float conversion `nir_type_convert` builds to `bits`.
fn conversion(bits: u8) -> R<NirOp> {
    match bits {
        16 => Ok(NirOp::F2f16),
        32 => Ok(NirOp::F2f32),
        _ => Err(PassError::Refused { pass: PASS, shape: "a conversion to other than 16 or 32 bits" }),
    }
}

/// `nir_lower_bit_size(nir, bi_lower_bit_size, &gpu_id)` on v10
/// (nir_lower_bit_size.c:322-371): the blocks and their instructions in
/// order, each one the callback names lowered. The callback's refusals
/// come before the shader changes.
pub fn lower_bit_size(sh: &mut Shader) -> R<bool> {
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            bi_lower_bit_size(sh, i)?;
        }
        b = sh.block_cf_tree_next(b);
    }
    instructions_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let bits = bi_lower_bit_size(sh, i)?;
        if bits == 0 {
            return Ok(false);
        }
        lower_alu_instr(sh, i, bits)?;
        Ok(true)
    })
}

#[cfg(test)]
mod tests {
    use super::super::parse::{check, run};
    use super::super::{PassError, Stage};
    use super::{lower_bit_size, PASS};

    /// A 16-bit `fexp2` runs at 32 bits between an `f2f32` of its
    /// (swizzled, so moved) source and an `f2f16` of its result
    /// (gm2_fsmisc_5, fragment: Mesa's prints before and after
    /// `bifrost_postprocess_nir`'s `nir_lower_bit_size`).
    #[test]
    fn a_16_bit_fexp2_runs_at_32_bits() {
        check(
            Stage::Fragment,
            r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000 = 0.000000)
    32x4   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)
    16     %3 = f2fmp %2.x
    16     %4 = f2fmp %2.y
    16     %5 = f2fmp %2.z
    16     %6 = f2fmp %2.w
    16x4   %7 = vec4 %3, %4, %5, %6
    16x2   %8 = fexp2 %7.xy
    16x2   %9 = fexp2 %7.zw
    32    %10 = f2f32 %8.x
    32    %11 = f2f32 %8.y
    32    %12 = f2f32 %9.x
    32    %13 = f2f32 %9.y
    32x4  %14 = vec4 %10, %11, %12, %13
    16x4  %15 = f2fmp %14
    32    %16 = @load_cumulative_coverage_pan
    16x4  %17 = mov %15
    16    %18 = mov %17.w
    32    %19 = @atest_pan (%16, %18)
    16x4  %20 = mov %15
    64    %21 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%19, %21, %20) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
",
            Some(
                r"impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000 = 0.000000)
    32x4   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)
    16     %3 = f2fmp %2.x
    16     %4 = f2fmp %2.y
    16     %5 = f2fmp %2.z
    16     %6 = f2fmp %2.w
    16x4   %7 = vec4 %3, %4, %5, %6
    16x2   %8 = mov %7.xy
    32x2   %9 = f2f32 %8
    32x2  %10 = fexp2 %9
    16x2  %11 = f2f16 %10
    16x2  %12 = mov %7.zw
    32x2  %13 = f2f32 %12
    32x2  %14 = fexp2 %13
    16x2  %15 = f2f16 %14
    32    %16 = f2f32 %11.x
    32    %17 = f2f32 %11.y
    32    %18 = f2f32 %15.x
    32    %19 = f2f32 %15.y
    32x4  %20 = vec4 %16, %17, %18, %19
    16x4  %21 = f2fmp %20
    32    %22 = @load_cumulative_coverage_pan
    16x4  %23 = mov %21
    16    %24 = mov %23.w
    32    %25 = @atest_pan (%22, %24)
    16x4  %26 = mov %21
    64    %27 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%25, %27, %26) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
",
            ),
            &mut lower_bit_size,
        );
    }

    /// A 32-bit `fexp2` stays: the callback names 0.
    #[test]
    fn a_32_bit_fexp2_stays() {
        check(
            Stage::Fragment,
            r"impl main {
    block b0:  // preds:
    32    %0 = @load_cumulative_coverage_pan
    32    %1 = fexp2 %0
    32    %2 = @atest_pan (%0, %1)
               // succs: b1
    block b1:
}
",
            None,
            &mut lower_bit_size,
        );
    }

    /// A 16-bit `fpow` of a constant exponent runs at 32 bits with the
    /// exponent's `f2f32` folded by the pass's builder
    /// (`constant_fold_alu`) into a 32-bit constant after the first
    /// source's `f2f32`; the 16-bit constant stays, unused (gm2_cprod_2,
    /// fragment: Mesa's prints before and after `bifrost_postprocess_nir`'s
    /// `nir_lower_bit_size`, cut to the `fpow` and its uses).
    #[test]
    fn a_16_bit_fpow_of_a_constant_folds_its_conversion() {
        check(
            Stage::Fragment,
            r"impl main {
    block b0:  // preds:
    32    %0 = @load_cumulative_coverage_pan
    16    %1 = f2f16 %0
    16    %2 = load_const (0x0000 = 0.000000)
    16    %3 = fmax %2 (0.000000), %1 // preserve:inf,nan
    16    %4 = load_const (0x5640 = 100.000000)
    16    %5 = fpow %3, %4 (100.000000)
    32    %6 = f2f32 %5
    32    %7 = @atest_pan (%0, %6)
               // succs: b1
    block b1:
}
",
            Some(
                r"impl main {
    block b0:   // preds:
    32     %0 = @load_cumulative_coverage_pan
    16     %1 = f2f16 %0
    16     %2 = load_const (0x0000 = 0.000000)
    16     %3 = fmax %2 (0.000000), %1 // preserve:inf,nan
    16     %4 = load_const (0x5640 = 100.000000 = 22080)
    32     %5 = f2f32 %3
    32     %6 = load_const (0x42c80000 = 100.000000)
    32     %7 = fpow %5, %6 (100.000000)
    16     %8 = f2f16 %7
    32     %9 = f2f32 %8
    32    %10 = @atest_pan (%0, %9)
                // succs: b1
    block b1:
}
",
            ),
            &mut lower_bit_size,
        );
    }

    /// A 16-bit `bitfield_reverse` is refused: its lowering (a shift
    /// down after the 32-bit reverse) is not ported.
    #[test]
    fn a_16_bit_bitfield_reverse_is_refused() {
        let text = r"impl main {
    block b0:   // preds:
    32     %0 = @load_cumulative_coverage_pan
    16     %1 = u2u16 %0
    16     %2 = bitfield_reverse %1
    32     %3 = @atest_pan (%0, %2)
                // succs: b1
    block b1:
}
";
        assert_eq!(
            run(Stage::Fragment, text, &mut lower_bit_size),
            Err(PassError::Refused { pass: PASS, shape: "a bit-count or bit-reverse operation of other than 32 bits" })
        );
    }
}
