// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// SPDX-FileCopyrightText: 2018 Advanced Micro Devices, Inc.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_idiv_const.c (build_udiv, build_umod, the pass)
// Upstream: Mesa 26.2.1 src/util/fast_idiv_by_const.c (util_compute_fast_udiv_info, which that file
//    imports from ridiculous_fish's public-domain libdivide reference)
// Upstream-Copyright: Copyright (C) 2018 Intel Corporation (nir_opt_idiv_const.c)
// Upstream-Copyright: Copyright (C) 2018 Advanced Micro Devices, Inc. (fast_idiv_by_const.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_idiv_const(shader, 8)`, which panfrost runs in
//! `bi_optimize_loop` and in `bifrost_postprocess_nir` (bifrost_nir.c:240,
//! :1072): an integer division or remainder by a constant becomes shifts,
//! masks and a multiply-high, one component at a time.
//!
//! Ported: the unsigned forms, `udiv` (`build_udiv`, :30-56) and `umod`
//! (`build_umod`, :58-68), with the magic numbers of
//! `util_compute_fast_udiv_info` (fast_idiv_by_const.c:46-163). Refused by
//! name: a signed division or remainder by a constant (`idiv`, `imod`,
//! `irem`: `build_idiv`, `build_imod` and `build_irem` are not ported). A
//! division by a value that is no constant is left to `nir_lower_idiv`.
//! The `umul_high` of a division by a constant that is not a power of two
//! is refused later, by the guard of `nir_lower_alu` (its lowering is not
//! ported).

use super::nir_builder::{channel, iand_imm, instructions_pass, vec};
use super::{metadata, Builder, Cursor, DefId, InstrId, Kind, MaliError, NirOp, PassError, Shader};

type R<T> = Result<T, PassError>;

const PASS: &str = "nir_opt_idiv_const";

/// `struct util_fast_udiv_info` (fast_idiv_by_const.h:118-124).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct UdivInfo {
    multiplier: u64,
    pre_shift: u32,
    post_shift: u32,
    increment: u32,
}

/// `u_uintN_max`.
fn uint_max(bits: u32) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    }
}

/// `util_compute_fast_udiv_info` (fast_idiv_by_const.c:46-163): the
/// "round down" variant of ridiculous_fish's magic numbers for dividing a
/// `num_bits`-bit value by `d` (not 0) in `uint_bits`-bit arithmetic.
fn fast_udiv_info(d: u64, num_bits: u32, uint_bits: u32) -> UdivInfo {
    debug_assert!(num_bits > 0 && num_bits <= uint_bits && d != 0);
    if d.is_power_of_two() {
        let div_shift = d.trailing_zeros();
        return if div_shift != 0 {
            /* dividing by a power of two */
            UdivInfo { multiplier: 1u64 << (uint_bits - div_shift), pre_shift: 0, post_shift: 0, increment: 0 }
        } else {
            /* dividing by 1 */
            UdivInfo { multiplier: uint_max(uint_bits), pre_shift: 0, post_shift: 0, increment: 1 }
        };
    }
    let extra_shift = uint_bits - num_bits;
    let initial_power_of_2 = 1u64 << (uint_bits - 1);
    let mut quotient = initial_power_of_2 / d;
    let mut remainder = initial_power_of_2 % d;
    /* ceil(log_2 D) */
    let ceil_log_2_d = 64 - d.leading_zeros();
    let (mut down_multiplier, mut down_exponent, mut has_magic_down) = (0u64, 0u32, false);
    let mut exponent = 0u32;
    loop {
        if remainder >= d - remainder {
            quotient = quotient.wrapping_mul(2).wrapping_add(1);
            remainder = remainder.wrapping_mul(2).wrapping_sub(d);
        } else {
            quotient = quotient.wrapping_mul(2);
            remainder = remainder.wrapping_mul(2);
        }
        if exponent + extra_shift >= ceil_log_2_d || d - remainder <= 1u64 << (exponent + extra_shift) {
            break;
        }
        if !has_magic_down && remainder <= 1u64 << (exponent + extra_shift) {
            has_magic_down = true;
            down_multiplier = quotient;
            down_exponent = exponent;
        }
        exponent += 1;
    }
    if exponent < ceil_log_2_d {
        /* magic_up is efficient */
        UdivInfo { multiplier: quotient.wrapping_add(1), pre_shift: 0, post_shift: exponent, increment: 0 }
    } else if d & 1 != 0 {
        /* odd divisor: magic_down, which must have been set */
        debug_assert!(has_magic_down);
        UdivInfo { multiplier: down_multiplier, pre_shift: 0, post_shift: down_exponent, increment: 1 }
    } else {
        /* even divisor: a prefix-shifted dividend */
        let pre_shift = d.trailing_zeros();
        let mut r = fast_udiv_info(d >> pre_shift, num_bits - pre_shift, uint_bits);
        debug_assert!(r.increment == 0 && r.pre_shift == 0);
        r.pre_shift = pre_shift;
        r
    }
}

