// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The row of `bi_emit_alu` (emit.rs) a NIR ALU instruction is: its
//! opcode, its bit size and its width, and for a conversion the bit size of
//! its source (docs/notes/mali-shader-nir.md, section 6.2 item 1).
//!
//! Each entry is a `case` of `bi_emit_alu` (bifrost_compile.c:2621-3500)
//! that emit.rs makes (`emit::emit_nir`), with the instruction's sources
//! in NIR's order: the row's text in [`super::super::emit::ROWS`] (the
//! walks' rows) or [`super::super::emit::NIR_ROWS`] (the rows only this
//! selection makes) names the case.
//! An instruction with no entry is refused by its opcode's name, never
//! given a near row.
//!
//! The 16-bit rows (a mediump fragment shader's arithmetic) take their
//! sources as `bi_alu_src_index` gives them: one lane's half in both
//! halves (`.h00`, `.h11`) for a scalar, the lanes' halves for a pair; the
//! rows' `lone` keeps such a source as it is. The selector writes a
//! 16-bit scalar into the low half (`dst.swizzle = BI_SWIZZLE_H00`,
//! bifrost_compile.c:2629-2631), which the rows do not do.
//!
//! Left out on purpose:
//! - the rows of a fused form or an intrinsic (`U8f32`: `u2f32` of an
//!   `extract_u8`; `B2f`: `b2f32` as `bcsel_pan`, which panfrost lowers
//!   before selection; the cube intrinsics): no one NIR opcode is them.

use super::super::bir::{clamp, Cmpf};
use super::super::emit::{Alu, Row};
use super::{NirOp, PassError};

/// One entry: the opcode, its bit size, its source's bit size (0: any;
/// only a conversion and a compare name one) and the row, whose width is
/// the instruction's.
struct Entry {
    op: NirOp,
    bits: u8,
    src_bits: u8,
    row: Row,
}

const fn e(op: NirOp, bits: u8, src_bits: u8, alu: Alu) -> Entry {
    w(op, bits, 1, src_bits, alu)
}

const fn w(op: NirOp, bits: u8, width: u8, src_bits: u8, alu: Alu) -> Entry {
    Entry { op, bits, src_bits, row: Row { op: alu, bits, width } }
}

