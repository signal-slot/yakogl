// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2021-2022 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/valhall/va_pack.c
// Upstream-Copyright: Copyright (C) 2020-2025 Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2025-2026 Arm Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Packing: the allocated, flow-annotated BIR into 64-bit words, through the
//! ISA table's encoder ([`super::isa::encode`]), which decodes every word it
//! writes again and refuses what would read back as anything else.
//!
//! Each op's operands are set by name, every one of them: an operand the
//! packer does not name is refused ([`super::Defect::OperandUnset`]), so no
//! default of the generated table (named unmeasured there) reaches a word.
//! The values are `va_pack_instr`'s (va_pack.c:850-1087) for these ops.

use super::bir::{flow, Idx, Ins, LodMode, Op, Prog, Special, Src, Swz, TexDim};
use super::fau::{fau_page, select_fau_page, FAU_MAX_WORDS, FAU_PAGE_WORDS};
use super::isa::{self, Instr, Op as IsaOp};
use super::{Defect, MaliError};

/// `va_pack_src` (va_pack.c:127-143) and `va_pack_fau_64` (:112-125): a
/// register with its last-use bit, a uniform (`0x80 | word` within its FAU
/// page, which [`tail`] names), a table entry (`0xC0 | i`) or a special
/// value (`0xC0 | (32 + 2 * entry + half)`, valhall/ISA.xml:87-111).
fn src_byte(s: &Src) -> Result<u32, MaliError> {
    Ok(match s.idx {
        Idx::Reg(r) if r < 64 => r as u32 | (s.discard as u32) << 6,
        Idx::Uniform(w) if (w as usize) < FAU_MAX_WORDS => 0x80 | (w as usize % FAU_PAGE_WORDS) as u32,
        Idx::Lut(i) if i < 32 => 0xc0 | i as u32,
        Idx::Special(Special::AtestDatum, hi) => 0xc0 | (32 + 2 * 5 + hi as u32),
        Idx::Special(Special::BlendDescriptor(rt), hi) if rt < 8 => 0xc0 | (32 + 2 * (8 + rt as u32) + hi as u32),
        /* page 3, entry 15 ([`tail`] names the page) */
        Idx::Special(Special::ProgramCounter, hi) => 0xc0 | (32 + 2 * 15 + hi as u32),
        /* page 3, entry 1 (assembler-cases.txt:5, `MOV.i32 r1, lane_id.w0`) */
        Idx::Special(Special::LaneId, hi) => 0xc0 | (32 + 2 + hi as u32),
        /* page 1, entry 1 (`VA_FAU_SPECIAL_PAGE_1_THREAD_LOCAL_POINTER`) */
        Idx::Special(Special::ThreadLocalPointer, hi) => 0xc0 | (32 + 2 + hi as u32),
        _ => return Err(MaliError::Defect(Defect::Operand)),
    })
}

fn reg(i: Idx) -> Result<u32, MaliError> {
    match i {
        Idx::Reg(r) if r < 64 => Ok(r as u32),
        _ => Err(MaliError::Defect(Defect::Operand)),
    }
}

/// `va_pack_wrmask` (va_pack.c:145-158).
fn wrmask(s: Swz) -> Result<u32, MaliError> {
    match s {
        Swz::H00 => Ok(1),
        Swz::H11 => Ok(2),
        Swz::H01 => Ok(3),
        _ => Err(MaliError::Defect(Defect::Operand)),
    }
}

/// A source this packer writes with no swizzle field although its entry has
/// one: only the whole word.
fn whole(s: &Src) -> Result<(), MaliError> {
    if s.swz != Swz::H01 {
        return Err(MaliError::Defect(Defect::Operand));
    }
    Ok(())
}

/// `va_pack_widen_f32` (va_pack.c:214-227): none, h0, h1 (`widen_m`).
fn widen(s: Swz) -> Result<u32, MaliError> {
    match s {
        Swz::H01 => Ok(0),
        Swz::H00 => Ok(1),
        Swz::H11 => Ok(2),
        _ => Err(MaliError::Defect(Defect::Operand)),
    }
}

/// `va_pack_widen` of a 32-bit integer source (va_pack.c:310-327,
/// valhall/ISA.xml `widen_int_m`: none 0, h0 2, h1 3, b0..b3 4..7).
fn widen_int(s: Swz) -> Result<u32, MaliError> {
    match s {
        Swz::H01 => Ok(0),
        Swz::H00 => Ok(2),
        Swz::H11 => Ok(3),
        Swz::B0 => Ok(4),
        Swz::B1 => Ok(5),
        Swz::B2 => Ok(6),
        Swz::B3 => Ok(7),
        _ => Err(MaliError::Defect(Defect::Operand)),
    }
}

/// `va_pack_swizzle` of a 16-bit source (valhall/ISA.xml `swizzles_16_bit`:
/// h00 0, h10 1, h01 2, h11 3).
fn swz16(s: Swz) -> Result<u32, MaliError> {
    match s {
        Swz::H00 => Ok(0),
        Swz::H10 => Ok(1),
        Swz::H01 => Ok(2),
        Swz::H11 => Ok(3),
        _ => Err(MaliError::Defect(Defect::Operand)),
    }
}

/// A byte lane of a 32-bit source (`lanes` of an 8-bit shift source,
/// valhall/ISA.xml `shift_bitwise_i32_lanes_m`: b0..b3 4..7, as `widen_int`).
fn byte_lane(s: Swz) -> Result<u32, MaliError> {
    match s {
        Swz::B0 => Ok(4),
        Swz::B1 => Ok(5),
        Swz::B2 => Ok(6),
        Swz::B3 => Ok(7),
        _ => Err(MaliError::Defect(Defect::Operand)),
    }
}

/// A byte lane select (`MKVEC.v2i8`'s `lane0`/`lane1`, valhall/ISA.xml
/// `lane_8_bit`): b0..b3 0..3.
fn byte(s: Swz) -> Result<u32, MaliError> {
    match s {
        Swz::B0 => Ok(0),
        Swz::B1 => Ok(1),
        Swz::B2 => Ok(2),
        Swz::B3 => Ok(3),
        _ => Err(MaliError::Defect(Defect::Operand)),
    }
}

/// `va_pack_halfswizzle` (va_pack.c:354-393, valhall/ISA.xml
/// `half_swizzles_8_bit`): the two bytes `bMN` an 8-bit pair reads, `M +
/// 4 N`; `enum bi_swizzle` names `bMN` by its four bytes `MMNN`
/// (compiler.h:85-100).
fn halfswizzle(s: Swz) -> Result<u32, MaliError> {
    let (m, n) = match s {
        Swz::B0 => (0, 0),
        Swz::B1100 => (1, 0),
        Swz::B2200 => (2, 0),
        Swz::B3300 => (3, 0),
        Swz::B0011 => (0, 1),
        Swz::B1 => (1, 1),
        Swz::B2211 => (2, 1),
        Swz::B3311 => (3, 1),
        Swz::B0022 => (0, 2),
        Swz::B1122 => (1, 2),
        Swz::B2 => (2, 2),
        Swz::B3322 => (3, 2),
        Swz::B0033 => (0, 3),
        Swz::B1133 => (1, 3),
        Swz::B2233 => (2, 3),
        Swz::B3 => (3, 3),
        _ => return Err(MaliError::Defect(Defect::Operand)),
    };
    Ok(m + 4 * n)
}

/// `va_pack_widen` of an 8-bit source (va_pack.c:249-277, valhall/ISA.xml
/// `swizzles_8_bit`): b0123 0, b3210 1, b0101 2, b2323 3, b0000..b3333
/// 4..7, b2301 8, b1032 9, b0011 10, b2233 11.
fn widen8(s: Swz) -> Result<u32, MaliError> {
    match s {
        Swz::H01 => Ok(0),
        Swz::B3210 => Ok(1),
        Swz::H00 => Ok(2),
        Swz::H11 => Ok(3),
        Swz::B0 => Ok(4),
        Swz::B1 => Ok(5),
        Swz::B2 => Ok(6),
        Swz::B3 => Ok(7),
        Swz::H10 => Ok(8),
        Swz::B1032 => Ok(9),
        Swz::B0011 => Ok(10),
        Swz::B2233 => Ok(11),
        _ => Err(MaliError::Defect(Defect::Operand)),
    }
}

/// A 16-bit lane select (`MKVEC`'s `lane0`/`lane1`): h0 or h1.
fn lane(s: Swz) -> Result<u32, MaliError> {
    match s {
        Swz::H00 => Ok(0),
        Swz::H11 => Ok(1),
        _ => Err(MaliError::Defect(Defect::Operand)),
    }
}

