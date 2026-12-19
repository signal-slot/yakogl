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
//! logarithm of the lengths, without a square root. A 3D sampler takes the
//! same formula over three lanes, the size's depth included.
//!
//! A cube follows `lower_gradient_cube_map`: the coordinate and the
//! gradients are reordered so that the major axis (the face the look-up
//! samples) is lane z, the gradients of the face coordinate `Q.xy / Q.z` are
//! taken by the quotient rule, and the level is
//! `0.5 * log2(L * L * max(|dx|^2, |dy|^2)) - 1` with `L` the face size (the
//! face spans [-1, 1]).
//!
//! Taken: 2D, 2D array, 3D and cube samplers (float, and the integer ones,
//! which the GC7000's module hands here with the float result type,
//! `vivante/int_tex.rs`). A shadow look-up never reaches this family (the
//! dispatcher's step 1 is the shadow family's, `texldgpcf`).
//!
//! [`Sel::tex_grad_at`] takes the coordinate as an already selected operand,
//! as [`Sel::tex_offset_at`] does, so that a projective form can hand its
//! divided coordinate on (`tex_proj.rs`, not wired yet).

use super::super::ir;
use super::super::vivante::build;
use super::super::vivante::builtins::TexOp;
use super::{compose, lane_of, Sel, SelDst, SelSrc, SelectError, VReg};

