// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! No fragment-shader dot product (`dp2`, `dp3`, `dp4`) writes lane z or w:
//! the lane-z knob's mode 10 (`vivante::knobs_lane_z::LANE_Z_FS_DP_SPLIT`,
//! debug name `fs-dp-split`), on top of mode 4's `mul`/`mad` split
//! ([`super::zw_split`]).
//!
//! Plan #443's residual-study found one group of the STM32MP257F-DK's
//! dEQP-GLES2 Fails that the `mul`/`mad` split does not reach (its R1): the
//! fragment shaders where a dot product (GLSL `dot`, `length`, `distance`,
//! `normalize`, `vec4 * mat4`) writes lane z or w. A dot product writes one
//! value to every lane of its mask, so `dp4 d.xyzw, a, b` becomes
//!
//! ```text
//! dp4 T.x___, a, b
//! mov d.xyzw, T.xxxx
//! ```
//!
//! The scratch result comes first: a source may be `d` itself, and it is
//! read whole before any lane of `d` is written. The dot product's sources
//! are left as they were (it reads its own lanes, not the destination's), as
//! is every other field (saturate, rounding, the source modifiers, an
//! immediate source). The copy is an untyped `mov`, as
//! [`super::zw_split`]'s copies are, and `T` is the same register as that
//! split's: the first above the allocator's count, dead after each copy.
//!
//! Not a profile's default: a diagnostic knob mode, which on the DK added a
//! failure of gl_test case 47 and did not repair case 182 (slice
//! tools/cts/log/2026-12-23-mp2-gltest-820b658f-lanezab). Pinned in
//! tests/vivante_lane_z_dp_split.rs.
//!
//! The board session dk-residual-1011 (plan #443) found that mode 10 does
//! not clear R1. [`lower_dp_encoded`] is the knob's mode 12 (`dp-mul-mad`,
//! r1-study's H1): no `dp3` or `dp4` is left in either stage, each is a
//! `mul`/`mad` chain in one lane. The board session dk-mode12-session
//! (plan #443) ran it against mode 0 on the DK: every residual arithmetic
//! case passed under it at both boot levels. The ST row lowered its dot
//! products this way by default until the ring-init flop reset made it
//! unnecessary; it costs time, so no profile does it now
//! (`vivante::profile::ChipProfile::dp_mul_mad`,
//! docs/notes/stm32mp257f-dk-lane-z.md 6.14). Pinned in
//! tests/vivante_lane_z_r1_lowering.rs (the knob) and
//! tests/vivante_st_r1_default.rs (the ST default).

use super::super::arena::Arena;
use super::alloc::AllocError;
use super::build::{Builder, Dst, Src, RGROUP_TEMP};
use super::isa::Instr;

/// Lanes z and w of a write mask.
const ZW: u8 = 0xc;

/// Whether `name` is a dot product of the split's kind.
pub fn is_dot(name: &str) -> bool {
    matches!(name, "dp2" | "dp3" | "dp4")
}

/// The lanes of z and w a dot product writes: non-zero for a `dp2`, `dp3`
/// or `dp4` with a used destination whose mask includes z or w, zero for
/// anything else.
pub fn dp_zw_written(ins: &Instr) -> u8 {
    if !is_dot(ins.op().name) || ins.get("DST_USE") == Some(0) {
        return 0;
    }
    ins.dst().map_or(0, |d| d.write_mask & ZW)
}

/// The two instructions `ins` becomes when it is of the split's kind
/// (`None` otherwise): the dot product into `T.x`, then the copy of `T.x`
/// into every lane the original wrote.
fn expand(ins: Instr, tmp: u8) -> Result<Option<[Instr; 2]>, AllocError> {
    if dp_zw_written(&ins) == 0 {
        return Ok(None);
    }
    let d = ins.dst().ok_or(AllocError::WrongDestination)?;
    let mut scratch = ins;
    let pos = ins
        .op()
        .fields
        .iter()
        .position(|f| f.name == "DST")
        .ok_or(AllocError::BadOperand("a dot product without the field the dp split writes"))?;
    /* the 14-bit `DST` field (`build::Dst`): addressing mode 0, register
     * `tmp`, mask x */
    scratch.vals[pos] = ((tmp as u32 & 0x7f) << 3) | (1 << 10);
    let copy = Builder::new("mov")
        .dst(d)
        .src(2, Src { group: RGROUP_TEMP, reg: tmp as u16, amode: 0, swizzle: [0, 0, 0, 0], neg: false, abs: false })
        .build()
        .map_err(AllocError::Build)?;
    Ok(Some([scratch, copy]))
}

/// Rewrite every dot product of an encoded fragment program that writes
/// lane z or w (see the module): `n` instructions of four dwords at the
/// front of `words`, expanded in place; returns how many instructions were
/// added (0: nothing moved, and `tmp` is not used).
///
/// The contract is [`super::zw_split::split_zw_encoded`]'s: `tmp` is a
/// temporary the program does not use (the caller counts it when the result
/// is not 0; the same register as that split's serves both), `words` needs
/// room for at most twice `n` instructions, and branch targets and
/// `back_edges` follow the instructions they named.
pub fn split_dp_encoded(
    scratch: &Arena<'_>,
    words: &mut [u32],
    n: usize,
    tmp: u8,
    back_edges: &mut [usize],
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
        let lines = if dp_zw_written(&at(words, i)?) == 0 { 1 } else { 2 };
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
        let j = new_at[i] * 4;
        match expand(ins, tmp)? {
            None => words[j..j + 4].copy_from_slice(&super::encode::encode_instr(&ins)),
            Some([dot, copy]) => {
                words[j..j + 4].copy_from_slice(&super::encode::encode_instr(&dot));
                words[j + 4..j + 8].copy_from_slice(&super::encode::encode_instr(&copy));
            }
        }
    }
    for b in back_edges.iter_mut() {
        *b = new_at[(*b).min(n)];
    }
    Ok(added)
}

