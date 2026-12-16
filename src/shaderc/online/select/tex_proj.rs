// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The projective family, and the level forms the plain path does not take,
//! on the GC7000. Two entries (the dispatcher's order is `tex_es3.rs`'s):
//!
//! - [`Sel::tex_proj`], step 3: a float, non-shadow `Op::Tex` with
//!   `proj: true` that `Op::es100_tex` does not take (everything but ES
//!   1.00's `texture2DProj`): `textureProj` on a 3D sampler, `textureProjLod`,
//!   the projective bias, every vertex `textureProj` (a vertex look-up
//!   arrives at an explicit level 0.0), `textureProjGrad` and the `*Offset`
//!   forms of each.
//! - [`Sel::tex_lod`], step 6: a float, non-shadow, non-projective look-up
//!   with no offset at an implicit level, a bias or an explicit level on a
//!   shape neither `Op::es100_tex` nor `three_lane_lookup` covers. No shape
//!   reaches it today (every 2D, 3D, 2D array and cube form of those is
//!   theirs); it selects the same three instructions as the projective forms
//!   do after their divide, so a form handed on lands on a selection rather
//!   than a refusal.
//!
//! # The divide
//!
//! The machine has no projective instruction. A projective look-up divides
//! the coordinate by its last lane and samples the quotient, as Mesa's
//! `nir_lower_tex` `lower_txp` does for etnaviv: one `rcp` of lane w (IR v1
//! puts the divisor in w whatever the GLSL width, `ir::Op::Tex`) and one
//! `mul` of the whole coordinate by it. That is exactly the sequence
//! `builtins::texture` emits for `Es100Tex::Tex2DProj` (`rcp` with the
//! divisor broadcast in SRC2, `mul` with the coordinate in SRC0 and the
//! reciprocal in SRC1), repeated here rather than called because
//! `builtins::texture` ends in a `texld` and the forms here end in `texldb`
//! or `texldl` as well; `texture2DProj` itself still goes through
//! `builtins::texture` and emits what it did.
//!
//! Then the level picks the instruction, as `builtins::texture` maps the ES
//! 1.00 forms (Mesa's `etna_emit_tex`): implicit `texld`, bias `texldb`,
//! explicit level `texldl`, the bias or level in SRC1. A 3D coordinate is
//! the quotient's xyz and a 2D one its xy; the instruction reads what the
//! sampler's shape needs.
//!
//! # The offset hand-on
//!
//! The `textureProj*Offset` forms (`textureProjOffset`, `textureProjLodOffset`,
//! `textureProjGradOffset`) are the divide and then an offset look-up, in
//! Mesa's pass order (`nir_lower_tex` `lower_txp` before etnaviv's offset
//! passes). The quotient is a register of this selection, not an IR value,
//! so it goes to the offset family through [`Sel::tex_offset_at`], the entry
//! that takes the coordinate as a selected operand; that family moves it by
//! the offset and emits the form's instruction (`textureProjGradOffset`'s
//! `texldd` included, with the gradients as written: they are the
//! derivatives of the divided coordinate already).
//!
//! # Not selected: the gradient hand-on
//!
//! `textureProjGrad` (no offset) is the divide and then a gradient look-up.
//! The gradient family ([`Sel::tex_grad`]) does not select yet and takes the
//! whole `Op::Tex`, reading its coordinate as an IR value; so this form is
//! refused by name ([`PROJ_HAND_ON_NOT_SELECTED`]) rather than handed on
//! undivided. Handing it on needs an entry in that family that takes the
//! coordinate as a selected operand, as the offset family has.

use super::super::ir;
use super::super::vivante::alloc::{OpType, SelDst, SelInstr, SelSrc, Tex, VReg};
use super::super::vivante::build;
use super::super::vivante::builtins::{self, TexInstr, TexOp};
use super::{Sel, SelectError};

/// The refusal of a projective look-up on a shape the family does not take:
/// a sampler other than 2D or 3D, or a fetch. GLSL ES 3.00 has neither.
pub(super) const PROJ_NOT_SELECTED: &str = "a GC7000 projective look-up (textureProj) is not selected yet";

/// The refusal of a projective look-up that would go on to the gradient
/// family: the divided coordinate has no way into it yet (module comment).
pub(super) const PROJ_HAND_ON_NOT_SELECTED: &str =
    "a GC7000 projective look-up with a gradient (textureProjGrad) is not selected yet";

/// The refusal of a level, bias or implicit form the plain path does not
/// take, and this family's [`Sel::tex_lod`] does not either (a fetch, a
/// gradient or an offset handed here by mistake).
pub(super) const LOD_NOT_SELECTED: &str =
    "a GC7000 look-up at this level, bias or implicit level on this sampler shape (textureLod) is not selected yet";