/// The refusal of a gradient look-up that is not a `TexLod::Grad` on a
/// float, non-shadow result (a form handed here by mistake).
pub(super) const GRAD_NOT_SELECTED: &str = "a GC7000 gradient look-up (textureGrad) is not selected yet";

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
    /// level `0.5 * log2(max(|dPdx * size|^2, |dPdy * size|^2))` (on a cube,
    /// of the gradients projected onto the major-axis face,
    /// [`Sel::cube_grad_level`]), then `texldl` at it.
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
        let dx = self.src(ir::Src::id(ddx))?;
        let dx = self.plain(dx)?;
        let dy = self.src(ir::Src::id(ddy))?;
        let dy = self.plain(dy)?;
        let level = match dim {
            /* Two gradient lanes for 2D and 2D array (an array's layer has
             * none), three for 3D (the depth is `base_size`'s lane z). */
            ir::TexDim::D2 | ir::TexDim::D2Array => self.grad_level_rho(sampler, 2, dx, dy)?,
            ir::TexDim::D3 => self.grad_level_rho(sampler, 3, dx, dy)?,
            ir::TexDim::Cube => self.cube_grad_level(sampler, coord, dx, dy)?,
        };
        let dst = SelDst::Virtual { v: VReg(id.0), write_mask: build::WRITE_MASK_ALL };
        self.lookup(TexOp::Texldl, sampler, dst, coord, Some(level), None)
    }

    /// `0.5 * log2(max(|dPdx * size|^2, |dPdy * size|^2))` over `g` gradient
    /// lanes (nir_lower_tex.c `lower_gradient`), in lane x.
    fn grad_level_rho(&mut self, sampler: u8, g: u8, dx: SelSrc, dy: SelSrc) -> Result<SelSrc, SelectError> {
        let mask = (1u8 << g) - 1;
        let dot = if g == 3 { ir::AluOp::Fdot3 } else { ir::AluOp::Fdot2 };
        let size = self.base_size(sampler)?;
        let sizef = self.calc(ir::AluOp::I2f, mask, &[size])?;
        let sdx = self.calc(ir::AluOp::Fmul, mask, &[dx, sizef])?;
        let sdy = self.calc(ir::AluOp::Fmul, mask, &[dy, sizef])?;
        let dx2 = self.calc(dot, 0x1, &[sdx, sdx])?;
        let dy2 = self.calc(dot, 0x1, &[sdy, sdy])?;
        let m = self.calc(ir::AluOp::Fmax, 0x1, &[lane_of(dx2, 0), lane_of(dy2, 0)])?;
        let log = self.calc(ir::AluOp::Flog2, 0x1, &[lane_of(m, 0)])?;
        let half = self.float_literal(0.5)?;
        let level = self.calc(ir::AluOp::Fmul, 0x1, &[lane_of(log, 0), half])?;
        Ok(lane_of(level, 0))
    }

    /// A cube's level, as nir_lower_tex.c `lower_gradient_cube_map` works it
    /// out: the coordinate and both gradients reordered so that the major
    /// axis (the face the look-up samples: `|z|`, else `|y|`, else `|x|`
    /// largest) is lane z; the face coordinate `Q.xy / Q.z` differentiated,
    /// `dQ.xy / Q.z - (Q.xy / Q.z) * dQ.z / Q.z`; then
    /// `0.5 * log2(L * L * max(|dx|^2, |dy|^2)) - 1` with `L` the face size
    /// (the face spans [-1, 1], twice the unit the size scales).
    fn cube_grad_level(&mut self, sampler: u8, p: SelSrc, dx: SelSrc, dy: SelSrc) -> Result<SelSrc, SelectError> {
        const XYZ: u8 = 0x7;
        const XY: u8 = 0x3;
        /* The face choice. `select` (Fmax) passes its sources through as
         * bits, so the absolute values are a register of their own. */
        let ap = self.calc(ir::AluOp::Fabs, XYZ, &[p])?;
        let max_xy = self.calc(ir::AluOp::Fmax, 0x1, &[lane_of(ap, 0), lane_of(ap, 1)])?;
        let max_xz = self.calc(ir::AluOp::Fmax, 0x1, &[lane_of(ap, 0), lane_of(ap, 2)])?;
        /* `a >= b` is `b <= a`. */
        let on_z = self.calc(ir::AluOp::Fle, 0x1, &[lane_of(max_xy, 0), lane_of(ap, 2)])?;
        let on_y = self.calc(ir::AluOp::Fle, 0x1, &[lane_of(max_xz, 0), lane_of(ap, 1)])?;
        let (on_z, on_y) = (lane_of(on_z, 0), lane_of(on_y, 0));
        let q = self.major_axis_last(on_z, on_y, p)?;
        let dqx = self.major_axis_last(on_z, on_y, dx)?;
        let dqy = self.major_axis_last(on_z, on_y, dy)?;
        let rq = self.calc(ir::AluOp::Frcp, 0x1, &[lane_of(q, 2)])?;
        let rq = lane_of(rq, 0);
        let t = self.calc(ir::AluOp::Fmul, XY, &[q, rq])?;
        let face = |sel: &mut Self, d: SelSrc| -> Result<SelSrc, SelectError> {
            let tz = sel.calc(ir::AluOp::Fmul, XY, &[t, lane_of(d, 2)])?;
            let ntz = sel.calc(ir::AluOp::Fneg, XY, &[tz])?;
            let diff = sel.calc(ir::AluOp::Fadd, XY, &[d, ntz])?;
            sel.calc(ir::AluOp::Fmul, XY, &[diff, rq])
        };
        let fx = face(self, dqx)?;
        let fy = face(self, dqy)?;
        let dx2 = self.calc(ir::AluOp::Fdot2, 0x1, &[fx, fx])?;
        let dy2 = self.calc(ir::AluOp::Fdot2, 0x1, &[fy, fy])?;
        let m = self.calc(ir::AluOp::Fmax, 0x1, &[lane_of(dx2, 0), lane_of(dy2, 0)])?;
        let size = self.base_size(sampler)?;
        let l = self.calc(ir::AluOp::I2f, 0x1, &[lane_of(size, 0)])?;
        let l = lane_of(l, 0);
        let ll = self.calc(ir::AluOp::Fmul, 0x1, &[l, l])?;
        let llm = self.calc(ir::AluOp::Fmul, 0x1, &[lane_of(ll, 0), lane_of(m, 0)])?;
        let log = self.calc(ir::AluOp::Flog2, 0x1, &[lane_of(llm, 0)])?;
        let (half, minus_one) = (self.float_literal(0.5)?, self.float_literal(-1.0)?);
        let level = self.calc(ir::AluOp::Ffma, 0x1, &[lane_of(log, 0), half, minus_one])?;
        Ok(lane_of(level, 0))
    }

    /// `v` with the cube's major axis in lane z: `v` itself on a z face,
    /// `v.xzy` on a y face, `v.yzx` on an x face (`lower_gradient_cube_map`'s
    /// two `bcsel`s).
    fn major_axis_last(&mut self, on_z: SelSrc, on_y: SelSrc, v: SelSrc) -> Result<SelSrc, SelectError> {
        const XYZ: u8 = 0x7;
        let xzy = compose(v, [0, 2, 1, 1]);
        let yzx = compose(v, [1, 2, 0, 0]);
        let not_z = self.calc(ir::AluOp::Bcsel, XYZ, &[on_y, xzy, yzx])?;
        self.calc(ir::AluOp::Bcsel, XYZ, &[on_z, v, not_z])
    }
}