/// The lanes a dot product of mode 12's lowering multiplies: 3 for a `dp3`,
/// 4 for a `dp4` with a used destination, 0 for anything else (a `dp2`
/// included: it multiplies lanes x and y only).
pub fn dp_lanes_lowered(ins: &Instr) -> usize {
    if ins.get("DST_USE") == Some(0) || ins.dst().is_none() {
        return 0;
    }
    match ins.op().name {
        "dp3" => 3,
        "dp4" => 4,
        _ => 0,
    }
}

/// The longest run of instructions one dot product becomes under mode 12's
/// lowering: a `dp4`'s `mul`, three `mad`s and the copy.
pub const DP_MUL_MAD_LINES: usize = 5;

/// `s` reading lane `lane` of its swizzle in every lane; an immediate (whose
/// swizzle bits are part of its value) as it was.
fn one_lane(s: Src, lane: usize) -> Src {
    if s.is_immediate() {
        s
    } else {
        Src { swizzle: [s.swizzle[lane]; 4], ..s }
    }
}

/// The instructions a dot product of mode 12's kind becomes (see
/// [`lower_dp_encoded`]), and how many; `ins` alone when it is not of that
/// kind.
fn expand_mul_mad(ins: Instr, tmp: u8) -> Result<([Instr; DP_MUL_MAD_LINES], usize), AllocError> {
    let lanes = dp_lanes_lowered(&ins);
    let mut out = [ins; DP_MUL_MAD_LINES];
    if lanes == 0 {
        return Ok((out, 1));
    }
    let d = ins.dst().ok_or(AllocError::WrongDestination)?;
    let (a, b) = match (ins.src(0), ins.src(1)) {
        (Some(a), Some(b)) => (a, b),
        _ => return Err(AllocError::BadOperand("a dot product without its two sources")),
    };
    let t = Src { group: RGROUP_TEMP, reg: tmp as u16, amode: 0, swizzle: [0, 0, 0, 0], neg: false, abs: false };
    for (k, lane) in (0..lanes).rev().enumerate() {
        let line = if k == 0 {
            Builder::new("mul").dst(Dst::reg(tmp, 1)).src(0, one_lane(a, lane)).src(1, one_lane(b, lane))
        } else {
            Builder::new("mad").dst(Dst::reg(tmp, 1)).src(0, one_lane(a, lane)).src(1, one_lane(b, lane)).src(2, t)
        };
        let mut line = line.build().map_err(AllocError::Build)?;
        /* the dot product's own fields (type, rounding, precision), and its
         * saturate on the last line only: the sum is clamped once */
        let fields = line.op().fields;
        for (pos, f) in fields.iter().enumerate() {
            let skip =
                matches!(f.name, "DST" | "DST_USE") || f.name.starts_with("SRC") || (f.name == "SAT" && lane != 0);
            if skip {
                continue;
            }
            if let Some(v) = ins.get(f.name) {
                line.vals[pos] = v;
            }
        }
        out[k] = line;
    }
    out[lanes] = Builder::new("mov").dst(d).src(2, t).build().map_err(AllocError::Build)?;
    Ok((out, lanes + 1))
}

/// Mode 12's lowering (`vivante::knobs_lane_z::LANE_Z_DP_MUL_MAD`, debug
/// name `dp-mul-mad`, plan #443's r1-h1-knob; no profile's default,
/// `ChipProfile::dp_mul_mad`): every `dp3` and `dp4` of an
/// encoded program, of either stage, becomes a `mul` and `mad` chain in
/// lane x of `tmp`, one source lane per line from the highest down, and a
/// copy into the lanes it wrote. `dp4 d.m, a, b` becomes
///
/// ```text
/// mul T.x___, a.wwww, b.wwww
/// mad T.x___, a.zzzz, b.zzzz, T.xxxx
/// mad T.x___, a.yyyy, b.yyyy, T.xxxx
/// mad T.x___, a.xxxx, b.xxxx, T.xxxx   (the dot product's saturate)
/// mov d.m, T.xxxx
/// ```
///
/// r1-study's H1: a `dp3`/`dp4` multiplies lanes z and w of its sources in
/// the ALU's lanes z and w, whatever lanes it writes, so mode 10's move of
/// its destination leaves those products where the DK's lane-z fault is.
/// Here every product is computed in lane x. The order is Mesa etnaviv's
/// for `vec4 * mat4` (a `mul` of the highest component, then `mad`s down to
/// x). A `dp2` is carried as it was. The scratch lines come first and only
/// the copy writes `d`, so a source that is `d` itself is read whole first.
///
/// The contract is [`split_dp_encoded`]'s, with room for at most
/// [`DP_MUL_MAD_LINES`] times `n` instructions; `tmp` may be the same
/// register as the `mul`/`mad` splits' (dead after each copy). Returns how
/// many instructions were added (0: nothing moved, and `tmp` is not used).
pub fn lower_dp_encoded(
    scratch: &Arena<'_>,
    words: &mut [u32],
    n: usize,
    tmp: u8,
    back_edges: &mut [usize],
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
        let lanes = dp_lanes_lowered(&at(words, i)?);
        new_at[i + 1] = new_at[i] + if lanes == 0 { 1 } else { lanes + 1 };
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
        let (lines, count) = expand_mul_mad(ins, tmp)?;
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