/// `nir_ushr_imm` (nir_builder.h:1270-1277): `x` itself for 0, else a
/// `ushr` by a 32-bit constant.
fn ushr_imm(b: &mut Builder, x: DefId, y: u32) -> Result<DefId, MaliError> {
    if y == 0 {
        return Ok(x);
    }
    let c = b.imm(32, y as u64)?;
    b.alu(NirOp::Ushr, &[x.into(), c.into()])
}

/// `nir_<op>_imm` of a compare (nir_builder_opcodes_h.py:206-209): `op`
/// of `x` and a constant of `x`'s size.
fn cmp_imm(b: &mut Builder, op: NirOp, x: DefId, y: u64) -> Result<DefId, MaliError> {
    let bits = b.sh.def(x).bits;
    let c = b.imm(bits, y)?;
    b.alu(op, &[x.into(), c.into()])
}

/// `nir_b2iN` (nir_builder.h:680-685): the boolean as an integer of
/// `bits` bits.
fn b2i_n(b: &mut Builder, x: DefId, bits: u8) -> R<DefId> {
    let op = match bits {
        8 => NirOp::B2i8,
        16 => NirOp::B2i16,
        32 => NirOp::B2i32,
        _ => return Err(PassError::Refused { pass: PASS, shape: "a 64-bit division by a constant" }),
    };
    Ok(b.alu(op, &[x.into()])?)
}

/// `_nir_mul_imm` (nir_builder.h:1129-1150) without `amul`, as
/// `nir_imul_imm`: 0 and 1 by name, a power of two an `ishl` (panfrost
/// does not set `lower_bitops`), else an `imul` by a constant.
fn imul_imm(b: &mut Builder, x: DefId, y: u64) -> Result<DefId, MaliError> {
    let bits = b.sh.def(x).bits;
    let y = y & uint_max(bits as u32);
    if y == 0 {
        b.imm(bits, 0)
    } else if y == 1 {
        Ok(x)
    } else if y.is_power_of_two() {
        let c = b.imm(32, y.trailing_zeros() as u64)?;
        b.alu(NirOp::Ishl, &[x.into(), c.into()])
    } else {
        let c = b.imm(bits, y)?;
        b.alu(NirOp::Imul, &[x.into(), c.into()])
    }
}

/// `build_udiv` (nir_opt_idiv_const.c:30-56).
fn build_udiv(b: &mut Builder, n: DefId, d: u64) -> R<DefId> {
    let bits = b.sh.def(n).bits;
    let max = uint_max(bits as u32);
    if d == 0 {
        Ok(b.imm(bits, 0)?)
    } else if d == max {
        let e = cmp_imm(b, NirOp::Ieq, n, max)?;
        b2i_n(b, e, bits)
    } else if d > max / 2 {
        let e = cmp_imm(b, NirOp::Uge, n, d)?;
        b2i_n(b, e, bits)
    } else if d.is_power_of_two() {
        Ok(ushr_imm(b, n, d.trailing_zeros())?)
    } else {
        let m = fast_udiv_info(d, bits as u32, bits as u32);
        let mut n = n;
        if m.pre_shift != 0 {
            n = ushr_imm(b, n, m.pre_shift)?;
        }
        if m.increment != 0 {
            let c = b.imm(bits, m.increment as u64)?;
            n = b.alu(NirOp::UaddSat, &[n.into(), c.into()])?;
        }
        let c = b.imm(bits, m.multiplier & max)?;
        n = b.alu(NirOp::UmulHigh, &[n.into(), c.into()])?;
        if m.post_shift != 0 {
            n = ushr_imm(b, n, m.post_shift)?;
        }
        Ok(n)
    }
}