impl Sel<'_> {
    /// A float, non-shadow look-up with `proj: true`: the divide by lane w,
    /// then `texld`, `texldb` or `texldl` of the quotient, or, with an
    /// offset, the offset family's look-up of it ([`Sel::tex_offset_at`]).
    pub(super) fn tex_proj(&mut self, id: ir::InstrId, op: &ir::Op) -> Result<(), SelectError> {
        let ir::Op::Tex { dim, sampler, coord, lod, offset, .. } = *op else {
            return Err(SelectError::Unsupported(PROJ_NOT_SELECTED));
        };
        if !matches!(dim, ir::TexDim::D2 | ir::TexDim::D3) {
            return Err(SelectError::Unsupported(PROJ_NOT_SELECTED));
        }
        if matches!(lod, ir::TexLod::Fetch(_)) {
            return Err(SelectError::Unsupported(PROJ_NOT_SELECTED));
        }
        if offset.is_none() && matches!(lod, ir::TexLod::Grad { .. }) {
            return Err(SelectError::Unsupported(PROJ_HAND_ON_NOT_SELECTED));
        }
        /* A texture instruction applies no source modifier, and neither
         * does the divide here change what `Sel::tex` hands the ES 1.00
         * divide: the plain coordinate. */
        let c = self.src(coord)?;
        let c = self.plain(c)?;
        let q = self.proj_divide(c)?;
        if offset.is_some() {
            /* Mesa's order: `lower_txp` divides, then the offset is moved
             * into the quotient (`tex_offset.rs`, module comment). */
            return self.tex_offset_at(id, op, q);
        }
        self.level_lookup(id, sampler, q, lod, PROJ_NOT_SELECTED)
    }

    /// A float, non-shadow, non-projective look-up with no offset at an
    /// implicit level, a bias or an explicit level that the plain path does
    /// not take: `texld`, `texldb` or `texldl` of the coordinate as it is.
    pub(super) fn tex_lod(&mut self, id: ir::InstrId, op: &ir::Op) -> Result<(), SelectError> {
        let ir::Op::Tex { sampler, coord, lod, offset: None, proj: false, .. } = *op else {
            return Err(SelectError::Unsupported(LOD_NOT_SELECTED));
        };
        let c = self.src(coord)?;
        let c = self.plain(c)?;
        self.level_lookup(id, sampler, c, lod, LOD_NOT_SELECTED)
    }

    /// `coord / coord.w`: `rcp` of lane w, `mul` of the coordinate by it, as
    /// `builtins::texture` divides for `texture2DProj`. The quotient, all
    /// four lanes.
    fn proj_divide(&mut self, coord: SelSrc) -> Result<SelSrc, SelectError> {
        let rcp = build::op_id("rcp").ok_or(SelectError::Unsupported("the instruction set has no `rcp`"))?;
        let mul = build::op_id("mul").ok_or(SelectError::Unsupported("the instruction set has no `mul`"))?;
        let r = self.fresh_vreg();
        let m = self.fresh_vreg();
        self.emit(
            SelInstr::new(rcp, OpType::F32)
                .dst(SelDst::Virtual { v: r, write_mask: build::WRITE_MASK_ALL })
                .src(2, lane_w(coord)),
        )?;
        self.emit(
            SelInstr::new(mul, OpType::F32)
                .dst(SelDst::Virtual { v: m, write_mask: build::WRITE_MASK_ALL })
                .src(0, coord)
                .src(1, whole(r)),
        )?;
        Ok(whole(m))
    }

    /// The look-up of `coord` at `lod` into the instruction's value: `texld`
    /// (implicit), `texldb` (bias) or `texldl` (level), the bias or level in
    /// SRC1. Any other level is refused with `refusal`.
    fn level_lookup(
        &mut self,
        id: ir::InstrId,
        sampler: u8,
        coord: SelSrc,
        lod: ir::TexLod,
        refusal: &'static str,
    ) -> Result<(), SelectError> {
        let (op, extra) = match lod {
            ir::TexLod::Implicit => (TexOp::Texld, None),
            ir::TexLod::Bias(b) => (TexOp::Texldb, Some(b)),
            ir::TexLod::Lod(l) => (TexOp::Texldl, Some(l)),
            ir::TexLod::Grad { .. } | ir::TexLod::Fetch(_) => return Err(SelectError::Unsupported(refusal)),
        };
        let src1 = match extra {
            Some(e) => {
                let e = self.src(e)?;
                Some(self.plain(e)?)
            }
            None => None,
        };
        let dst = SelDst::Virtual { v: VReg(id.0), write_mask: build::WRITE_MASK_ALL };
        let mut built = None;
        builtins::tex_instr(
            TexInstr { op, sampler, swizzle: Tex::IDENTITY, dst, src0: coord, src1, src2: None },
            &mut |i| built = Some(i),
        )?;
        match built {
            Some(i) => self.emit(i),
            None => Err(SelectError::Unsupported(refusal)),
        }
    }

    /// A virtual register no IR value names.
    fn fresh_vreg(&mut self) -> VReg {
        let v = VReg(self.next_vreg);
        self.next_vreg += 1;
        v
    }
}

/// A whole virtual register, unswizzled.
fn whole(v: VReg) -> SelSrc {
    SelSrc::Virtual { v, swizzle: ir::SWIZZLE_IDENTITY, neg: false, abs: false }
}

/// Lane w of `s` in every lane, as `builtins::texture` reads the divisor.
/// An immediate is one value in every lane and its swizzle bits are payload,
/// so it is left as it is.
fn lane_w(s: SelSrc) -> SelSrc {
    let pick = |sw: [u8; 4]| [sw[3]; 4];
    match s {
        SelSrc::Virtual { v, swizzle, neg, abs } => SelSrc::Virtual { v, swizzle: pick(swizzle), neg, abs },
        SelSrc::Input { reg, swizzle, neg, abs } => SelSrc::Input { reg, swizzle: pick(swizzle), neg, abs },
        SelSrc::Physical(p) if p.is_immediate() => SelSrc::Physical(p),
        SelSrc::Physical(p) => SelSrc::Physical(build::Src { swizzle: pick(p.swizzle), ..p }),
    }
}