/// The entries, one per row of [`super::super::emit::ROWS`] or
/// [`super::super::emit::NIR_ROWS`] that a NIR opcode is.
const ENTRIES: [Entry; 109] = [
    e(NirOp::Fadd, 32, 0, Alu::Fadd),
    e(NirOp::Fmul, 32, 0, Alu::Fmul),
    e(NirOp::Ffma, 32, 0, Alu::Ffma),
    e(NirOp::Frcp, 32, 0, Alu::Frcp),
    e(NirOp::Fmax, 32, 0, Alu::Fmax),
    e(NirOp::Fmin, 32, 0, Alu::Fmin),
    e(NirOp::Fneg, 32, 0, Alu::Fneg),
    e(NirOp::Fabs, 32, 0, Alu::Fabs),
    e(NirOp::Fsat, 32, 0, Alu::Fclamp(clamp::ZERO_ONE)),
    e(NirOp::FsatSigned, 32, 0, Alu::Fclamp(clamp::M1_1)),
    e(NirOp::FclampPos, 32, 0, Alu::Fclamp(clamp::ZERO_INF)),
    e(NirOp::Frsq, 32, 0, Alu::Frsq),
    e(NirOp::Ffloor, 32, 0, Alu::Ffloor),
    e(NirOp::Fceil, 32, 0, Alu::Fceil),
    e(NirOp::Ftrunc, 32, 0, Alu::Ftrunc),
    e(NirOp::Fpow, 32, 0, Alu::Fpow),
    e(NirOp::Fsin, 32, 0, Alu::Fsin),
    e(NirOp::Fcos, 32, 0, Alu::Fcos),
    e(NirOp::Fexp2, 32, 0, Alu::Fexp2),
    e(NirOp::Flog2, 32, 0, Alu::Flog2),
    e(NirOp::Ldexp, 32, 0, Alu::Ldexp),
    e(NirOp::FltPan, 32, 32, Alu::Fcmp(Cmpf::Lt)),
    e(NirOp::FgePan, 32, 32, Alu::Fcmp(Cmpf::Ge)),
    e(NirOp::FeqPan, 32, 32, Alu::Fcmp(Cmpf::Eq)),
    e(NirOp::IltPan, 32, 32, Alu::Icmp(Cmpf::Lt)),
    e(NirOp::IgePan, 32, 32, Alu::Icmp(Cmpf::Ge)),
    e(NirOp::IeqPan, 32, 32, Alu::Icmp(Cmpf::Eq)),
    e(NirOp::FneuPan, 32, 32, Alu::Fcmp(Cmpf::Ne)),
    e(NirOp::InePan, 32, 32, Alu::Icmp(Cmpf::Ne)),
    e(NirOp::UgePan, 32, 32, Alu::Ucmp(Cmpf::Ge)),
    e(NirOp::UltPan, 32, 32, Alu::Ucmp(Cmpf::Lt)),
    e(NirOp::BcselPan, 32, 0, Alu::Bcsel),
    e(NirOp::B2i32, 32, 32, Alu::B2i),
    e(NirOp::B2i32, 32, 16, Alu::B2i),
    e(NirOp::F2i32, 32, 32, Alu::F2i),
    e(NirOp::F2i32, 32, 16, Alu::F2i32),
    e(NirOp::F2i16, 16, 32, Alu::F2i),
    e(NirOp::F2u32, 32, 32, Alu::F2u),
    e(NirOp::I2f32, 32, 32, Alu::I2f),
    e(NirOp::U2f32, 32, 32, Alu::U2f),
    e(NirOp::U2f32, 32, 16, Alu::U2f32),
    e(NirOp::F2f32, 32, 16, Alu::F2f32),
    e(NirOp::I2i32, 32, 16, Alu::I2i32),
    e(NirOp::U2u32, 32, 16, Alu::U2u32),
    e(NirOp::Iadd, 32, 0, Alu::Iadd),
    e(NirOp::UaddSat, 32, 0, Alu::UaddSat),
    e(NirOp::Isub, 32, 0, Alu::Isub),
    e(NirOp::Ineg, 32, 0, Alu::Ineg),
    e(NirOp::Imul, 32, 0, Alu::Imul),
    e(NirOp::Iabs, 32, 0, Alu::Iabs),
    e(NirOp::Imax, 32, 0, Alu::Imax),
    e(NirOp::Imin, 32, 0, Alu::Imin),
    e(NirOp::Umax, 32, 0, Alu::Umax),
    e(NirOp::Umin, 32, 0, Alu::Umin),
    e(NirOp::Iand, 32, 0, Alu::Iand),
    e(NirOp::Ior, 32, 0, Alu::Ior),
    e(NirOp::Ixor, 32, 0, Alu::Ixor),
    e(NirOp::Inot, 32, 0, Alu::Inot),
    e(NirOp::Ishl, 32, 0, Alu::Ishl),
    e(NirOp::Ishr, 32, 0, Alu::Ishr),
    e(NirOp::Ushr, 32, 0, Alu::Ushr),
    e(NirOp::BitfieldSelect, 32, 0, Alu::BitfieldSelect),
    /* 16 bits, one lane or a pair (`.v2f16`, `.v2i16`) */
    w(NirOp::Fadd, 16, 1, 0, Alu::Fadd),
    w(NirOp::Fadd, 16, 2, 0, Alu::Fadd),
    w(NirOp::Fmul, 16, 1, 0, Alu::Fmul),
    w(NirOp::Fmul, 16, 2, 0, Alu::Fmul),
    w(NirOp::Ffma, 16, 1, 0, Alu::Ffma),
    w(NirOp::Ffma, 16, 2, 0, Alu::Ffma),
    w(NirOp::Fmax, 16, 1, 0, Alu::Fmax),
    w(NirOp::Fmax, 16, 2, 0, Alu::Fmax),
    w(NirOp::Fmin, 16, 1, 0, Alu::Fmin),
    w(NirOp::Fmin, 16, 2, 0, Alu::Fmin),
    w(NirOp::Fneg, 16, 1, 0, Alu::Fneg),
    w(NirOp::Fneg, 16, 2, 0, Alu::Fneg),
    w(NirOp::Fabs, 16, 1, 0, Alu::Fabs),
    w(NirOp::Fabs, 16, 2, 0, Alu::Fabs),
    w(NirOp::Fsat, 16, 1, 0, Alu::Fclamp(clamp::ZERO_ONE)),
    w(NirOp::Fsat, 16, 2, 0, Alu::Fclamp(clamp::ZERO_ONE)),
    w(NirOp::FsatSigned, 16, 1, 0, Alu::Fclamp(clamp::M1_1)),
    w(NirOp::FsatSigned, 16, 2, 0, Alu::Fclamp(clamp::M1_1)),
    w(NirOp::FclampPos, 16, 1, 0, Alu::Fclamp(clamp::ZERO_INF)),
    w(NirOp::FclampPos, 16, 2, 0, Alu::Fclamp(clamp::ZERO_INF)),
    w(NirOp::Frsq, 16, 1, 0, Alu::Frsq),
    w(NirOp::Frcp, 16, 1, 0, Alu::Frcp),
    w(NirOp::Ffloor, 16, 1, 0, Alu::Ffloor),
    w(NirOp::Ffloor, 16, 2, 0, Alu::Ffloor),
    w(NirOp::Fceil, 16, 1, 0, Alu::Fceil),
    w(NirOp::Fceil, 16, 2, 0, Alu::Fceil),
    w(NirOp::FltPan, 16, 1, 16, Alu::Fcmp(Cmpf::Lt)),
    w(NirOp::FltPan, 16, 2, 16, Alu::Fcmp(Cmpf::Lt)),
    w(NirOp::FgePan, 16, 1, 16, Alu::Fcmp(Cmpf::Ge)),
    w(NirOp::FgePan, 16, 2, 16, Alu::Fcmp(Cmpf::Ge)),
    w(NirOp::FeqPan, 16, 1, 16, Alu::Fcmp(Cmpf::Eq)),
    w(NirOp::FeqPan, 16, 2, 16, Alu::Fcmp(Cmpf::Eq)),
    w(NirOp::FneuPan, 16, 1, 16, Alu::Fcmp(Cmpf::Ne)),
    w(NirOp::FneuPan, 16, 2, 16, Alu::Fcmp(Cmpf::Ne)),
    w(NirOp::IeqPan, 16, 1, 16, Alu::Icmp(Cmpf::Eq)),
    w(NirOp::IeqPan, 16, 2, 16, Alu::Icmp(Cmpf::Eq)),
    w(NirOp::InePan, 16, 1, 16, Alu::Icmp(Cmpf::Ne)),
    w(NirOp::InePan, 16, 2, 16, Alu::Icmp(Cmpf::Ne)),
    w(NirOp::BcselPan, 16, 1, 0, Alu::Bcsel),
    w(NirOp::BcselPan, 16, 2, 0, Alu::Bcsel),
    w(NirOp::Iand, 16, 1, 0, Alu::Iand),
    w(NirOp::Ior, 16, 1, 0, Alu::Ior),
    w(NirOp::Ixor, 16, 1, 0, Alu::Ixor),
    w(NirOp::Inot, 16, 2, 0, Alu::Inot),
    w(NirOp::Inot, 16, 1, 0, Alu::Inot),
    /* `nir_copysign` of a mediump vector (a vector `atan`'s last step) */
    w(NirOp::Iand, 16, 2, 0, Alu::Iand),
    w(NirOp::Ior, 16, 2, 0, Alu::Ior),
];

