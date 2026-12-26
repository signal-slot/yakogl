// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_idiv_const.c (the pass; its build_* forms and
//    their magic numbers are online/idiv_const.rs)
// Upstream-Copyright: Copyright (C) 2018 Intel Corporation (nir_opt_idiv_const.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_idiv_const(shader, 8)`, which panfrost runs in
//! `bi_optimize_loop` and in `bifrost_postprocess_nir` (bifrost_nir.c:240,
//! :1072): an integer division or remainder by a constant becomes shifts,
//! masks and a multiply-high, one component at a time.
//!
//! The forms (`build_udiv`, `build_umod`, `build_idiv`, `build_irem`,
//! `build_imod`) and their magic numbers are the shared ones of
//! `online::idiv_const` (issue #31114), asked for in Mesa's words: this
//! file is the pass, the NIR's side of [`Emit`]. A division by a value that
//! is no constant is left to `nir_lower_idiv`. The `umul_high` and
//! `imul_high` the forms make are lowered later by `nir_lower_alu`
//! (`lower_alu.rs`).

use super::nir_builder::{channel, instructions_pass, vec};
use super::{metadata, Builder, Cursor, DefId, InstrId, Kind, NirOp, PassError, Shader};
use crate::shaderc::online::idiv_const::{self, Emit, Op};

type R<T> = Result<T, PassError>;

const PASS: &str = "nir_opt_idiv_const";

/// The NIR builder as the shared forms' [`Emit`]: Mesa's forms, with every
/// operation they use.
struct Nir<'b, 's, 'r, 'a>(&'b mut Builder<'s, 'r, 'a>);

impl Emit for Nir<'_, '_, '_, '_> {
    type V = DefId;
    type E = PassError;

    fn bits(&self, x: DefId) -> u32 {
        self.0.sh.def(x).bits as u32
    }

    fn imm(&mut self, bits: u32, v: u64) -> R<DefId> {
        Ok(self.0.imm(bits as u8, v)?)
    }

    fn op(&mut self, op: Op, srcs: &[DefId]) -> R<DefId> {
        let op = match op {
            Op::Ushr => NirOp::Ushr,
            Op::Ishr => NirOp::Ishr,
            Op::Ishl => NirOp::Ishl,
            Op::Iand => NirOp::Iand,
            Op::Ior => NirOp::Ior,
            Op::Iadd => NirOp::Iadd,
            Op::Isub => NirOp::Isub,
            Op::Ineg => NirOp::Ineg,
            Op::Iabs => NirOp::Iabs,
            Op::Inot => NirOp::Inot,
            Op::Imul => NirOp::Imul,
            Op::Ieq => NirOp::Ieq,
            Op::Ilt => NirOp::Ilt,
            Op::Ige => NirOp::Ige,
            Op::Ult => NirOp::Ult,
            Op::Uge => NirOp::Uge,
            Op::Bcsel => NirOp::Bcsel,
            /* nir_b2iN (nir_builder.h:680-685) */
            Op::B2i(8) => NirOp::B2i8,
            Op::B2i(16) => NirOp::B2i16,
            Op::B2i(32) => NirOp::B2i32,
            Op::B2i(_) => return Err(PassError::Refused { pass: PASS, shape: "a 64-bit division by a constant" }),
            Op::UaddSat => NirOp::UaddSat,
            Op::UmulHigh => NirOp::UmulHigh,
            Op::ImulHigh => NirOp::ImulHigh,
        };
        let s: [super::AluSrc; 3] = core::array::from_fn(|k| srcs.get(k).copied().unwrap_or(srcs[0]).into());
        Ok(self.0.alu(op, &s[..srcs.len()])?)
    }

    fn mesa(&self) -> bool {
        true
    }

    fn has(&self, _: Op) -> bool {
        true
    }
}

/// `nir_opt_idiv_const_instr` (nir_opt_idiv_const.c:154-221) with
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
    let bit_size = sh.def(sh.src_def(s1)).bits as u32;
    let comps = sh.def(def).comps as usize;
    let (n_def, n_swizzle) = (sh.src_def(s0), sh.src(s0).swizzle);
    let d_swizzle = sh.src(s1).swizzle;
    let mut ds = [0u64; 16];
    for (c, d) in ds.iter_mut().enumerate().take(comps) {
        /* nir_src_comp_as_int sign-extends; the unsigned ops mask it back
         * to the source's size, the signed ones sign-extend it from there
         * (idiv_const) */
        *d = sh.const_values(d_instr)[d_swizzle[c] as usize] & idiv_const::uint_max(bit_size);
    }
    let mut b = Builder::at(sh, Cursor::BeforeInstr(alu));
    let mut q = [DefId::NONE; 16];
    for c in 0..comps {
        let n = channel(&mut b, n_def, n_swizzle[c])?;
        let bits = b.sh.def(n).bits;
        let mut e = Nir(&mut b);
        let d = ds[c];
        let built = match op {
            NirOp::Udiv => idiv_const::udiv(&mut e, n, d)?,
            NirOp::Umod => idiv_const::umod(&mut e, n, d)?,
            NirOp::Idiv => idiv_const::idiv(&mut e, n, d as i64)?,
            NirOp::Imod => idiv_const::imod(&mut e, n, d as i64)?,
            _ => idiv_const::irem(&mut e, n, d as i64)?,
        };
        /* every form is built by this emitter but a divisor of 0, which
         * is Mesa's constant 0 for each of the five */
        q[c] = match built {
            Some(v) => v,
            None => b.imm(bits, 0)?,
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
    use crate::shaderc::online::idiv_const::{fast_sdiv_info, fast_udiv_info, SdivInfo, UdivInfo};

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

    /// The signed magic numbers of Hacker's Delight (2nd ed., table 10-1),
    /// which `util_compute_fast_sdiv_info` computes: 3 is `0x55555556`
    /// and no shift, 5 `0x66666667` and a shift by 1, 7 `0x92492493` and a
    /// shift by 2.
    #[test]
    fn the_signed_magic_numbers_are_warren_s() {
        assert_eq!(fast_sdiv_info(3, 32), SdivInfo { multiplier: 0x5555_5556, shift: 0 });
        assert_eq!(fast_sdiv_info(7, 32), SdivInfo { multiplier: 0x9249_2493u32 as i32 as i64, shift: 2 });
        assert_eq!(fast_sdiv_info(5, 32), SdivInfo { multiplier: 0x6666_6667, shift: 1 });
    }
}
