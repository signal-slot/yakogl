// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shadow family: every `Op::Tex` with `shadow: true` on the GC7000, in
//! any form (implicit, bias, explicit level, gradient, projective, offset).
//! Step 1 of the dispatcher's order (`tex_es3.rs`).
//!
//! Selected: `texture()` and `textureLod()` on `sampler2DShadow`,
//! `samplerCubeShadow` and `sampler2DArrayShadow`. The design is
//! docs/notes/gc-shadow-compare.md: a plain `texture()` is `texld` with the
//! reference in SRC2 and an explicit level `texldlpcf`, emitted through
//! `builtins::shadow_texture` (which ends in `builtins::tex_instr`); the
//! compare function rides in the sampler state (SAMP_CTRL0), not in the
//! instruction. A bias, a projective coordinate, an offset and explicit
//! gradients (`texldgpcf`) stay refused, each by its name
//! (`SHADOW_*_REFUSED` in select.rs).

use super::super::ir;
use super::tex_es3::NOT_SELECTED;
use super::{
    build, builtins, push_one_constant_register, Sel, SelDst, SelInstr, SelectError, VReg, SHADOW_BIAS_REFUSED,
    SHADOW_GRAD_REFUSED, SHADOW_OFFSET_REFUSED, SHADOW_PROJ_REFUSED,
};

impl Sel<'_> {
    /// A shadow sampler's look-up (`sampler2DShadow`, `samplerCubeShadow`,
    /// `sampler2DArrayShadow`): `builtins::shadow_texture`, one `texld` with
    /// the reference lane of the coordinate in SRC2, or one `texldlpcf` with
    /// `textureLod`'s level in SRC1 beside it. The value is one lane
    /// (docs/notes/gc-shadow-compare.md 4.2 and 4.4).
    ///
    /// The forms Mesa's etnaviv serves another way stay refused, each by its
    /// name: a bias (`texldb` with a reference, which nothing has listed), a
    /// projective coordinate (the reference would be divided with it), a
    /// constant offset and explicit gradients (`texldgpcf`, with the
    /// reference folded into the coordinate).
    pub(super) fn tex_shadow(&mut self, id: ir::InstrId, op: &ir::Op) -> Result<(), SelectError> {
        let ir::Op::Tex { shadow: true, dim, proj, sampler, coord, lod, offset, .. } = *op else {
            return Err(SelectError::Unsupported(NOT_SELECTED));
        };
        if proj {
            return Err(SelectError::Unsupported(SHADOW_PROJ_REFUSED));
        }
        if offset.is_some() {
            return Err(SelectError::Unsupported(SHADOW_OFFSET_REFUSED));
        }
        /* ir.rs, `Op::Tex`: the reference follows the coordinate, in z for
         * D2 and in w for Cube and D2Array. */
        let ref_lane = match dim {
            ir::TexDim::D2 => 2,
            ir::TexDim::Cube | ir::TexDim::D2Array => 3,
            ir::TexDim::D3 => return Err(SelectError::Unsupported("a shadow look-up on a 3D sampler")),
        };
        let level = match lod {
            ir::TexLod::Implicit => None,
            ir::TexLod::Lod(l) => Some(l),
            ir::TexLod::Bias(_) => return Err(SelectError::Unsupported(SHADOW_BIAS_REFUSED)),
            ir::TexLod::Grad { .. } => return Err(SelectError::Unsupported(SHADOW_GRAD_REFUSED)),
            ir::TexLod::Fetch(_) => return Err(SelectError::Unsupported("a texel fetch on a shadow sampler")),
        };
        let dst = SelDst::Virtual { v: VReg(id.0), write_mask: build::WRITE_MASK_ALL };
        /* A texture instruction applies no source modifier: `plain`. */
        let c = self.src(coord)?;
        let c = self.plain(c)?;
        let l = match level {
            Some(l) => {
                let l = self.src(l)?;
                Some(self.plain(l)?)
            }
            None => None,
        };
        let arena = self.arena;
        let mov = self.mov;
        let instrs = &mut self.instrs;
        let next = core::cell::Cell::new(self.next_vreg);
        let mut push_err = None;
        let r = {
            let mut out = |i: SelInstr| {
                if push_err.is_none() {
                    push_err = push_one_constant_register(instrs, arena, &next, mov, i).err();
                }
            };
            builtins::shadow_texture(sampler, dst, c, ref_lane, l, &mut out)
        };
        self.next_vreg = next.get();
        r?;
        match push_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}
