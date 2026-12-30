// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! No vertex-shader `mul` or `mad` that writes a temporary writes lane z or
//! w: the ST row's default compile
//! (`vivante::profile::ChipProfile::vs_mul_zw_split`) and the lane-z knob's
//! mode 11 (`vivante::knobs_lane_z::LANE_Z_VS_ZW_SPLIT`, debug name
//! `vs-zw-split`) on any row.
//!
//! Plan #443's residual-study found DK-only dEQP-GLES2 Fails that the
//! fragment split (mode 4, `zw_split`) does not reach and that compute in
//! the vertex stage: refract, side_effects, faceforward and the dynamic-loop
//! `_vertex` cases. This is the same rewrite on a vertex program, after
//! allocation, on the encoded words: `mul d.xyzw, a, b` becomes
//!
//! ```text
//! mul T.xy__, a.<zw of a's swizzle>, b.<zw of b's swizzle>
//! mul d.xy__, a, b
//! mov d.__zw, T.xxxy
//! ```
//!
//! with `T` the first register above the allocator's count
//! ([`super::zw_split::split_zw_encoded_if`]). A write of an output (the
//! position, the point size, a varying, in the register the allocator
//! placed it in) is carried as it was: the outputs' z and w are what the
//! rasteriser and the varyings read, and the item that asked for the mode
//! keeps them as they are. The allocator places an output like a value, so
//! its register may hold a temporary before the output is written (dEQP's
//! faceforward: `mul r1, a, b` feeds the `select r1` that writes the
//! varying). Such a write counts as a temporary's only when it is plainly
//! dead at the end: the instructions after it, up to the first one that
//! branches, overwrite its z and w lanes of the register unconditionally
//! ([`temporary_writes`]). Anything less certain stays as it was.
//!
//! Mode 11 also has mode 4's fragment split and literal placement
//! (`knobs_lane_z::fs_zw_split_for`). The board session dk-residual-1011
//! (plan #443) ran mode 11 against mode 4 on the DK: it removed the
//! vertex-stage residual Fails and broke nothing, so the ST row compiles
//! this way by default, beside its fragment split and with its own literal
//! placement (docs/notes/stm32mp257f-dk-lane-z.md 6.9; since the ring-init
//! flop reset it is there for speed only, 6.14). The i.MX8MP's GC7000UL does
//! not. Pinned in tests/vivante_lane_z_vs_split.rs (the knob)
//! and tests/vivante_st_vs_split_default.rs (the ST default).
//!
//! The lane-z knob's mode 13 (`vs-out-split`) hands [`split_vs_encoded`]
//! no output registers ([`Outputs::default`]), so every `mul` and `mad`
//! that writes lane z or w is rewritten, the outputs' included
//! (vs-fsat-study: gl_test case 182's vertex saturate). The board session
//! dk-mode13-session (plan #443) found that it reads case 182 right on
//! every boot. The ST row's default did the same until the ring-init flop
//! reset made it unnecessary; now no profile does
//! (`vivante::profile::ChipProfile::vs_out_zw_split`), and the ST default
//! keeps the outputs' writes as they were, as modes 11 and 12 do. Pinned in
//! tests/vivante_lane_z_vs_out_split.rs (the knob) and
//! tests/vivante_st_vs_out_split_default.rs (the ST default).

use super::super::arena::Arena;
use super::alloc::AllocError;
use super::isa::Instr;

/// The registers of a program's outputs, as a set over the 63 temporaries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outputs(u64);

impl Outputs {
    /// The set of `regs`; a register number above 63 is not a temporary and
    /// is not kept.
    pub fn of(regs: impl IntoIterator<Item = u8>) -> Self {
        Outputs(regs.into_iter().filter(|r| *r < 64).fold(0, |m, r| m | (1u64 << r)))
    }

    /// Whether `reg` is one of them.
    pub fn has(self, reg: u8) -> bool {
        reg < 64 && self.0 & (1u64 << reg) != 0
    }
}

/// Which instructions of an encoded program write a temporary: `take[i]`
/// for each of the `n` instructions of four dwords at the front of `words`.
/// An instruction whose destination register is not in `outputs` writes a
/// temporary. One whose destination is an output register writes a
/// temporary when every lane of z and w it writes is written again by the
/// instructions after it, before any instruction that branches (has a
/// `TARGET`), by writes to the same register with plain addressing: no path
/// from it reaches the end with its z or w. An instruction with relative
/// addressing on its destination never counts as one, nor covers one.
/// Only z and w are asked: the split leaves x and y where they were.
pub fn temporary_writes<'a>(
    scratch: &'a Arena<'_>,
    words: &[u32],
    n: usize,
    outputs: Outputs,
) -> Result<&'a mut [bool], AllocError> {
    if words.len() < n * 4 {
        return Err(AllocError::OutputTooSmall);
    }
    let at = |i: usize| -> Result<Instr, AllocError> {
        let q: &[u32; 4] = words[i * 4..i * 4 + 4].try_into().expect("four dwords");
        super::decode::decode_instr(q)
            .map_err(|_| AllocError::BadOperand("an encoded instruction that does not decode"))
    };
    let take = scratch.alloc_filled(n, false).map_err(|_| AllocError::OutOfScratch)?;
    for i in 0..n {
        let ins = at(i)?;
        let Some(d) = ins.dst().filter(|_| ins.get("DST_USE") != Some(0)) else { continue };
        let zw = d.write_mask & 0xc;
        if zw == 0 || d.amode != 0 {
            continue;
        }
        if !outputs.has(d.reg) {
            take[i] = true;
            continue;
        }
        let mut covered = 0u8;
        for j in i + 1..n {
            let later = at(j)?;
            if later.get("TARGET").is_some() {
                break;
            }
            if let Some(e) = later.dst().filter(|e| e.reg == d.reg && later.get("DST_USE") != Some(0)) {
                if e.amode != 0 {
                    break;
                }
                covered |= e.write_mask;
            }
            if covered & zw == zw {
                take[i] = true;
                break;
            }
        }
    }
    Ok(take)
}

/// Rewrite every `mul` and `mad` of an encoded vertex program that writes
/// lane z or w of a temporary ([`temporary_writes`]; see the module): `n`
/// instructions of four dwords at the front of `words`, expanded in place;
/// returns how many instructions were added (0: nothing moved, and `tmp` is
/// not used). The room and the branch targets are as for
/// [`super::zw_split::split_zw_encoded`].
pub fn split_vs_encoded(
    scratch: &Arena<'_>,
    words: &mut [u32],
    n: usize,
    tmp: u8,
    outputs: Outputs,
    back_edges: &mut [usize],
) -> Result<usize, AllocError> {
    let take = temporary_writes(scratch, words, n, outputs)?;
    super::zw_split::split_zw_encoded_if(scratch, words, n, tmp, back_edges, &|i, _| take.get(i) == Some(&true))
}
