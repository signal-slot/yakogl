// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The gradient family: a float, non-shadow `Op::Tex` with `TexLod::Grad`
//! (`textureGrad`) on the GC7000. Step 5 of the dispatcher's order
//! (`tex_es3.rs`).
//!
//! # The lowering: an explicit level from the gradients
//!
//! The family does what Mesa's `nir_lower_tex` does for a driver that sets
//! `lower_txd` (nir_lower_tex.c `lower_gradient`): it works the level of
//! detail out of the two gradients and samples at that level, so the look-up
//! is the explicit-level one `textureLod` selects (`texldl`, the level in
//! SRC1). No gradient instruction is used. The design is
//! docs/notes/gc-texgrad.md:
//!
//! ```text
//! size = vec2(textureSize(s, 0).xy)          // the base level, the layer count left out
//! rho  = max(length(dPdx * size), length(dPdy * size))
//! lod  = log2(rho)                           // as 0.5 * log2(max(|dPdx*size|^2, |dPdy*size|^2))
//! textureLod(s, P, lod)
//! ```
//!
//! The halved logarithm of the squared lengths is the same number as the
//! logarithm of the lengths, without a square root.
//!
//! Taken: 2D and 2D array samplers (float, and the integer ones, which the
//! GC7000's module hands here with the float result type, `vivante/int_tex.rs`).
//! Refused by name ([`GRAD_SHAPE_NOT_SELECTED`]): cube and 3D samplers. A
//! shadow look-up never reaches this family (the dispatcher's step 1 is the
//! shadow family's).
//!
//! [`Sel::tex_grad_at`] takes the coordinate as an already selected operand,
//! as [`Sel::tex_offset_at`] does, so that a projective form can hand its
//! divided coordinate on (`tex_proj.rs`, not wired yet).

use super::super::ir;
use super::super::vivante::build;
use super::super::vivante::builtins::TexOp;
use super::{lane_of, Sel, SelDst, SelSrc, SelectError, VReg};

/// The refusal of a gradient look-up that is not a `TexLod::Grad` on a
/// float, non-shadow result (a form handed here by mistake).
pub(super) const GRAD_NOT_SELECTED: &str = "a GC7000 gradient look-up (textureGrad) is not selected yet";

/// The refusal of a gradient look-up on a sampler shape the family does not
/// lower yet: a cube or a 3D sampler.
pub(super) const GRAD_SHAPE_NOT_SELECTED: &str =
    "a GC7000 gradient look-up (textureGrad) on a cube or 3D sampler is not selected yet";

impl Sel<'_> {
    /// A float, non-shadow look-up with explicit gradients, its coordinate
    /// read from the IR.
    pub(super) fn tex_grad(&mut self, id: ir::InstrId, op: &ir::Op) -> Result<(), SelectError> {
        let ir::Op::Tex { coord, .. } = *op else {
            return Err(SelectError::Unsupported(GRAD_NOT_SELECTED));
        };
        let c = self.src(coord)?;
        let c = self.plain(c)?;
        self.tex_grad_at(id, op, c)
    }

    /// The same look-up with its coordinate already selected (`proj` and
    /// `coord` in `op` are then ignored; `coord` is what is sampled): the
    /// level `0.5 * log2(max(|dPdx * size|^2, |dPdy * size|^2))`, then
    /// `texldl` at it.
    pub(crate) fn tex_grad_at(&mut self, id: ir::InstrId, op: &ir::Op, coord: SelSrc) -> Result<(), SelectError> {
        let ir::Op::Tex {
            dim,
            shadow: false,
            ret: ir::ScalarType::F32,
            sampler,
            lod: ir::TexLod::Grad { ddx, ddy },
            offset: None,
            ..
        } = *op
        else {
            return Err(SelectError::Unsupported(GRAD_NOT_SELECTED));
        };
        match dim {
            ir::TexDim::D2 | ir::TexDim::D2Array => {}
            ir::TexDim::D3 | ir::TexDim::Cube => return Err(SelectError::Unsupported(GRAD_SHAPE_NOT_SELECTED)),
        }
        /* Two gradient lanes for both shapes: an array's layer has none. */
        const XY: u8 = 0x3;
        let dx = self.src(ir::Src::id(ddx))?;
        let dx = self.plain(dx)?;
        let dy = self.src(ir::Src::id(ddy))?;
        let dy = self.plain(dy)?;
        let size = self.base_size(sampler)?;
        let sizef = self.calc(ir::AluOp::I2f, XY, &[size])?;
        let sdx = self.calc(ir::AluOp::Fmul, XY, &[dx, sizef])?;
        let sdy = self.calc(ir::AluOp::Fmul, XY, &[dy, sizef])?;
        let dx2 = self.calc(ir::AluOp::Fdot2, 0x1, &[sdx, sdx])?;
        let dy2 = self.calc(ir::AluOp::Fdot2, 0x1, &[sdy, sdy])?;
        let m = self.calc(ir::AluOp::Fmax, 0x1, &[lane_of(dx2, 0), lane_of(dy2, 0)])?;
        let log = self.calc(ir::AluOp::Flog2, 0x1, &[lane_of(m, 0)])?;
        let half = self.float_literal(0.5)?;
        let level = self.calc(ir::AluOp::Fmul, 0x1, &[lane_of(log, 0), half])?;
        let dst = SelDst::Virtual { v: VReg(id.0), write_mask: build::WRITE_MASK_ALL };
        self.lookup(TexOp::Texldl, sampler, dst, coord, Some(lane_of(level, 0)), None)
    }
}
