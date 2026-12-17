// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The gradient family: a float, non-shadow `Op::Tex` with `TexLod::Grad`
//! (`textureGrad`) on the GC7000. Step 5 of the dispatcher's order
//! (`tex_es3.rs`); `tex_proj` and `tex_offset` hand their gradient forms
//! (`textureProjGrad`, `textureGradOffset`, `textureProjGradOffset`) on to
//! [`Sel::tex_grad`] once they have transformed the coordinate.
//!
//! Selected as Mesa's etnaviv selects `nir_texop_txd` for a HALTI core
//! (Mesa 26.2.1, read and transcribed; MIT):
//!
//! - `etnaviv_compiler_nir_emit.c` `etna_emit_tex`: `txd` is `TEXLDD`
//!   (`TEXLDGPCF` when shadow, which is `tex_shadow.rs`'s, never this
//!   file's). `etnaviv_compiler_nir.c` `emit_tex` puts the coordinate in
//!   SRC0, `nir_tex_src_ddx` in SRC1 and `nir_tex_src_ddy` in SRC2.
//! - `etnaviv_nir_lower_texture.c` `legalize_txd_derivatives`, run before:
//!   the two "derivative" sources are not the derivatives. Each is the
//!   coordinate, trimmed to the derivative's width, PLUS the derivative:
//!   SRC1 = `coord + dPdx`, SRC2 = `coord + dPdy`, the coordinate at the
//!   neighbouring pixels. So this is two `add`s and one `texldd`.
//! - No packing per shape: the coordinate goes in SRC0 unchanged (a cube's
//!   direction, a volume's `xyz`, an array's `xy` and layer in `z`), as the
//!   plain look-ups pass it (`three_lane_lookup`). The derivative width is
//!   the shape's (2 for 2D and 2D array, 3 for cube and 3D, as
//!   `ir::TexLod::Grad` states), so an array's layer is not in the sums.
//!
//! Transcribed, not measured: no reference compiler (`ETNA_SHC`) listing of
//! a `textureGrad` shader exists for this tree, and no board has run one.
//! The sums' unwritten lanes are filled by repeating the last real lane,
//! so the `texldd` reads no lane nothing wrote.

use super::super::ir;
use super::super::vivante::alloc::{OpType, SelDst, SelInstr, SelSrc, Tex, VReg};
use super::super::vivante::build;
use super::super::vivante::builtins::{self, TexInstr, TexOp};
use super::{Sel, SelectError};

/// The refusal of a look-up that reaches this family without explicit
/// gradients (a dispatcher bug, never GLSL).
pub(super) const GRAD_NOT_SELECTED: &str = "a GC7000 gradient look-up (textureGrad) is not selected yet";

impl Sel<'_> {
    /// A float, non-shadow look-up with explicit gradients: `add`, `add`,
    /// `texldd` (the module comment).
    pub(super) fn tex_grad(&mut self, id: ir::InstrId, op: &ir::Op) -> Result<(), SelectError> {
        let ir::Op::Tex { dim, shadow: false, sampler, coord, lod: ir::TexLod::Grad { ddx, ddy }, .. } = *op else {
            return Err(SelectError::Unsupported(GRAD_NOT_SELECTED));
        };
        let width: usize = match dim {
            ir::TexDim::D2 | ir::TexDim::D2Array => 2,
            ir::TexDim::D3 | ir::TexDim::Cube => 3,
        };
        /* Lanes past the derivative's width repeat its last lane. */
        let pad = |s: [u8; 4]| core::array::from_fn::<u8, 4, _>(|i| s[i.min(width - 1)]);

        let c = self.src(coord)?;
        let c = self.plain(c)?;
        let coord_trim = self.src(ir::Src { val: coord.val, swizzle: pad(coord.swizzle) })?;
        let add = build::op_id("add").ok_or(SelectError::Unsupported("the instruction set has no `add`"))?;
        let neighbour = |s: &mut Self, d: ir::ValueId| -> Result<SelSrc, SelectError> {
            let d = s.src(ir::Src { val: d, swizzle: pad(ir::SWIZZLE_IDENTITY) })?;
            let v = VReg(s.next_vreg);
            s.next_vreg += 1;
            s.emit(
                SelInstr::new(add, OpType::F32)
                    .dst(SelDst::Virtual { v, write_mask: build::WRITE_MASK_ALL })
                    .operand(0, coord_trim)
                    .operand(1, d),
            )?;
            Ok(SelSrc::Virtual { v, swizzle: ir::SWIZZLE_IDENTITY, neg: false, abs: false })
        };
        let px = neighbour(self, ddx)?;
        let py = neighbour(self, ddy)?;

        let dst = SelDst::Virtual { v: VReg(id.0), write_mask: build::WRITE_MASK_ALL };
        let mut got = None;
        builtins::tex_instr(
            TexInstr {
                op: TexOp::Texldd,
                sampler,
                swizzle: Tex::IDENTITY,
                dst,
                src0: c,
                src1: Some(px),
                src2: Some(py),
            },
            &mut |i| got = Some(i),
        )?;
        match got {
            Some(i) => self.emit(i),
            None => Err(SelectError::Unsupported(GRAD_NOT_SELECTED)),
        }
    }
}