/// The row of `op` at `bits` and `width` whose source is `src_bits` wide,
/// or the refusal that names `op`.
pub fn row(op: NirOp, bits: u8, width: u8, src_bits: u8) -> Result<Row, PassError> {
    ENTRIES
        .iter()
        .find(|x| x.op == op && x.bits == bits && x.row.width == width && (x.src_bits == 0 || x.src_bits == src_bits))
        .map(|x| x.row)
        .ok_or(refused(op))
}

/// `extract_u16(a, k)`'s row (`bi_u16_to_u32_to(b, dst, bi_half(s0, k))`,
/// bifrost_compile.c:3013-3025): the half `k` is the constant of its second
/// source, so the row is not [`row`]'s.
pub fn row_of_extract_u16(bits: u8, width: u8, k: u64) -> Result<Row, PassError> {
    match (bits, width, k) {
        (32, 1, 0 | 1) => Ok(Row { op: Alu::Extract16(k as u8), bits, width }),
        _ => Err(refused(NirOp::ExtractU16)),
    }
}

/// `extract_u8(a, k)`'s row (`bi_u8_to_u32_to(b, dst, bi_byte(s0, k))`,
/// bifrost_compile.c:2972-2980), as [`row_of_extract_u16`]: bytes 0 and 1,
/// the ones a reference draws.
pub fn row_of_extract_u8(bits: u8, width: u8, k: u64) -> Result<Row, PassError> {
    match (bits, width, k) {
        (32, 1, 0 | 1) => Ok(Row { op: Alu::Extract8(k as u8), bits, width }),
        _ => Err(refused(NirOp::ExtractU8)),
    }
}