/// `tex_lod_mode_m` computed_lod (BI_VA_LOD_MODE_COMPUTED_LOD).
const TEX_LOD_COMPUTED: u32 = 1;
/// `tex_lod_mode_m` none (BI_VA_LOD_MODE_ZERO_LOD: level 0).
const TEX_LOD_ZERO: u32 = 0;
/// `tex_lod_mode_m` explicit (BI_VA_LOD_MODE_EXPLICIT: the level in a
/// staging register; valhall/ISA.xml "LOD mode" value 4).
const TEX_LOD_EXPLICIT: u32 = 4;
/// `tex_lod_mode_m` computed_bias (BI_VA_LOD_MODE_COMPUTED_BIAS: the
/// derivatives' level plus the bias in a staging register; value 5).
const TEX_LOD_COMPUTED_BIAS: u32 = 5;
/// `tex_dimensionality_m` tex2d.
const TEX_DIM_2D: u32 = 1;
/// `tex_dimensionality_m` tex3d (`BI_DIMENSION_3D`).
const TEX_DIM_3D: u32 = 2;
/// `tex_dimensionality_m` cube (`BI_DIMENSION_CUBE`; the ISA's `Dimension`
/// enum is 1d, 2d, 3d, cube in order, valhall/ISA.xml:477-482).
const TEX_DIM_CUBE: u32 = 3;
/// `mux_cmpf_m` bit (`BI_MUX_BIT`).
const MUX_BIT: u32 = 3;

/// An instruction of the table being filled, every operand by name.
struct Fill {
    i: Instr,
    set: u32,
}

impl Fill {
    fn new(op: IsaOp) -> Fill {
        Fill { i: Instr { op, vals: [0; isa::MAX_OPERANDS], ignored: 0 }, set: 0 }
    }

    fn put(&mut self, name: &str, v: u32) -> Result<&mut Fill, MaliError> {
        let k = self.i.op.info().operands.iter().position(|o| o.name == name);
        let k = k.ok_or(MaliError::Defect(Defect::OperandName))?;
        self.i.vals[k] = v;
        self.set |= 1 << k;
        Ok(self)
    }

    fn done(self) -> Result<u64, MaliError> {
        let n = self.i.op.info().operands.len();
        if self.set != (1u32 << n) - 1 {
            return Err(MaliError::Defect(Defect::OperandUnset));
        }
        isa::encode(&self.i).map_err(|_| MaliError::Defect(Defect::Encode))
    }
}

/// The common tail: the FAU page (`va_select_fau_page`, va_pack.c:855: the
/// first FAU source's, page 1 for a uniform word past 63, page 3 for
/// `program_counter`, `VA_FAU_SPECIAL_PAGE_3_PROGRAM_COUNTER`,
/// va_pack.c:95-96, or `lane_id`; fau.rs `repair_fau` left no word of
/// another page) and the flow.
fn tail(f: &mut Fill, i: &Ins) -> Result<(), MaliError> {
    let page = select_fau_page(i);
    if i.srcs().iter().any(|s| matches!(fau_page(s.idx), Some(p) if p != page && !matches!(s.idx, Idx::Lut(_)))) {
        return Err(MaliError::Defect(Defect::Operand));
    }
    f.put("fau_page_index", page)?.put("flow", i.flow as u32)?;
    Ok(())
}

/// The destination of a one-register ALU op and its write mask.
fn alu_dest(f: &mut Fill, i: &Ins, width: &str) -> Result<(), MaliError> {
    f.put("dest_register_index", reg(i.dest[0].idx)?)?.put(width, wrmask(i.dest[0].swz)?)?;
    Ok(())
}

/// A float source: the byte, its widen, its negate and its abs.
fn fsrc(f: &mut Fill, i: &Ins, s: usize) -> Result<(), MaliError> {
    let x = &i.src[s];
    f.put(["src0", "src1", "src2"][s], src_byte(x)?)?;
    f.put(["widen0", "widen1", "widen2"][s], widen(x.swz)?)?;
    f.put(["neg0", "neg1", "neg2"][s], x.neg as u32)?;
    f.put(["abs0", "abs1", "abs2"][s], x.abs as u32)?;
    Ok(())
}

/// `va_pack_alu`'s check of each source against its entry (va_pack.c:
/// 627-687, through [`super::bir::src_info`], which equals valhall.c): a
/// negate or absolute value where the entry has neither `absneg` nor
/// `notted`, or a swizzle where it has no swizzle, widen, lane, lanes,
/// half-swizzle or combine, is `invalid_instruction`. Refused here, so a
/// modifier the op cannot hold is never dropped from a word (#4574: the
/// cube ops, which have no swizzle, took a widened fp16 constant).
fn check_sources(i: &Ins) -> Result<(), MaliError> {
    let first = super::bir::nr_staging_srcs(i.op);
    for s in first..first + super::bir::nr_srcs(i.op) {
        let (x, info) = (&i.src[s], super::bir::src_info(i.op, s));
        let modifier = info.absneg || info.notted;
        let select = info.swizzle || info.widen || info.lane || info.lanes || info.halfswizzle || info.combine;
        if ((x.neg || x.abs) && !modifier) || (x.swz != Swz::H01 && !select) {
            return Err(MaliError::Defect(Defect::Operand));
        }
    }
    Ok(())
}

