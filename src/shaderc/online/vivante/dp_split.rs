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
//! Not a profile's default: a diagnostic knob mode, which no board run has
//! checked yet. Pinned in tests/vivante_lane_z_dp_split.rs.

use super::super::arena::Arena;
use super::alloc::AllocError;
use super::build::{Builder, Src, RGROUP_TEMP};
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
