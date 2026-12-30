// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! No fragment-shader `mul` or `mad` writes lane z or w: the ST row's
//! default compile (`vivante::profile::ChipProfile::fs_mul_zw_split`) and
//! the lane-z knob's mode 4 (`vivante::knobs_lane_z::LANE_Z_FS_ZW_SPLIT`) on
//! any row.
//!
//! The host studies of the STM32MP257F-DK's dEQP-GLES2 Fails (plan #443)
//! name one predicate for the DK-only ones: a fragment-shader `mul` or `mad`
//! whose destination writes lane z or w. Moving literals (the knob's modes
//! 1-3) does not touch such an instruction. Under mode 4 the compiler
//! computes those lanes in x and y of a register nothing else uses and
//! copies them into place. The board session dk-arith-mode3 (plan #443) ran
//! mode 4 against the literal arms on the DK: the split removed the
//! fragment arithmetic, colour-texture and interaction Fails, so the ST row
//! compiles this way by default (docs/notes/stm32mp257f-dk-lane-z.md 6.8;
//! since the ring-init flop reset it is there for speed only, 6.14). The
//! i.MX8MP's GC7000UL does not.
//!
//! [`split_zw_encoded`] runs over the encoded program, after allocation and
//! after the identity copies are dropped, so no later step can fold the copy
//! back into the multiply. `mul d.xyzw, a, b` becomes
//!
//! ```text
//! mul T.xy__, a.<zw of a's swizzle>, b.<zw of b's swizzle>
//! mul d.xy__, a, b
//! mov d.__zw, T.xxxy
//! ```
//!
//! The scratch result comes first: a source may be `d` itself, and it is
//! read whole before any lane of `d` is written. One lane (z or w alone) is
//! computed in `T.x`; an instruction that wrote only z and w loses its
//! second line. Every other field of the instruction (type, saturate,
//! rounding, the source modifiers, an immediate source) is carried as it
//! was. The copy is an untyped `mov`, as selection's own copies are
//! (`select::legal_copy`). `T` is one register for the whole program, the
//! first above the allocator's count: it is dead after each copy.
//!
//! Pinned in tests/vivante_lane_z_zw_split.rs (the knob) and
//! tests/vivante_st_zw_split_default.rs (the ST default).

use super::super::arena::Arena;
use super::alloc::AllocError;
use super::build::{Builder, Dst, Src, RGROUP_TEMP};
use super::isa::Instr;

/// Lanes z and w of a write mask.
const ZW: u8 = 0xc;

/// The lanes of z and w an instruction of the split's kind writes: non-zero
/// for a `mul` or a `mad` with a used destination whose mask includes z or
/// w, zero for anything else.
pub fn zw_written(ins: &Instr) -> u8 {
    let name = ins.op().name;
    if (name != "mul" && name != "mad") || ins.get("DST_USE") == Some(0) {
        return 0;
    }
    ins.dst().map_or(0, |d| d.write_mask & ZW)
}

fn set(ins: &mut Instr, name: &str, v: u32) -> Result<(), AllocError> {
    let pos = ins
        .op()
        .fields
        .iter()
        .position(|f| f.name == name)
        .ok_or(AllocError::BadOperand("a mul or mad without the field the z/w split writes"))?;
    ins.vals[pos] = v;
    Ok(())
}

/// The 14-bit `DST` field (`build::Dst`): addressing mode, register, mask.
fn dst_bits(d: Dst) -> u32 {
    (d.amode as u32 & 7) | ((d.reg as u32 & 0x7f) << 3) | ((d.write_mask as u32 & 0xf) << 10)
}

/// How many instructions `ins` becomes: 1 when it is not of the split's
/// kind, 2 when it wrote z and w alone, 3 otherwise.
fn lines_of(i: usize, ins: &Instr, pick: &dyn Fn(usize, &Instr) -> bool) -> usize {
    match (zw_written(ins), ins.dst()) {
        (_, _) if !pick(i, ins) => 1,
        (0, _) | (_, None) => 1,
        (_, Some(d)) if d.write_mask & !ZW == 0 => 2,
        _ => 3,
    }
}