/// `build_umod` (nir_opt_idiv_const.c:58-68).
fn build_umod(b: &mut Builder, n: DefId, d: u64) -> R<DefId> {
    let bits = b.sh.def(n).bits;
    if d == 0 {
        Ok(b.imm(bits, 0)?)
    } else if d.is_power_of_two() {
        Ok(iand_imm(b, n, d - 1)?)
    } else {
        let q = build_udiv(b, n, d)?;
        let m = imul_imm(b, q, d)?;
        Ok(b.alu(NirOp::Isub, &[n.into(), m.into()])?)
    }
}

/// `nir_opt_idiv_const_instr` (nir_opt_idiv_const.c:160-221) with
/// `min_bit_size`: a division or remainder of at least that size whose
/// divisor is a constant becomes the per-component sequences put
/// together by `nir_vec` (`nir_def_replace`).
fn opt_idiv_const_instr(sh: &mut Shader, alu: InstrId, min_bit_size: u8) -> R<bool> {
    let Kind::Alu { op, .. } = sh.instr(alu).kind else { return Ok(false) };
    if !matches!(op, NirOp::Udiv | NirOp::Idiv | NirOp::Umod | NirOp::Imod | NirOp::Irem) {
        return Ok(false);
    }
    let def = sh.instr(alu).def;
    if sh.def(def).bits < min_bit_size {
        return Ok(false);
    }
    let (s0, s1) = (sh.instr_src(alu, 0), sh.instr_src(alu, 1));
    let d_instr = sh.def_instr(sh.src_def(s1));
    if !matches!(sh.instr(d_instr).kind, Kind::LoadConst { .. }) {
        return Ok(false);
    }
    if !matches!(op, NirOp::Udiv | NirOp::Umod) {
        return Err(PassError::Refused {
            pass: PASS,
            shape:
                "a signed division or remainder by a constant (build_idiv, build_imod and build_irem are not ported)",
        });
    }
    let bit_size = sh.def(sh.src_def(s1)).bits as u32;
    let comps = sh.def(def).comps as usize;
    let (n_def, n_swizzle) = (sh.src_def(s0), sh.src(s0).swizzle);
    let d_swizzle = sh.src(s1).swizzle;
    let mut ds = [0u64; 16];
    for (c, d) in ds.iter_mut().enumerate().take(comps) {
        /* nir_src_comp_as_int sign-extends; the unsigned ops mask it back
         * to the source's size */
        *d = sh.const_values(d_instr)[d_swizzle[c] as usize] & uint_max(bit_size);
    }
    let mut b = Builder::at(sh, Cursor::BeforeInstr(alu));
    let mut q = [DefId::NONE; 16];
    for c in 0..comps {
        let n = channel(&mut b, n_def, n_swizzle[c])?;
        q[c] = match op {
            NirOp::Udiv => build_udiv(&mut b, n, ds[c])?,
            _ => build_umod(&mut b, n, ds[c])?,
        };
    }
    let qvec = vec(&mut b, &q[..comps])?;
    /* nir_def_replace */
    sh.def_rewrite_uses(def, qvec);
    sh.instr_remove(alu);
    Ok(true)
}

/// `nir_opt_idiv_const(shader, min_bit_size)` (nir_opt_idiv_const.c:
/// 223-229): `nir_shader_alu_pass` over every block in order.
pub fn opt_idiv_const(sh: &mut Shader, min_bit_size: u8) -> R<bool> {
    instructions_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| opt_idiv_const_instr(sh, i, min_bit_size))
}

#[cfg(test)]
mod tests {
    use super::{fast_udiv_info, UdivInfo};

    /// The magic numbers of intuni_ifelse_uint's divisors, as Mesa's print
    /// of that pair at selection shows them (after nir_lower_alu split the
    /// `umul_high` into 16-bit halves): 3 is `0xaaab`, `0xaaaa` and a shift
    /// by 1 (round up); 7 is an increment (`uadd_sat` by 1), `0x9249`,
    /// `0x4924` and a shift by 1 (round down, an odd divisor).
    #[test]
    fn the_magic_numbers_are_mesa_s() {
        assert_eq!(
            fast_udiv_info(3, 32, 32),
            UdivInfo { multiplier: 0xaaaa_aaab, pre_shift: 0, post_shift: 1, increment: 0 }
        );
        assert_eq!(
            fast_udiv_info(7, 32, 32),
            UdivInfo { multiplier: 0x4924_9249, pre_shift: 0, post_shift: 1, increment: 1 }
        );
    }
}