/// One instruction (`va_pack_instr`); `branch` is a relative branch's
/// offset in instructions from the next one ([`branch_offset`]).
pub fn pack_one(i: &Ins, branch: i32) -> Result<u64, MaliError> {
    let mut f;
    match i.op {
        Op::Nop => {
            f = Fill::new(IsaOp::Nop);
            f.put("flow", i.flow as u32)?;
            return f.done();
        }
        Op::MovI32 => {
            f = Fill::new(IsaOp::MovI32);
            f.put("src0", src_byte(&i.src[0])?)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::IaddImmI32(imm) => {
            f = Fill::new(IsaOp::IaddImmI32);
            f.put("src0", src_byte(&i.src[0])?)?.put("imm1w", imm)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FmaF32 => {
            f = Fill::new(IsaOp::FmaF32);
            for s in 0..3 {
                fsrc(&mut f, i, s)?;
            }
            f.put("round", 0)?.put("clamp", i.clamp as u32)?;
            alu_dest(&mut f, i, "dest_width_narrow")?;
        }
        Op::FcmpOrF32 { cmpf, result } | Op::FcmpAndF32 { cmpf, result } => {
            f = Fill::new(if matches!(i.op, Op::FcmpOrF32 { .. }) { IsaOp::FcmpOrF32 } else { IsaOp::FcmpAndF32 });
            for s in 0..2 {
                fsrc(&mut f, i, s)?;
            }
            f.put("src2", src_byte(&i.src[2])?)?;
            f.put("cmpf", cmpf as u32)?.put("result_type", result as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FcmpOrV2f16 { cmpf, result } => {
            f = Fill::new(IsaOp::FcmpOrV2f16);
            for s in 0..2 {
                let x = &i.src[s];
                f.put(["src0", "src1"][s], src_byte(x)?)?;
                f.put(["swz0", "swz1"][s], swz16(x.swz)?)?;
                f.put(["neg0", "neg1"][s], x.neg as u32)?;
                f.put(["abs0", "abs1"][s], x.abs as u32)?;
            }
            f.put("src2", src_byte(&i.src[2])?)?;
            f.put("cmpf", cmpf as u32)?.put("result_type", result as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::IcmpOrV2u16 { cmpf, result } => {
            f = Fill::new(IsaOp::IcmpOrV2u16);
            for s in 0..2 {
                f.put(["src0", "src1"][s], src_byte(&i.src[s])?)?.put(["swz0", "swz1"][s], swz16(i.src[s].swz)?)?;
            }
            f.put("src2", src_byte(&i.src[2])?)?;
            f.put("cmpf", cmpf as u32)?.put("result_type", result as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::IcmpOrS32 { cmpf, result }
        | Op::IcmpOrU32 { cmpf, result }
        | Op::IcmpAndS32 { cmpf, result }
        | Op::IcmpAndU32 { cmpf, result } => {
            f = Fill::new(match i.op {
                Op::IcmpOrS32 { .. } => IsaOp::IcmpOrS32,
                Op::IcmpOrU32 { .. } => IsaOp::IcmpOrU32,
                Op::IcmpAndS32 { .. } => IsaOp::IcmpAndS32,
                _ => IsaOp::IcmpAndU32,
            });
            for s in 0..2 {
                f.put(["src0", "src1"][s], src_byte(&i.src[s])?)?
                    .put(["widen0", "widen1"][s], widen_int(i.src[s].swz)?)?;
            }
            f.put("src2", src_byte(&i.src[2])?)?;
            f.put("cmpf", cmpf as u32)?.put("result_type", result as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::MuxI32 => {
            f = Fill::new(IsaOp::MuxI32);
            for s in 0..3 {
                f.put(["src0", "src1", "src2"][s], src_byte(&i.src[s])?)?;
            }
            /* `.int_zero` (BI_MUX_INT_ZERO, the Mux enum's default) */
            f.put("muxf", 1)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::MuxBitI32 => {
            f = Fill::new(IsaOp::MuxI32);
            for s in 0..3 {
                f.put(["src0", "src1", "src2"][s], src_byte(&i.src[s])?)?;
            }
            f.put("muxf", MUX_BIT)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        /* the cube transform (va_pack.c packs them as any three-source
         * op: the coordinates float sources with widen, negate and abs) */
        Op::Cubeface1 | Op::Cubeface2 => {
            f = Fill::new(if i.op == Op::Cubeface1 { IsaOp::Cubeface1 } else { IsaOp::Cubeface2 });
            for s in 0..3 {
                fsrc(&mut f, i, s)?;
            }
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::CubeSsel | Op::CubeTsel => {
            f = Fill::new(if i.op == Op::CubeSsel { IsaOp::CubeSsel } else { IsaOp::CubeTsel });
            for s in 0..2 {
                fsrc(&mut f, i, s)?;
            }
            /* the face index: a plain word (no modifier in the ISA) */
            f.put("src2", src_byte(&i.src[2])?)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::MuxV2i16 => {
            f = Fill::new(IsaOp::MuxV2i16);
            for s in 0..3 {
                f.put(["src0", "src1", "src2"][s], src_byte(&i.src[s])?)?;
                f.put(["swz0", "swz1", "swz2"][s], swz16(i.src[s].swz)?)?;
            }
            f.put("muxf", 1)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::CselU32 { cmpf } | Op::CselS32 { cmpf } => {
            f = Fill::new(if matches!(i.op, Op::CselU32 { .. }) { IsaOp::CselU32 } else { IsaOp::CselS32 });
            for s in 0..4 {
                f.put(["src0", "src1", "src2", "src3"][s], src_byte(&i.src[s])?)?;
            }
            f.put("cmpf", cmpf as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::CselV2u16 { cmpf } => {
            f = Fill::new(IsaOp::CselV2u16);
            for s in 0..4 {
                whole(&i.src[s])?;
                f.put(["src0", "src1", "src2", "src3"][s], src_byte(&i.src[s])?)?;
            }
            f.put("cmpf", cmpf as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::IabsS32 => {
            f = Fill::new(IsaOp::IabsS32);
            f.put("src0", src_byte(&i.src[0])?)?.put("widen0", widen_int(i.src[0].swz)?)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        /* `IMUL.i32` is the table's `IMUL.u32` encoding (datatype 0; Mesa's
         * ISA.xml names the same word `IMUL.i32`) */
        Op::ImulI32 => {
            f = Fill::new(IsaOp::ImulU32);
            for s in 0..2 {
                f.put(["src0", "src1"][s], src_byte(&i.src[s])?)?
                    .put(["widen0", "widen1"][s], widen_int(i.src[s].swz)?)?;
            }
            f.put("saturate", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::IsubS32 => {
            f = Fill::new(IsaOp::IsubS32);
            for s in 0..2 {
                f.put(["src0", "src1"][s], src_byte(&i.src[s])?)?
                    .put(["widen0", "widen1"][s], widen_int(i.src[s].swz)?)?;
            }
            f.put("saturate", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        /* valhall.c gives the source a widen, which Mesa packs; Arm's
         * description fixes `widen0` to none on v9-10 (isa-v9-v14.xml:
         * 20334, :17105 for S32_TO_F32), so a narrowed source (a table
         * constant's byte or half) is a gap, never read whole */
        Op::U32ToF32 => {
            f = Fill::new(IsaOp::U32ToF32);
            if i.src[0].swz != Swz::H01 {
                return Err(MaliError::ConvertWiden);
            }
            f.put("src0", src_byte(&i.src[0])?)?.put("round", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::F32ToU32 => {
            f = Fill::new(IsaOp::F32ToU32);
            f.put("src0", src_byte(&i.src[0])?)?;
            f.put("neg0", i.src[0].neg as u32)?.put("abs0", i.src[0].abs as u32)?;
            f.put("round", super::bir::Round::Rtz as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FroundF32 { round } => {
            f = Fill::new(IsaOp::FroundF32);
            fsrc(&mut f, i, 0)?;
            f.put("round", round as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FroundV2f16 { round } => {
            f = Fill::new(IsaOp::FroundV2f16);
            let x = &i.src[0];
            f.put("src0", src_byte(x)?)?.put("swz0", swz16(x.swz)?)?;
            f.put("neg0", x.neg as u32)?.put("abs0", x.abs as u32)?;
            f.put("round", round as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FrsqF32 => {
            f = Fill::new(IsaOp::FrsqF32);
            fsrc(&mut f, i, 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FsinTableU6 | Op::FcosTableU6 => {
            f = Fill::new(if matches!(i.op, Op::FsinTableU6) { IsaOp::FsinTableU6 } else { IsaOp::FcosTableU6 });
            f.put("src0", src_byte(&i.src[0])?)?.put("offset", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FlogdF32 => {
            f = Fill::new(IsaOp::FlogdF32);
            fsrc(&mut f, i, 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FrexpeF32 { log } => {
            f = Fill::new(IsaOp::FrexpeF32);
            f.put("src0", src_byte(&i.src[0])?)?.put("widen0", widen(i.src[0].swz)?)?;
            /* frexp_special_m: none 0, log 2 */
            f.put("special", if log { 2 } else { 0 })?.put("neg_result", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FaddLscaleF32 => {
            f = Fill::new(IsaOp::FaddLscaleF32);
            for s in 0..2 {
                fsrc(&mut f, i, s)?;
            }
            f.put("round", 0)?.put("clamp", 0)?.put("sticky", 0)?;
            alu_dest(&mut f, i, "dest_width_narrow")?;
        }
        Op::FmaRscaleF32 => {
            f = Fill::new(IsaOp::FmaRscaleF32);
            for s in 0..3 {
                let x = &i.src[s];
                f.put(["src0", "src1", "src2"][s], src_byte(x)?)?;
                f.put(["neg0", "neg1", "neg2"][s], x.neg as u32)?;
                f.put(["abs0", "abs1", "abs2"][s], x.abs as u32)?;
            }
            f.put("src3", src_byte(&i.src[3])?)?;
            f.put("special", 0)?.put("round", 0)?.put("clamp", i.clamp as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::LdexpF32 => {
            f = Fill::new(IsaOp::LdexpF32);
            let a = &i.src[0];
            f.put("src0", src_byte(a)?)?.put("neg0", a.neg as u32)?.put("abs0", a.abs as u32)?;
            f.put("src1", src_byte(&i.src[1])?)?.put("inf", 0)?.put("round", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FexpF32 => {
            f = Fill::new(IsaOp::FexpF32);
            let x = &i.src[1];
            f.put("src0", src_byte(&i.src[0])?)?.put("src1", src_byte(x)?)?;
            f.put("widen1", widen(x.swz)?)?.put("neg1", x.neg as u32)?.put("abs1", x.abs as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::F32ToS32 | Op::F32ToS32Rte => {
            f = Fill::new(IsaOp::F32ToS32);
            f.put("src0", src_byte(&i.src[0])?)?;
            f.put("neg0", i.src[0].neg as u32)?.put("abs0", i.src[0].abs as u32)?;
            f.put("round", if i.op == Op::F32ToS32 { super::bir::Round::Rtz } else { super::bir::Round::Rte } as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        /* as U32_TO_F32 */
        Op::S32ToF32 => {
            f = Fill::new(IsaOp::S32ToF32);
            if i.src[0].swz != Swz::H01 {
                return Err(MaliError::ConvertWiden);
            }
            f.put("src0", src_byte(&i.src[0])?)?.put("round", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::IaddS32 | Op::IaddU32Sat | Op::IaddU32 => {
            let sat = i.op == Op::IaddU32Sat;
            f = Fill::new(if i.op == Op::IaddS32 { IsaOp::IaddS32 } else { IsaOp::IaddU32 });
            for s in 0..2 {
                f.put(["src0", "src1"][s], src_byte(&i.src[s])?)?
                    .put(["widen0", "widen1"][s], widen_int(i.src[s].swz)?)?;
            }
            f.put("saturate", sat as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::S16ToS32 => {
            f = Fill::new(IsaOp::S16ToS32);
            f.put("src0", src_byte(&i.src[0])?)?.put("lane0", lane(i.src[0].swz)?)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::U16ToU32 => {
            f = Fill::new(IsaOp::U16ToU32);
            f.put("src0", src_byte(&i.src[0])?)?.put("lane0", lane(i.src[0].swz)?)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::U16ToF32 => {
            f = Fill::new(IsaOp::U16ToF32);
            f.put("src0", src_byte(&i.src[0])?)?.put("lane0", lane(i.src[0].swz)?)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::F16ToF32 => {
            f = Fill::new(IsaOp::F16ToF32);
            f.put("src0", src_byte(&i.src[0])?)?.put("lane0", lane(i.src[0].swz)?)?;
            f.put("neg0", i.src[0].neg as u32)?.put("abs0", i.src[0].abs as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::F16ToS32 => {
            f = Fill::new(IsaOp::F16ToS32);
            f.put("src0", src_byte(&i.src[0])?)?.put("lane0", lane(i.src[0].swz)?)?;
            f.put("neg0", i.src[0].neg as u32)?.put("abs0", i.src[0].abs as u32)?;
            f.put("round", super::bir::Round::Rtz as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::U8ToF32 | Op::U8ToU32 => {
            f = Fill::new(if i.op == Op::U8ToF32 { IsaOp::U8ToF32 } else { IsaOp::U8ToU32 });
            f.put("src0", src_byte(&i.src[0])?)?.put("lane0", byte(i.src[0].swz)?)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::V2u8ToV2u16 => {
            f = Fill::new(IsaOp::V2u8ToV2u16);
            f.put("src0", src_byte(&i.src[0])?)?.put("swz0", halfswizzle(i.src[0].swz)?)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FaddImmF32(imm) => {
            f = Fill::new(IsaOp::FaddImmF32);
            f.put("src0", src_byte(&i.src[0])?)?.put("imm1w", imm)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FaddImmV2f16(imm) => {
            f = Fill::new(IsaOp::FaddImmV2f16);
            f.put("src0", src_byte(&i.src[0])?)?.put("imm1w", imm)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FmaV2f16 => {
            f = Fill::new(IsaOp::FmaV2f16);
            for s in 0..3 {
                let x = &i.src[s];
                f.put(["src0", "src1", "src2"][s], src_byte(x)?)?;
                f.put(["swz0", "swz1", "swz2"][s], swz16(x.swz)?)?;
                f.put(["neg0", "neg1", "neg2"][s], x.neg as u32)?;
                f.put(["abs0", "abs1", "abs2"][s], x.abs as u32)?;
            }
            f.put("round", 0)?.put("clamp", i.clamp as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FaddV2f16 => {
            f = Fill::new(IsaOp::FaddV2f16);
            for s in 0..2 {
                let x = &i.src[s];
                f.put(["src0", "src1"][s], src_byte(x)?)?;
                f.put(["swz0", "swz1"][s], swz16(x.swz)?)?;
                f.put(["neg0", "neg1"][s], x.neg as u32)?;
                f.put(["abs0", "abs1"][s], x.abs as u32)?;
            }
            f.put("round", 0)?.put("clamp", i.clamp as u32)?.put("sticky", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FaddF32 => {
            f = Fill::new(IsaOp::FaddF32);
            for s in 0..2 {
                fsrc(&mut f, i, s)?;
            }
            f.put("round", 0)?.put("clamp", i.clamp as u32)?.put("sticky", 0)?;
            alu_dest(&mut f, i, "dest_width_narrow")?;
        }
        Op::FrcpF32 => {
            f = Fill::new(IsaOp::FrcpF32);
            fsrc(&mut f, i, 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        /* the fp16 forms read one lane of the source (`lane0`, no widen).
         * Mesa packs a high half as the 2-bit swizzle h11 (fsarith_77_
         * vtransc's `FRSQ.f16 r2, u2.w1.h11`, gm2_fsmisc_1's `FRSQ.f16 r0,
         * r0^.h11`: bits 28-29 set): the table's 1-bit `lane0` is bit 28,
         * bit 29 is set after the encoding ([`H11_HIGH_BIT`]) */
        Op::FrcpF16 | Op::FrsqF16 => {
            f = Fill::new(if i.op == Op::FrcpF16 { IsaOp::FrcpF16 } else { IsaOp::FrsqF16 });
            let x = &i.src[0];
            let lane = match x.swz {
                Swz::H00 => 0,
                Swz::H11 => 1,
                _ => return Err(MaliError::Defect(Defect::Operand)),
            };
            f.put("src0", src_byte(x)?)?.put("lane0", lane)?;
            f.put("neg0", x.neg as u32)?.put("abs0", x.abs as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FmaxF32 | Op::FminF32 => {
            f = Fill::new(if i.op == Op::FmaxF32 { IsaOp::FmaxF32 } else { IsaOp::FminF32 });
            for s in 0..2 {
                fsrc(&mut f, i, s)?;
            }
            /* sem 0: the .nan_suppress the BIR carries */
            f.put("sem", 0)?.put("clamp", i.clamp as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::FmaxV2f16 | Op::FminV2f16 => {
            f = Fill::new(if i.op == Op::FmaxV2f16 { IsaOp::FmaxV2f16 } else { IsaOp::FminV2f16 });
            for s in 0..2 {
                let x = &i.src[s];
                f.put(["src0", "src1"][s], src_byte(x)?)?;
                f.put(["swz0", "swz1"][s], swz16(x.swz)?)?;
                f.put(["neg0", "neg1"][s], x.neg as u32)?;
                f.put(["abs0", "abs1"][s], x.abs as u32)?;
            }
            /* sem 0: the .nan_suppress the BIR carries */
            f.put("sem", 0)?.put("clamp", i.clamp as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::V2f32ToV2f16 => {
            f = Fill::new(IsaOp::V2f32ToV2f16);
            for s in 0..2 {
                let x = &i.src[s];
                f.put(["src0", "src1"][s], src_byte(x)?)?;
                f.put(["neg0", "neg1"][s], x.neg as u32)?.put(["abs0", "abs1"][s], x.abs as u32)?;
            }
            /* the clamp a folded `fsat` left (a blend shader's constants) */
            f.put("round", 0)?.put("clamp", i.clamp as u32)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::MkvecV2i16 => {
            f = Fill::new(IsaOp::MkvecV2i16);
            for s in 0..2 {
                f.put(["src0", "src1"][s], src_byte(&i.src[s])?)?.put(["lane0", "lane1"][s], lane(i.src[s].swz)?)?;
            }
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::IaddV2u16 => {
            f = Fill::new(IsaOp::IaddV2u16);
            f.put("src0", src_byte(&i.src[0])?)?.put("swz0", swz16(i.src[0].swz)?)?;
            f.put("src1", src_byte(&i.src[1])?)?.put("swz1", swz16(i.src[1].swz)?)?;
            f.put("saturate", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::MkvecV2i8 => {
            f = Fill::new(IsaOp::MkvecV2i8);
            for s in 0..2 {
                f.put(["src0", "src1"][s], src_byte(&i.src[s])?)?.put(["lane0", "lane1"][s], byte(i.src[s].swz)?)?;
            }
            f.put("src2", src_byte(&i.src[2])?)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::ShaddxS64 => {
            f = Fill::new(IsaOp::ShaddS64);
            /* the offset's widen (valhall.c) is packed as none */
            whole(&i.src[1])?;
            f.put("src0", src_byte(&i.src[0])?)?.put("src1", src_byte(&i.src[1])?)?;
            f.put("shift", 0)?.put("widen1", 0)?.put("dest_register_index", reg(i.dest[0].idx)?)?;
        }
        Op::LdAttrImm { index, vecsize } => {
            f = Fill::new(IsaOp::LdAttrImm);
            f.put("attribute_table_index", 1)?.put("attribute_index", index as u32)?;
            /* register format f32 (va_pack_register_format), vecsize n - 1 */
            f.put("register_format", 2)?.put("vecsize", vecsize as u32 - 1)?;
            f.put("src0", src_byte(&i.src[0])?)?.put("src1", src_byte(&i.src[1])?)?;
            f.put("message_slot_index", i.slot as u32)?.put("staging_register_index", reg(i.dest[0].idx)?)?;
        }
        Op::LeaBufImm { table, index } => {
            f = Fill::new(IsaOp::LeaBufImm);
            f.put("buffer_table_index", table as u32)?.put("buffer_index", index as u32)?;
            f.put("src0", src_byte(&i.src[0])?)?;
            f.put("message_slot_index", i.slot as u32)?.put("staging_register_index", reg(i.dest[0].idx)?)?;
        }
        Op::StoreI32 { access } | Op::StoreI16 { access } => {
            f = Fill::new(if matches!(i.op, Op::StoreI16 { .. }) { IsaOp::StoreI16 } else { IsaOp::StoreI32 });
            /* the address pair, lo word; the data is the staging register */
            f.put("src0", src_byte(&i.src[1])?)?;
            f.put("access", if access == super::bir::Access::Istream { 1 } else { 2 })?;
            f.put("message_slot_index", i.slot as u32)?.put("staging_register_index", reg(i.src[0].idx)?)?;
            f.put("offset", 0)?;
            if matches!(i.op, Op::StoreI16 { .. }) {
                /* va_pack_store leaves the 16-bit lane 0 (the low half) */
                f.put("lane", 0)?;
            }
        }
        /* `va_pack_store` (va_pack.c:773-784): the address pair (a
         * register pair or the FAU pair, va_validate_register_pair), the
         * access, the byte offset */
        Op::StoreTls { bits, offset } => {
            f = Fill::new(match bits {
                16 => IsaOp::StoreI16,
                32 => IsaOp::StoreI32,
                48 => IsaOp::StoreI48,
                64 => IsaOp::StoreI64,
                96 => IsaOp::StoreI96,
                128 => IsaOp::StoreI128,
                _ => return Err(MaliError::Defect(Defect::Operand)),
            });
            f.put("src0", src_byte(&i.src[1])?)?.put("access", 3)?;
            f.put("message_slot_index", i.slot as u32)?.put("staging_register_index", reg(i.src[0].idx)?)?;
            f.put("offset", offset as i32 as u32)?;
            if bits == 16 {
                f.put("lane", 0)?;
            }
        }
        /* `va_pack_load` (va_pack.c:746-771): the identity lane of the
         * width, `.unsigned`, the byte offset, the address pair */
        Op::LoadTls { bits, offset } => {
            f = Fill::new(match bits {
                16 => IsaOp::LoadI16,
                32 => IsaOp::LoadI32,
                48 => IsaOp::LoadI48,
                64 => IsaOp::LoadI64,
                96 => IsaOp::LoadI96,
                128 => IsaOp::LoadI128,
                _ => return Err(MaliError::Defect(Defect::Operand)),
            });
            if bits <= 32 {
                /* lane h0 or w0; the extend the lane leaves (none) packs
                 * as the unsigned bit */
                f.put("lane", 0)?.put("extend", 2)?;
            }
            f.put("src0", src_byte(&i.src[0])?)?.put("access", 3)?;
            f.put("message_slot_index", i.slot as u32)?.put("staging_register_index", reg(i.dest[0].idx)?)?;
            f.put("offset", offset as i32 as u32)?;
        }
        Op::LdVarBufImmF32 { index, vecsize, .. } => {
            f = Fill::new(IsaOp::LdVarBufImmF32);
            /* centre, .store, source format f32. A flat load is the same
             * word with the format `src_flat32` (0): va_pack.c packs the
             * update and the sample as for any load (encoded `store` and
             * `center`, varyconst_117_uniidxf.expect.json's
             * `085c8008300000c0`), where the ISA's virtual rule reads a
             * flat format's update as `none` (encoded 1), so the table's
             * encoder, which reads its word back, cannot make it: the
             * field is cleared after the encode ([`pack_one`]'s tail) */
            f.put("sample_position", 0)?.put("update", 0)?.put("source_format", 2)?;
            f.put("offset", index as u32)?.put("vecsize", vecsize as u32 - 1)?;
            f.put("src0", src_byte(&i.src[0])?)?;
            f.put("message_slot_index", i.slot as u32)?.put("staging_register_index", reg(i.dest[0].idx)?)?;
        }
        Op::LdVarSpecialF32 { name, vecsize } => {
            f = Fill::new(IsaOp::LdVarSpecial);
            /* the name at the centre; the update is the one the varying
             * name implies (valhall ISA.xml: `.none` for `frag_z`, else
             * `.clobber`; the word's encoded update is the same) */
            let update = if name == super::bir::VaryingName::FragZ { 4 } else { 3 };
            f.put("varying_name", name as u32)?.put("update", update)?.put("sample_position", 0)?;
            f.put("vecsize", vecsize as u32 - 1)?.put("src0", src_byte(&i.src[0])?)?;
            f.put("message_slot_index", i.slot as u32)?.put("staging_register_index", reg(i.dest[0].idx)?)?;
        }
        Op::LdVarImmF32 { table, index, vecsize } => {
            f = Fill::new(IsaOp::LdVarImm);
            /* centre, .store, register format f32 */
            f.put("sample_position", 0)?.put("update", 0)?.put("register_format", 2)?;
            f.put("varying_table_index", table as u32)?.put("varying_index", index as u32)?;
            f.put("vecsize", vecsize as u32 - 1)?.put("src0", src_byte(&i.src[0])?)?;
            f.put("message_slot_index", i.slot as u32)?.put("staging_register_index", reg(i.dest[0].idx)?)?;
        }
        Op::Atest => {
            f = Fill::new(IsaOp::Atest);
            f.put("src0", src_byte(&i.src[0])?)?.put("src1", src_byte(&i.src[1])?)?;
            f.put("widen1", widen(i.src[1].swz)?)?.put("src2", src_byte(&i.src[2])?)?;
            f.put("staging_register_index", reg(i.dest[0].idx)?)?;
        }
        Op::ZsEmit { z, s } => {
            f = Fill::new(IsaOp::ZsEmit);
            /* depth, stencil, coverage; the modifiers (va_pack.c:590-595) */
            f.put("src0", src_byte(&i.src[0])?)?.put("src1", src_byte(&i.src[1])?)?;
            f.put("src2", src_byte(&i.src[2])?)?;
            f.put("z", z as u32)?.put("stencil", s as u32)?;
            f.put("staging_register_index", reg(i.dest[0].idx)?)?;
        }
        Op::Blend { fmt, .. } => {
            f = Fill::new(IsaOp::Blend);
            /* the descriptor's low word; the coverage as a bare register,
             * without its last-use bit (`va_pack_reg`, va_pack.c:1011-1012);
             * the register format ([`RegFmt::code`]) */
            f.put("src0", src_byte(&i.src[2])?)?.put("src2", reg(i.src[1].idx)?)?;
            f.put("register_format", fmt.code())?.put("message_slot_index", i.slot as u32)?;
            /* `target`: the bytes a BLEND without `.end` skips ([`branch_offset`]) */
            let skip = branch.checked_mul(8).ok_or(MaliError::Defect(Defect::Operand))? as u32;
            f.put("staging_register_index", reg(i.src[0].idx)?)?.put("offset", skip)?;
        }
        Op::BranchzI { eq } => {
            f = Fill::new(IsaOp::Jump);
            /* .eq (not) or .ne, absolute, no lane combine (va_pack.c:493-505) */
            whole(&i.src[0])?;
            f.put("src0", src_byte(&i.src[0])?)?.put("src1", src_byte(&i.src[1])?)?;
            f.put("not", eq as u32)?.put("combine", 0)?.put("address_mode", 1)?.put("conservative", 0)?;
        }
        Op::LshiftAndI32
        | Op::LshiftOrI32
        | Op::LshiftXorI32
        | Op::RshiftAndI32
        | Op::RshiftOrI32
        | Op::ArshiftOrI32 => {
            f = Fill::new(match i.op {
                Op::LshiftAndI32 => IsaOp::LshiftAndI32,
                Op::LshiftOrI32 => IsaOp::LshiftOrI32,
                Op::LshiftXorI32 => IsaOp::LshiftXorI32,
                Op::RshiftOrI32 => IsaOp::RshiftOrI32,
                Op::ArshiftOrI32 => IsaOp::ArshiftOrI32,
                _ => IsaOp::RshiftAndI32,
            });
            /* BIR (value, mask or or-value, shift) as Valhall (src0, src2,
             * src1): `va_swap_12`; the shift a byte lane of its source */
            f.put("src0", src_byte(&i.src[0])?)?.put("widen0", widen_int(i.src[0].swz)?)?;
            /* `bi_not` of the mask or or-value (`nir_op_inot`) */
            f.put("src2", src_byte(&i.src[1])?)?.put("not2", u32::from(i.src[1].neg))?;
            f.put("src1", src_byte(&i.src[2])?)?.put("lanes1", byte_lane(i.src[2].swz)?)?;
            f.put("not_result", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::LshiftAndV2i16 | Op::LshiftOrV2i16 | Op::LshiftXorV2i16 => {
            f = Fill::new(match i.op {
                Op::LshiftAndV2i16 => IsaOp::LshiftAndV2i16,
                Op::LshiftOrV2i16 => IsaOp::LshiftOrV2i16,
                _ => IsaOp::LshiftXorV2i16,
            });
            /* as the 32-bit form (`va_swap_12`), the value's halves its
             * `swz0` (`swiz_int_m`: h00 0, h10 1, h01 2, h11 3), the shift
             * a byte pair (`shift_bitwise_i16_lanes_m`: b00 4, as the
             * 32-bit b0) */
            f.put("src0", src_byte(&i.src[0])?)?.put("swz0", swz16(i.src[0].swz)?)?;
            /* `bi_not` of the or-value (a 16-bit `nir_op_inot`, emit.rs) */
            f.put("src2", src_byte(&i.src[1])?)?.put("not2", u32::from(i.src[1].neg))?;
            f.put("src1", src_byte(&i.src[2])?)?.put("lanes1", byte_lane(i.src[2].swz)?)?;
            f.put("not_result", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::LshiftOrV4i8 => {
            f = Fill::new(IsaOp::LshiftOrV4i8);
            /* as the 16-bit form (`va_swap_12`): the value's bytes its
             * `lanes0` (an 8-bit widen), the or-value read whole, the
             * shift a byte lane */
            whole(&i.src[1])?;
            f.put("src0", src_byte(&i.src[0])?)?.put("lanes0", widen8(i.src[0].swz)?)?;
            f.put("src2", src_byte(&i.src[1])?)?.put("not2", u32::from(i.src[1].neg))?;
            f.put("src1", src_byte(&i.src[2])?)?.put("lanes1", byte_lane(i.src[2].swz)?)?;
            f.put("not_result", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::Clper => {
            f = Fill::new(IsaOp::Clper);
            /* `.subgroup4.xor` (clper_subgroup_size_m 1, clper_lane_op_m 1),
             * an inactive lane reads 0; the lane a byte of its source */
            f.put("src0", src_byte(&i.src[0])?)?.put("src1", src_byte(&i.src[1])?)?;
            f.put("lanes1", byte_lane(i.src[1].swz)?)?.put("lane_op", 1)?.put("subgroup", 1)?;
            f.put("inactive_result", 0)?;
            alu_dest(&mut f, i, "dest_width")?;
        }
        Op::LdPka { words, half } => {
            /* `va_pack_load` (va_pack.c:746-769): the address at bit 0, the
             * mode descriptor at bit 8, the memory access `.none` (0); the
             * width's opcode carries the register count, lane and extend */
            f = Fill::new(match (words, half) {
                (1, true) => IsaOp::LdPkaI16,
                (1, false) => IsaOp::LdPkaI32,
                /* six bytes (a mediump vec3 array element,
                 * deqp_uniarray_dyn_vec3_fs) */
                (2, true) => IsaOp::LdPkaI48,
                (2, false) => IsaOp::LdPkaI64,
                (3, false) => IsaOp::LdPkaI96,
                (4, false) => IsaOp::LdPkaI128,
                _ => return Err(MaliError::Defect(Defect::Operand)),
            });
            if words == 1 {
                /* the low half (`va_pack_load`'s `lane` of a 16-bit load is
                 * the destination's half, h0) or the whole word of a 32-bit
                 * one, no extension (`none`, which the opcode encodes as its
                 * compressed 1; case108_uniidx's `LD_PKA.i16.unsigned`,
                 * uniarray_highp's `LD_PKA.i32.unsigned`) */
                f.put("lane", 0)?.put("extend", 2)?;
            }
            f.put("src0", src_byte(&i.src[0])?)?.put("src1", src_byte(&i.src[1])?)?.put("access", 0)?;
            f.put("message_slot_index", i.slot as u32)?.put("staging_register_index", reg(i.dest[0].idx)?)?;
        }
        Op::LdTile { vecsize, f16 } => {
            f = Fill::new(IsaOp::LdTile);
            /* the pixel indices, the coverage, the conversion; register
             * format f16 (3) or f32 (2), colour (not z_stencil) */
            f.put("src0", src_byte(&i.src[0])?)?.put("src1", src_byte(&i.src[1])?)?;
            f.put("src2", src_byte(&i.src[2])?)?;
            f.put("register_format", if f16 { 3 } else { 2 })?.put("vecsize", vecsize as u32 - 1)?;
            f.put("z_stencil", 0)?.put("message_slot_index", i.slot as u32)?;
            f.put("staging_register_index", reg(i.dest[0].idx)?)?;
        }
        Op::Branchz { eq, .. } => {
            f = Fill::new(IsaOp::Branch);
            /* the source's half as the lane combine (`<src combine>`: the
             * widen of its swizzle, va_pack.c:680-684: none, h0, h1), `.eq`
             * as `not`, the offset in bytes (the field holds it in
             * instructions, 27 bits signed) */
            f.put("src0", src_byte(&i.src[0])?)?.put("combine", widen(i.src[0].swz)?)?;
            f.put("not", eq as u32)?.put("conservative", 0)?;
            f.put("offset", branch.checked_mul(8).ok_or(MaliError::Defect(Defect::Operand))? as u32)?;
        }
        Op::Phi | Op::DiscardB32 => return Err(MaliError::Defect(Defect::PseudoOp)),
        /* two float sources with their modifiers and widens, the condition;
         * no destination (va_pack.c packs it as any ALU op) */
        Op::DiscardF32 { cmpf } => {
            f = Fill::new(IsaOp::DiscardF32);
            for s in 0..2 {
                fsrc(&mut f, i, s)?;
            }
            f.put("cmpf", cmpf as u32)?;
        }
        /* `TEX_FETCH`: the fields of TEX_SINGLE without a level mode, a
         * compare or a skip bit (va_pack.c:1052-1077) */
        Op::TexSingle { mask, f16, lod: LodMode::Fetch, dim, .. } => {
            f = Fill::new(IsaOp::TexFetch);
            let dim = match dim {
                TexDim::D2 | TexDim::D2Array | TexDim::D2Ms => TEX_DIM_2D,
                TexDim::D3 => TEX_DIM_3D,
                TexDim::Cube => TEX_DIM_CUBE,
            };
            let array = matches!(i.op, Op::TexSingle { dim: TexDim::D2Array, .. }) as u32;
            /* a multisampled fetch: the sample index in the offset word */
            let offset = matches!(i.op, Op::TexSingle { dim: TexDim::D2Ms, .. }) as u32;
            f.put("src0", src_byte(&i.src[1])?)?;
            f.put("array_enable", array)?.put("texel_offset", offset)?.put("wide_indices", 0)?;
            f.put("dimensionality", dim)?.put("write_mask", mask as u32)?;
            f.put("register_width", if f16 { 0 } else { 1 })?.put("skip", 0)?;
            f.put("message_slot_index", i.slot as u32)?;
            f.put("staging_register_index", reg(i.src[0].idx)?)?;
            f.put("staging_register_write_index", reg(i.dest[0].idx)?)?;
        }
        Op::TexSingle { mask, f16, skip, lod, dim, shadow, .. } => {
            f = Fill::new(IsaOp::TexSingle);
            /* the handle pair (`va_pack_src` of source 1, its register
             * pair after va_lower_split_64bit), the look-up of every
             * channel at the LOD mode and the texture's dimension, no
             * array, offset or wide indices, the compare of a shadow
             * sampler's (va_pack.c:1052-1077 with pan_nir_lower_tex.c's
             * flags; fsarith_218_shadowcmp.expect.json's `.shadow`) */
            let lod = match lod {
                LodMode::Computed => TEX_LOD_COMPUTED,
                LodMode::Zero => TEX_LOD_ZERO,
                LodMode::Explicit => TEX_LOD_EXPLICIT,
                LodMode::ComputedBias => TEX_LOD_COMPUTED_BIAS,
                LodMode::Fetch => return Err(MaliError::Defect(Defect::Operand)),
            };
            let dim = match dim {
                TexDim::D2 | TexDim::D2Array => TEX_DIM_2D,
                TexDim::D3 => TEX_DIM_3D,
                TexDim::Cube => TEX_DIM_CUBE,
                /* a multisampled texture is only fetched (`txf_ms`) */
                TexDim::D2Ms => return Err(MaliError::Defect(Defect::Operand)),
            };
            let array = matches!(i.op, Op::TexSingle { dim: TexDim::D2Array, .. }) as u32;
            f.put("src0", src_byte(&i.src[1])?)?;
            f.put("array_enable", array)?.put("texel_offset", 0)?.put("compare_enable", shadow as u32)?;
            f.put("wide_indices", 0)?.put("lod_mode", lod)?;
            f.put("dimensionality", dim)?.put("write_mask", mask as u32)?;
            f.put("register_width", if f16 { 0 } else { 1 })?.put("skip", skip as u32)?;
            f.put("message_slot_index", i.slot as u32)?;
            f.put("staging_register_index", reg(i.src[0].idx)?)?;
            f.put("staging_register_write_index", reg(i.dest[0].idx)?)?;
        }
        Op::Collect | Op::Split => return Err(MaliError::Defect(Defect::Vector)),
        Op::FabsnegF32 | Op::FabsnegV2f16 | Op::FclampF32 | Op::FclampV2f16 => {
            return Err(MaliError::Defect(Defect::PseudoOp))
        }
        /* `bi_lower_mkvec_swz` lowers them, on the shader NIR path only */
        Op::SwzV2i16 | Op::SwzV4i8 | Op::MkvecV4i8 => return Err(MaliError::Defect(Defect::PseudoOp)),
    }
    /* after the match, which refuses the pseudo-ops by name */
    check_sources(i)?;
    tail(&mut f, i)?;
    let w = f.done()?;
    Ok(match i.op {
        Op::LdVarBufImmF32 { flat: true, .. } => w & !LD_VAR_BUF_SOURCE_FORMAT,
        Op::FrcpF16 | Op::FrsqF16 if i.src[0].swz == Swz::H11 => w | H11_HIGH_BIT,
        _ => w,
    })
}

/// The high bit of the `FRCP.f16` / `FRSQ.f16` source's 2-bit swizzle
/// (bit 29; `lane0`, bit 28, is the low one): `h11` sets both (va_pack.c's
/// `va_pack_alu` of a 16-bit source swizzle).
const H11_HIGH_BIT: u64 = 1 << 29;

/// `LD_VAR_BUF_IMM`'s `source_format` field (bits 24-25; `src_flat32` is 0).
const LD_VAR_BUF_SOURCE_FORMAT: u64 = 3 << 24;

/// `va_lower_blend` (va_pack.c:1172-1202): after each BLEND, the blend
/// shader's link register r48 and the branch to the blend shader the
/// descriptor's high word names, taken when it is not zero. After the
/// BLEND that ends the shader `r48 = 0` (return to nothing); after any
/// other `r48 = program_counter + 8`, the instruction after the branch, and
/// the BLEND itself skips the two (its `target`, [`BLEND_SKIP`]), as a
/// fixed-function BLEND without `.end` branches by it (ISA.xml:1745-1752;
/// fsout_55_es3mrt.expect.json).
pub fn lower_blend(p: &mut Prog<'_>) -> Result<(), MaliError> {
    let mut k = 0;
    while k < p.n {
        let i = p.ins[k];
        if let Op::Blend { .. } = i.op {
            let link = if i.flow == flow::END {
                Ins::new(Op::IaddImmI32(0), &[i.dest[0]], &[Src::of(Idx::Lut(0))])
            } else {
                Ins::new(Op::IaddImmI32(8), &[i.dest[0]], &[Src::of(Idx::Special(Special::ProgramCounter, false))])
            };
            let call = Ins::new(Op::BranchzI { eq: true }, &[], &[Src::of(Idx::Lut(0)), i.src[3]]);
            /* bi_after_instr(I) (va_pack.c:1182): in the BLEND's own
             * block, also when the BLEND ends it */
            p.insert_after(k, link)?;
            p.insert_after(k + 1, call)?;
            k += 2;
        }
        k += 1;
    }
    Ok(())
}

/// `va_lower_branch_target` (va_pack.c:1104-1158) for the branch at `k`:
/// the instructions from the one after it to the start of its target
/// block (an empty target starts where the next block does), as the
/// offset is relative to the next instruction. A BLEND that [`lower_blend`]
/// gave a return stub (`r48 = program_counter + 8`: not the last) skips the
/// stub's two instructions (`branch_offset = prolog_length`,
/// va_pack.c:1199-1200); 0 for any other op.
fn branch_offset(p: &Prog<'_>, k: usize) -> i32 {
    match p.ins[k].op {
        Op::Branchz { target, .. } => p.block_start(target) as i32 - k as i32 - 1,
        Op::Blend { .. } => {
            let pc = Idx::Special(Special::ProgramCounter, false);
            let stub = p.as_slice().get(k + 1).is_some_and(|n| matches!(n.op, Op::IaddImmI32(_)) && n.src[0].idx == pc);
            if stub {
                2
            } else {
                0
            }
        }
        _ => 0,
    }
}

/// The words [`pack`] writes for `p`: its instructions, then zeros up to
/// the next multiple of 128 bytes past 16 more (`bi_pack_valhall`,
/// va_pack.c:1225-1239); none for an empty program.
pub fn padded_words(p: &Prog<'_>) -> usize {
    if p.n == 0 {
        return 0;
    }
    (p.n * 8 + 16).div_ceil(128) * 128 / 8
}

/// The bytes of a program: its words, then zeros up to the next multiple of
/// 128 bytes past 16 more (`bi_pack_valhall`, va_pack.c:1225-1239); an
/// empty program stays empty. Returns the words written, padding included
/// ([`padded_words`]); `out` must hold them.
pub fn pack(p: &Prog<'_>, out: &mut [u64]) -> Result<usize, MaliError> {
    if p.n == 0 {
        return Ok(0);
    }
    let padded = padded_words(p);
    if padded > out.len() {
        return Err(MaliError::Defect(Defect::CodeBuffer));
    }
    for (k, i) in p.as_slice().iter().enumerate() {
        out[k] = pack_one(i, branch_offset(p, k))?;
    }
    /* the last word is the `.end` instruction or, in a fragment shader, the
     * blend-shader call after it: neither packs to zero, so a program's end
     * is its last non-zero word (the padding is zeroes, and a program of
     * zeroes is an encoding fault, va_pack.c:1225-1239) */
    if out[p.n - 1] == 0 {
        return Err(MaliError::Defect(Defect::ZeroLastWord));
    }
    for w in out[p.n..padded].iter_mut() {
        *w = 0;
    }
    Ok(padded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaderc::online::mali::bir::{Dest, RegFmt};

    fn r(n: u8) -> Src {
        Src::of(Idx::Reg(n))
    }

    fn last(n: u8) -> Src {
        Src { discard: true, ..r(n) }
    }

    fn lut(i: u8) -> Src {
        Src::of(Idx::Lut(i))
    }

    fn neg(s: Src) -> Src {
        Src { neg: true, ..s }
    }

    fn pack(op: Op, dest: u8, srcs: &[Src]) -> u64 {
        pack_one(&Ins::new(op, &[Dest { idx: Idx::Reg(dest), swz: Swz::H01 }], srcs), 0).unwrap()
    }

    /// The link and the call go after the BLEND in its block
    /// (`bi_after_instr(I)`, va_pack.c:1182), not into the block that
    /// follows.
    #[test]
    fn a_blend_ending_a_block_keeps_its_link_and_call_in_that_block() {
        let mut buf = vec![Ins::NOP; 8];
        let mut p = Prog::new(&mut buf);
        let blend = Op::Blend { sr_count: 4, fmt: RegFmt::F16 };
        p.push(Ins::new(blend, &[Dest { idx: Idx::Reg(48), swz: Swz::H01 }], &[r(0), r(60), lut(0), lut(1)]))
            .expect("room");
        p.cur = p.new_block().expect("room");
        p.push(Ins::new(Op::MovI32, &[Dest { idx: Idx::Reg(1), swz: Swz::H01 }], &[r(2)])).expect("room");
        lower_blend(&mut p).expect("lowers");
        let ops: Vec<Op> = p.as_slice().iter().map(|i| i.op).collect();
        assert_eq!(ops, [blend, Op::IaddImmI32(8), Op::BranchzI { eq: true }, Op::MovI32]);
        assert_eq!((p.block_start(0), p.block_end(0)), (0, 3));
        assert_eq!((p.block_start(1), p.block_end(1)), (3, 4));
    }

    /// The words are `fsarith_77_transc.expect.json`'s (docs/notes/
    /// mali-transcendentals.md, "Instruction by instruction"), Mesa 26.2.1.
    #[test]
    fn the_sin_and_cos_tables_are_byte_equal_to_mesa_26_2_1() {
        /* 4 FSIN_TABLE.u6 r2, r1 */
        assert_eq!(pack(Op::FsinTableU6, 2, &[r(1)]), 0x009cc20000040001);
        /* 5 FCOS_TABLE.u6 r1, r1^ */
        assert_eq!(pack(Op::FcosTableU6, 1, &[last(1)]), 0x009cc10000050041);
        /* 15, 16: the cos lane's pair */
        assert_eq!(pack(Op::FsinTableU6, 3, &[r(2)]), 0x009cc30000040002);
        assert_eq!(pack(Op::FcosTableU6, 2, &[last(2)]), 0x009cc20000050042);
    }

    /// `fsarith_int_div_es300.expect.json`'s `fs.fragment`, Mesa 26.2.1: a
    /// `uadd_sat` of a constant 1 (the table's `0x1000000`, byte 3).
    #[test]
    fn iadd_u32_saturate_is_byte_equal_to_mesa_26_2_1() {
        /* IADD.u32.saturate r4, r4^, 0x1000000.b3 */
        assert_eq!(pack(Op::IaddU32Sat, 4, &[last(4), lut(4).swz(Swz::B3)]), 0x00a0c4005c00c444);
    }

    /// `deqp_intval3_rsg_exp76_fs.expect.json`'s `fs.fragment`, Mesa
    /// 26.2.1: `ldexp(1.0, e)` of an int uniform.
    #[test]
    fn ldexp_is_byte_equal_to_mesa_26_2_1() {
        /* LDEXP.f32 r2, 0x3F800000, u2.w0 */
        assert_eq!(pack(Op::LdexpF32, 2, &[lut(16), Src::of(Idx::Uniform(4))]), 0x00a4c200000684d0);
    }

    /// `deqp_birlk_0d19987a92d9c6e7.expect.json`'s `fs.fragment`, Mesa
    /// 26.2.1: a 16-bit `bcsel_pan` of a pair on a whole word
    /// (`va_lower_isel`'s `bi_csel_from_mux`).
    #[test]
    fn csel_v2u16_is_byte_equal_to_mesa_26_2_1() {
        let eq = Op::CselV2u16 { cmpf: crate::shaderc::online::mali::bir::Cmpf::Eq };
        /* CSEL.v2u16.eq r10, r10^, 0x0, r0, r8 */
        assert_eq!(pack(eq, 10, &[last(10), lut(0), r(0), r(8)]), 0x0151ca000800c04a);
        /* CSEL.v2u16.eq r8, r8^, 0x0, r10^, r1 */
        assert_eq!(pack(eq, 8, &[last(8), lut(0), last(10), r(1)]), 0x0151c800014ac048);
        /* no source of it swizzles (valhall.c) */
        let i = Ins::new(eq, &[Dest { idx: Idx::Reg(1), swz: Swz::H01 }], &[r(1).swz(Swz::H00), lut(0), r(2), r(3)]);
        assert_eq!(pack_one(&i, 0), Err(MaliError::Defect(Defect::Operand)));
    }

    /// The two byte forms `bi_lower_mkvec_swz` makes on Valhall
    /// (bi_lower_mkvec_swz.c:131-166), which no reference holds: each word
    /// read back by the ISA's description (isa/, Arm's isa-v9-v14.xml),
    /// with the half swizzle and the 8-bit widen `va_pack_instr` packs
    /// (va_pack.c:249-277, :354-393, both at bit 36).
    #[test]
    fn the_byte_forms_read_back_as_the_isa_describes_them() {
        let text = |w: u64| {
            let mut s = std::string::String::new();
            crate::shaderc::online::mali::isa::describe_word(w, &mut s).expect("a Valhall word");
            s
        };
        let b0 = lut(0).swz(Swz::B0);
        for (swz, name) in [
            (Swz::B0, "b00"),
            (Swz::B1100, "b10"),
            (Swz::B0011, "b01"),
            (Swz::B2211, "b21"),
            (Swz::B0022, "b02"),
            (Swz::B1133, "b13"),
            (Swz::B2233, "b23"),
            (Swz::B3, "b33"),
        ] {
            let w = pack(Op::V2u8ToV2u16, 3, &[r(1).swz(swz)]);
            assert_eq!(text(w), std::format!("V2U8_TO_V2U16 r3, r1.{name}"));
        }
        for (swz, name) in [
            (Swz::B3210, ".b3210"),
            (Swz::B0, ".b0000"),
            (Swz::B3, ".b3333"),
            (Swz::B1032, ".b1032"),
            (Swz::B0011, ".b0011"),
            (Swz::B2233, ".b2233"),
        ] {
            let w = pack(Op::LshiftOrV4i8, 3, &[r(1).swz(swz), lut(0), b0]);
            assert_eq!(text(w), std::format!("LSHIFT_OR.v4i8 r3, r1{name}, 0x0.b00, 0x0"));
        }
        /* a half swizzle only (`b0022`) is no 8-bit widen */
        let i = Ins::new(
            Op::LshiftOrV4i8,
            &[Dest { idx: Idx::Reg(3), swz: Swz::H01 }],
            &[r(1).swz(Swz::B0022), lut(0), b0],
        );
        assert_eq!(pack_one(&i, 0), Err(MaliError::Defect(Defect::Operand)));
    }

    #[test]
    fn fma_rscale_is_byte_equal_to_mesa_26_2_1() {
        /* 6 FMA_RSCALE.f32 r3, r0, r0, 0x0.neg, 0xFFFFFFFF */
        assert_eq!(pack(Op::FmaRscaleF32, 3, &[r(0), r(0), neg(lut(0)), lut(1)]), 0x0160c304c1c00000);
        /* 17 */
        assert_eq!(pack(Op::FmaRscaleF32, 4, &[r(1), r(1), neg(lut(0)), lut(1)]), 0x0160c404c1c00101);
        /* 32 FMA_RSCALE.f32 r3, r3^, 0x3F800000, 0x0.neg, r4^ */
        assert_eq!(pack(Op::FmaRscaleF32, 3, &[last(3), lut(16), neg(lut(0)), last(4)]), 0x0160c30444c0d043);
    }

    #[test]
    fn the_log2_ops_are_byte_equal_to_mesa_26_2_1() {
        /* 23 FREXPE.f32.log r3, r2 */
        assert_eq!(pack(Op::FrexpeF32 { log: true }, 3, &[r(2)]), 0x0099c30002020002);
        /* 25 FADD_LSCALE.f32 r4, 0x3F800000.neg, r2 */
        assert_eq!(pack(Op::FaddLscaleF32, 4, &[neg(lut(16)), r(2)]), 0x00a4c440000902d0);
        /* 26 FLOGD.f32 r2, r2^ */
        assert_eq!(pack(Op::FlogdF32, 2, &[last(2)]), 0x009cc20000080042);
    }

    #[test]
    fn fexp_is_byte_equal_to_mesa_26_2_1() {
        /* 34 FEXP.f32 r3, r4^, r3^ */
        assert_eq!(pack(Op::FexpF32, 3, &[last(4), last(3)]), 0x00a4c30000084344);
    }

    fn lane_id() -> Src {
        Src::of(Idx::Special(Special::LaneId, false))
    }

    /// `word` is `op`'s in the ISA table and encodes back to itself.
    fn decodes_as(word: u64, op: IsaOp) {
        let d = isa::decode(word).unwrap();
        assert_eq!(d.op, op, "{word:016x}");
        assert_eq!(isa::encode(&d).unwrap(), word);
    }

    /// The words are `fsarith_138_deriv.expect.json`'s `fs.fragment`
    /// (docs/notes/mali-derivatives.md, sections 2 and 4), Mesa 26.2.1:
    /// the neighbour in Y (lane ^ 2, `0x3020100.b22`) and in X (lane ^ 1,
    /// `0x1000000.b33`), the last one with the helpers' `.discard`.
    #[test]
    fn the_clper_words_are_byte_equal_to_mesa_26_2_1() {
        let y = lut(8).swz(Swz::B2);
        let x = lut(4).swz(Swz::B3);
        /* 8 CLPER.i32.subgroup4.xor r3, r1, 0x3020100.b22 */
        assert_eq!(pack(Op::Clper, 3, &[r(1), y]), 0x00a0c311180fc801);
        /* 11 CLPER.i32.subgroup4.xor r3, r2, 0x3020100.b22 */
        assert_eq!(pack(Op::Clper, 3, &[r(2), y]), 0x00a0c311180fc802);
        /* 16 CLPER.i32.subgroup4.xor r4, r3, 0x1000000.b33 */
        assert_eq!(pack(Op::Clper, 4, &[r(3), x]), 0x00a0c4111c0fc403);
        /* 19 CLPER.i32.subgroup4.xor.discard r4, r0, 0x1000000.b33 */
        let mut i = Ins::new(Op::Clper, &[Dest { idx: Idx::Reg(4), swz: Swz::H01 }], &[r(0), x]);
        i.flow = flow::DISCARD;
        assert_eq!(pack_one(&i, 0).unwrap(), 0x68a0c4111c0fc400);
        for w in [0x00a0c311180fc801, 0x00a0c311180fc802, 0x00a0c4111c0fc403, 0x68a0c4111c0fc400] {
            decodes_as(w, IsaOp::Clper);
        }
    }

    /// The sign fixes and the Y mask (instructions 22-25 and 27): `lane_id`
    /// is byte 0xe2 on FAU page 3 (byte 7 = 0x06), with a half swizzle on
    /// the `v2i16` form; an instruction that reads no `lane_id` stays at
    /// page 0.
    #[test]
    fn the_lane_id_words_are_byte_equal_to_mesa_26_2_1() {
        let h00 = |s: Src| s.swz(Swz::H00);
        let y = lut(11).swz(Swz::B2);
        let x = lut(11).swz(Swz::B3);
        /* 22 LSHIFT_AND.i32 r4, lane_id.w0, 0x0.b00, r4^ */
        assert_eq!(pack(Op::LshiftAndI32, 4, &[lane_id(), last(4), lut(0).swz(Swz::B0)]), 0x06b4c4011044c0e2);
        /* 23 LSHIFT_XOR.v2i16 r1, r4.h00, 0xF0E0D0C.b22, r1^ */
        assert_eq!(pack(Op::LshiftXorV2i16, 1, &[h00(r(4)), last(1), y]), 0x00b5c1011a41cb04);
        /* 24 LSHIFT_XOR.v2i16 r2, r4^.h00, 0xF0E0D0C.b22, r2^ */
        assert_eq!(pack(Op::LshiftXorV2i16, 2, &[h00(last(4)), last(2), y]), 0x00b5c2011a42cb44);
        /* 25 LSHIFT_XOR.v2i16 r3, lane_id.w0.h00, 0xF0E0D0C.b33, r3^ */
        assert_eq!(pack(Op::LshiftXorV2i16, 3, &[h00(lane_id()), last(3), x]), 0x06b5c3011e43cbe2);
        /* 27 LSHIFT_XOR.v2i16 r0, lane_id.w0.h00, 0xF0E0D0C.b33, r0^ */
        assert_eq!(pack(Op::LshiftXorV2i16, 0, &[h00(lane_id()), last(0), x]), 0x06b5c0011e40cbe2);
        decodes_as(0x06b4c4011044c0e2, IsaOp::LshiftAndI32);
        for w in [0x00b5c1011a41cb04, 0x00b5c2011a42cb44, 0x06b5c3011e43cbe2, 0x06b5c0011e40cbe2] {
            decodes_as(w, IsaOp::LshiftXorV2i16);
        }
        /* page 0 without lane_id: the CLPER above and a 32-bit LSHIFT_XOR */
        let page = |w: u64| (w >> 57) & 3;
        assert_eq!(page(pack(Op::Clper, 3, &[r(1), lut(8).swz(Swz::B2)])), 0);
        assert_eq!(page(pack(Op::LshiftXorI32, 1, &[r(4), last(1), lut(11).swz(Swz::B2)])), 0);
        assert_eq!(page(pack(Op::LshiftXorI32, 1, &[lane_id(), last(1), lut(11).swz(Swz::B2)])), 3);
    }

    /// A modifier the op's entry has no field for is refused, never
    /// dropped (va_pack.c `invalid_instruction`): a half of the table on
    /// the cube ops (#4574), a negated move. A narrowed source of
    /// U32_TO_F32 or S32_TO_F32 is Mesa's word (a widen in valhall.c) that
    /// Arm's description fixes to none on v10: a gap by name.
    #[test]
    fn a_source_modifier_without_a_field_is_refused() {
        let one = |op: Op, srcs: &[Src]| pack_one(&Ins::new(op, &[Dest { idx: Idx::Reg(0), swz: Swz::H01 }], srcs), 0);
        let h1 = Src { swz: Swz::H11, ..lut(26) };
        let refused = Err(MaliError::Defect(Defect::Operand));
        assert_eq!(one(Op::Cubeface1, &[lut(16), r(1), h1]), refused);
        assert_eq!(one(Op::CubeSsel, &[h1, lut(16), r(2)]), refused);
        assert_eq!(one(Op::U32ToF32, &[Src { swz: Swz::H00, ..r(1) }]), Err(MaliError::ConvertWiden));
        assert_eq!(one(Op::S32ToF32, &[Src { swz: Swz::B0, ..lut(4) }]), Err(MaliError::ConvertWiden));
        assert_eq!(one(Op::MovI32, &[neg(r(1))]), refused);
        /* the same sources without the modifier pack */
        assert!(one(Op::Cubeface1, &[lut(16), r(1), lut(26)]).is_ok());
        assert!(one(Op::S32ToF32, &[r(1)]).is_ok());
    }
}