/// The up to three instructions `ins` becomes, and how many: itself alone
/// when it is not of the split's kind.
fn expand(
    i: usize,
    ins: Instr,
    tmp: u8,
    pick: &dyn Fn(usize, &Instr) -> bool,
) -> Result<([Instr; 3], usize), AllocError> {
    let zw = zw_written(&ins);
    if zw == 0 || !pick(i, &ins) {
        return Ok(([ins; 3], 1));
    }
    let d = ins.dst().ok_or(AllocError::WrongDestination)?;
    /* the source lanes the scratch register's x and y stand for */
    let l0 = if zw & 4 != 0 { 2 } else { 3 };
    let l1 = if zw == ZW { 3 } else { l0 };

    let mut scratch = ins;
    set(&mut scratch, "DST", dst_bits(Dst::reg(tmp, if zw == ZW { 3 } else { 1 })))?;
    for (n, field) in ["SRC0", "SRC1", "SRC2"].into_iter().enumerate() {
        /* an immediate's swizzle bits are part of its value */
        let Some(s) = ins.src(n).filter(|s| !s.is_immediate()) else { continue };
        let (a, b) = (s.swizzle[l0] as u32, s.swizzle[l1] as u32);
        let packed = ins.get(field).ok_or(AllocError::WrongSourceSlot(n))?;
        set(&mut scratch, field, (packed & !0xff) | a | (b << 2) | (b << 4) | (b << 6))?;
    }

    let copy = Builder::new("mov")
        .dst(Dst { reg: d.reg, write_mask: zw, amode: d.amode })
        .src(
            2,
            Src {
                group: RGROUP_TEMP,
                reg: tmp as u16,
                amode: 0,
                swizzle: [0, 0, 0, if zw == ZW { 1 } else { 0 }],
                neg: false,
                abs: false,
            },
        )
        .build()
        .map_err(AllocError::Build)?;

    let xy = d.write_mask & !ZW;
    if xy == 0 {
        return Ok(([scratch, copy, copy], 2));
    }
    let mut low = ins;
    set(&mut low, "DST", dst_bits(Dst { write_mask: xy, ..d }))?;
    Ok(([scratch, low, copy], 3))
}

/// Rewrite every `mul` and `mad` of an encoded fragment program that writes
/// lane z or w (see the module): `n` instructions of four dwords at the
/// front of `words`, expanded in place; returns how many instructions were
/// added (0: nothing moved, and `tmp` is not used).
///
/// `tmp` is a temporary the program does not use; the caller counts it when
/// the result is not 0. `words` needs room for the longer program, at most
/// three times `n` instructions ([`AllocError::OutputTooSmall`] otherwise).
/// Branch targets and `back_edges` are instruction indices and follow the
/// instructions they named; a target at a rewritten instruction lands on
/// its first line.
pub fn split_zw_encoded(
    scratch: &Arena<'_>,
    words: &mut [u32],
    n: usize,
    tmp: u8,
    back_edges: &mut [usize],
) -> Result<usize, AllocError> {
    split_zw_encoded_if(scratch, words, n, tmp, back_edges, &|_, _| true)
}

/// [`split_zw_encoded`] for the instructions `pick` accepts only (asked with
/// the instruction's index among the `n` and the instruction): one of the
/// split's kind that `pick` refuses is carried as it was.
/// The vertex-stage split (`vs_split`) leaves the writes of the program's
/// outputs this way.
pub fn split_zw_encoded_if(
    scratch: &Arena<'_>,
    words: &mut [u32],
    n: usize,
    tmp: u8,
    back_edges: &mut [usize],
    pick: &dyn Fn(usize, &Instr) -> bool,
) -> Result<usize, AllocError> {
    if words.len() < n * 4 {
        return Err(AllocError::OutputTooSmall);
    }
    let at = |w: &[u32], i: usize| -> Result<Instr, AllocError> {
        let q: &[u32; 4] = w[i * 4..i * 4 + 4].try_into().expect("four dwords");
        super::decode::decode_instr(q)
            .map_err(|_| AllocError::BadOperand("an encoded instruction that does not decode"))
    };
    /* new_at[i]: where instruction i starts afterwards; new_at[n] the end */
    let new_at = scratch.alloc_filled(n + 1, 0usize).map_err(|_| AllocError::OutOfScratch)?;
    for i in 0..n {
        let lines = lines_of(i, &at(words, i)?, pick);
        new_at[i + 1] = new_at[i] + lines;
    }
    let added = new_at[n] - n;
    if added == 0 {
        return Ok(0);
    }
    if words.len() < new_at[n] * 4 {
        return Err(AllocError::OutputTooSmall);
    }
    /* Last first: instruction i lands at new_at[i] >= i, over nothing still
     * to be read. */
    for i in (0..n).rev() {
        let mut ins = at(words, i)?;
        if let Some(pos) = ins.op().fields.iter().position(|f| f.name == "TARGET") {
            let f = &ins.op().fields[pos];
            let t = new_at[(ins.vals[pos] as usize).min(n)];
            if f.bits() < 32 && t >= (1usize << f.bits()) {
                return Err(AllocError::WrongBranchTarget);
            }
            ins.vals[pos] = t as u32;
        }
        let (lines, count) = expand(i, ins, tmp, pick)?;
        debug_assert_eq!(count, new_at[i + 1] - new_at[i]);
        for (k, line) in lines[..count].iter().enumerate() {
            let j = (new_at[i] + k) * 4;
            words[j..j + 4].copy_from_slice(&super::encode::encode_instr(line));
        }
    }
    for b in back_edges.iter_mut() {
        *b = new_at[(*b).min(n)];
    }
    Ok(added)
}
