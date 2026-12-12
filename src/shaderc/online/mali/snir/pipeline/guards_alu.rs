// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The guards on ALU operations: the lowerings of `nir_lower_alu`,
//! `nir_lower_pack`, the 64-bit passes and `nir_lower_idiv` find nothing.

use super::super::{Kind, NirOp, Shader};
use super::guards::{alu_op, each};
use super::{refuse, R};

/// `nir_lower_alu` on panfrost lowers `umul_high` and `imul_high`
/// (`lower_mul_high`, bifrost_compile.h:120; nir_lower_alu.c:119-159);
/// the lowering is not ported. `nir_opt_idiv_const` makes a `umul_high`
/// for an unsigned division by a constant; `imul_high` is outside
/// `REACHABLE`. The bit-count and bit-reverse operations are refused too
/// (panfrost does not lower them; the check is kept from before).
pub(super) fn no_lower_alu_op(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match alu_op(sh, i) {
        Some(NirOp::BitfieldReverse) | Some(NirOp::FindLsb) | Some(NirOp::UfindMsb) => {
            refuse(pass, "a bit-count or bit-reverse operation")
        }
        Some(NirOp::UmulHigh) => refuse(pass, "a umul_high (the lowering of a multiply-high is not ported)"),
        _ => Ok(()),
    })
}

/// `nir_lower_pack` acts on the pack and unpack operations.
pub(super) fn no_pack_op(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match alu_op(sh, i) {
        Some(op) if op.info().name.starts_with("pack_") || op.info().name.starts_with("unpack_") => {
            refuse(pass, "a pack or unpack operation")
        }
        _ => Ok(()),
    })
}

/// No phi wider than 32 bits: `nir_lower_64bit_phis` splits only those
/// (nir_lower_bit_size.c:413-427).
pub(super) fn no_wide_phi(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Phi if sh.def(sh.instr(i).def).bits > 32 => refuse(pass, "a phi wider than 32 bits"),
        _ => Ok(()),
    })
}

pub(super) fn no_64bit_value(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| {
        let d = sh.instr(i).def;
        if !d.is_none() && sh.def(d).bits == 64 {
            return refuse(pass, "a 64-bit value");
        }
        Ok(())
    })
}

/// The operations of a lowering class of `nir_lower_int64_op_to_options_mask`
/// (nir_lower_int64.c:903-994) but `iadd64`'s (`iadd`, `isub`).
#[rustfmt::skip]
const INT64_LOWERED: &[&str] = &[
    "imul", "amul", "imul_2x32_64", "umul_2x32_64", "imul_high", "umul_high", "isign",
    "udiv", "idiv", "umod", "imod", "irem",
    "b2i64", "i2i8", "i2i16", "i2i32", "i2i64", "u2u8", "u2u16", "u2u32", "u2u64",
    "i2f64", "u2f64", "i2f32", "u2f32", "i2f16", "u2f16", "f2i64", "f2u64",
    "bcsel", "ieq", "ine", "ult", "ilt", "uge", "ige", "imin", "imax", "umin", "umax",
    "iabs", "ineg", "iand", "ior", "ixor", "inot", "bitfield_select", "ishl", "ishr", "ushr",
    "extract_u8", "extract_i8", "extract_u16", "extract_i16", "ufind_msb", "find_lsb",
    "bit_count", "bitfield_reverse", "ibitfield_extract", "ubitfield_extract",
];

/// `nir_lower_int64` with `~nir_lower_iadd64` on v10
/// (bifrost_compile.h:119): refused where it would lower an ALU
/// instruction (`should_lower_int64_alu_instr`, nir_lower_int64.c:
/// 1118-1181): an operation of a lowering class
/// (`nir_lower_int64_op_to_options_mask`, :903-994) other than `iadd` and
/// `isub`, on 64 bits (its source for the conversions and compares, its
/// value otherwise; `has_imul24` is not set, so `amul` too). A 64-bit
/// `mov`, `vec` or pack and unpack operation has no class and stays, as
/// the combined 64-bit `load_ubo`'s channels do. The pass looks at ALU
/// instructions and at subgroup intrinsics (none in the table); a 64-bit
/// intrinsic such as the fragment shader's `load_blend_descriptor_pan`
/// is no concern of it.
pub(super) fn int64_native(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| {
        let Kind::Alu { op, .. } = sh.instr(i).kind else { return Ok(()) };
        let src_bits = |k: u32| sh.def(sh.src_def(sh.instr_src(i, k))).bits;
        let name = op.info().name;
        let wide = match name {
            "i2i8" | "i2i16" | "i2i32" | "u2u8" | "u2u16" | "u2u32" | "i2f64" | "u2f64" | "i2f32" | "u2f32"
            | "i2f16" | "u2f16" | "ieq" | "ine" | "ult" | "ilt" | "uge" | "ige" | "ufind_msb" | "find_lsb"
            | "bit_count" => src_bits(0) == 64,
            "bcsel" => src_bits(1) == 64,
            _ => sh.def(sh.instr(i).def).bits == 64,
        };
        let lowered = INT64_LOWERED.contains(&name);
        if wide && lowered {
            return refuse(pass, "a 64-bit operation it lowers (only iadd and isub stay on v10)");
        }
        Ok(())
    })
}

pub(super) fn no_int_division(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match alu_op(sh, i) {
        Some(op) if matches!(op.info().name, "idiv" | "udiv" | "imod" | "umod" | "irem") => {
            refuse(pass, "an integer division")
        }
        _ => Ok(()),
    })
}