/// `insert_u16(a, k)`'s row (bifrost_compile.c:3027-3037), the half `k`
/// the constant second source names: half 1, the one a reference draws.
pub fn row_of_insert_u16(bits: u8, width: u8, k: u64) -> Result<Row, PassError> {
    match (bits, width, k) {
        (32, 1, 1) => Ok(Row { op: Alu::Insert16(1), bits, width }),
        _ => Err(refused(NirOp::InsertU16)),
    }
}

fn refused(op: NirOp) -> PassError {
    PassError::Refused { pass: "bi_emit_alu", shape: op.name() }
}

#[cfg(test)]
mod tests {
    use super::super::super::emit;
    use super::*;

    /// Every entry is a row emit.rs makes (one of [`super::super::emit::ROWS`]
    /// or [`super::super::emit::NIR_ROWS`]).
    #[test]
    fn every_entry_is_a_row_of_emit() {
        for x in ENTRIES.iter() {
            let made = emit::ROWS.iter().chain(emit::NIR_ROWS.iter()).any(|(r, _)| *r == x.row);
            assert!(made, "{} {:?}", x.op.name(), x.row);
        }
        for k in 0..2 {
            let x = row_of_extract_u16(32, 1, k).unwrap();
            assert!(emit::ROWS.iter().any(|(r, _)| *r == x), "{:?}", x);
            let x = row_of_extract_u8(32, 1, k).unwrap();
            assert!(emit::NIR_ROWS.iter().any(|(r, _)| *r == x), "{:?}", x);
        }
        let x = row_of_insert_u16(32, 1, 1).unwrap();
        assert!(emit::NIR_ROWS.iter().any(|(r, _)| *r == x), "{:?}", x);
    }

    /// An opcode, size or width with no row is refused by its name.
    #[test]
    fn no_row_is_a_refusal_by_name() {
        let r = |op, bits, width, src| row(op, bits, width, src);
        assert_eq!(r(NirOp::Fadd, 32, 1, 32).map(|x| x.op), Ok(Alu::Fadd));
        assert_eq!(r(NirOp::Fsin, 32, 1, 32).map(|x| x.op), Ok(Alu::Fsin));
        assert_eq!(r(NirOp::Fsin, 16, 1, 16), Err(PassError::Refused { pass: "bi_emit_alu", shape: "fsin" }));
        assert_eq!(r(NirOp::Fadd, 16, 2, 16).map(|x| x.op), Ok(Alu::Fadd));
        assert_eq!(r(NirOp::Fadd, 16, 3, 16), Err(PassError::Refused { pass: "bi_emit_alu", shape: "fadd" }));
        assert_eq!(r(NirOp::Ior, 16, 1, 16).map(|x| x.op), Ok(Alu::Ior));
        assert_eq!(r(NirOp::Ior, 16, 2, 16).map(|x| x.op), Ok(Alu::Ior));
        assert_eq!(r(NirOp::Iand, 16, 2, 16).map(|x| x.op), Ok(Alu::Iand));
        assert_eq!(r(NirOp::Ixor, 16, 2, 16), Err(PassError::Refused { pass: "bi_emit_alu", shape: "ixor" }));
        assert_eq!(r(NirOp::Fadd, 32, 2, 32), Err(PassError::Refused { pass: "bi_emit_alu", shape: "fadd" }));
        assert_eq!(r(NirOp::U2u32, 32, 1, 16).map(|x| x.op), Ok(Alu::U2u32));
        assert_eq!(r(NirOp::U2u32, 32, 1, 32), Err(PassError::Refused { pass: "bi_emit_alu", shape: "u2u32" }));
        assert_eq!(r(NirOp::F2i16, 16, 1, 32).map(|x| x.op), Ok(Alu::F2i));
        assert_eq!(r(NirOp::F2i16, 16, 1, 16), Err(PassError::Refused { pass: "bi_emit_alu", shape: "f2i16" }));
        assert_eq!(r(NirOp::U2f32, 32, 1, 16).map(|x| x.op), Ok(Alu::U2f32));
        assert_eq!(r(NirOp::U2f32, 32, 1, 32).map(|x| x.op), Ok(Alu::U2f));
        assert_eq!(row_of_extract_u16(32, 1, 1).map(|x| x.op), Ok(Alu::Extract16(1)));
        assert!(row_of_extract_u16(32, 1, 2).is_err());
        assert_eq!(row_of_extract_u8(32, 1, 3), Err(PassError::Refused { pass: "bi_emit_alu", shape: "extract_u8" }));
        assert_eq!(row_of_insert_u16(32, 1, 0), Err(PassError::Refused { pass: "bi_emit_alu", shape: "insert_u16" }));
    }
}
