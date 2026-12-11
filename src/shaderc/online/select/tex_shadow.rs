// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shadow family: every `Op::Tex` with `shadow: true` on the GC7000, in
//! any form (implicit, bias, explicit level, gradient, projective, offset).
//! Step 1 of the dispatcher's order (`tex_es3.rs`).
//!
//! The design is docs/notes/gc-shadow-compare.md (4.2, and the brief
//! gc-shadow-compiler of section 7). The texture engine compares: the
//! function rides in the sampler state (`SAMP_CTRL0`, `src/vivante/texture.rs`),
//! and the instruction only hands it the reference. Mesa 26.2.1's etnaviv
//! (MIT, read and transcribed) for a HALTI5 core such as the GC7000UL:
//! `emit_tex` (etnaviv_compiler_nir.c) puts `nir_tex_src_comparator` in SRC2
//! and a bias or a level in SRC1; `etna_emit_tex`
//! (etnaviv_compiler_nir_emit.c) picks the opcode by NIR op alone, with
//! `is_shadow ? TEXLDGPCF : TEXLDD` for `txd` and `is_shadow ? TEXLDLPCF :
//! TEXLDL` for `txl`. So, selected here through `builtins::tex_instr`:
//!
//! | look-up on `sampler2DShadow` / `samplerCubeShadow` / `sampler2DArrayShadow` | instruction |
//! |---|---|
//! | `texture(s, P)`, fragment | `texld`, SRC0 = `P`, SRC2 = the reference |
//! | `texture(s, P, bias)` | `texldb`, SRC1 = the bias, SRC2 = the reference |
//! | `textureLod(s, P, lod)`, and `texture` in a vertex shader (level 0) | `texldlpcf`, SRC1 = the level, SRC2 = the reference |
//! | `textureGrad(s, P, dPdx, dPdy)` | `texldgpcf`, SRC0 = `P` with the reference in w, SRC1 = `P + dPdx`, SRC2 = `P + dPdy` |
//!
//! The reference is lane 2 of the IR coordinate for D2 and lane 3 for Cube
//! and D2Array (`ir.rs`, `Op::Tex`); SRC2 reads it broadcast, so SRC2's first
//! lane is the reference, as in the reference compiler's `u0.xxxx`. The
//! gradient form follows Mesa's two passes (etnaviv_nir_lower_texture.c):
//! `legalize_txd_derivatives` turns each derivative into the coordinate it
//! displaces (`coord + ddx`), and `legalize_txd_comparator` takes SRC2 for
//! the second of them and moves the reference into the coordinate's w. For a
//! cube and a 2D array that w is where the IR already has it; a 2D
//! coordinate is read `xyzz`.
//!
//! The result is one lane: the destination writes x, and `TEX_SWIZ` is the
//! identity, so x of what the texture engine returns lands in it.
//!
//! **Transcribed, not measured.** `$ETNA_SHC` (the reference `etna_shc`) was
//! not on the node that wrote this arm, so no listing was taken here. The
//! words in `tests/es3_shadow_gc.rs` that the selection is held against
//! (`texld` and `texldlpcf` with SRC2, `texldb` with SRC2, all from
//! `etna_shc` of Mesa 26.2.1) are copied from the listing another item took
//! (plan #432, item shadow-compiler, note section 4.4); `texldgpcf` has no
//! listing at all. No board has run any of these from this compiler.
//!
//! Still refused, each by its own name: a projective look-up and an offset
//! (the dispatcher hands a shadow look-up here before its proj and offset
//! transforms, so it does not arrive normalised), a texel fetch and a 3D
//! shadow look-up (neither exists in ES 3.00).

use super::super::ir;
use super::super::vivante::build;
use super::super::vivante::builtins::{self, TexInstr, TexOp};
use super::{OpType, Sel, SelDst, SelInstr, SelSrc, SelectError, VReg};

/// `textureProj*` on a shadow sampler: the reference is divided with the
/// coordinate (Mesa's `lower_txp`), which nothing here does yet.
pub(super) const SHADOW_PROJ_NOT_SELECTED: &str = "a GC7000 projective shadow look-up is not selected yet";

/// `texture*Offset` on a shadow sampler.
pub(super) const SHADOW_OFFSET_NOT_SELECTED: &str = "a GC7000 shadow look-up with an offset is not selected yet";

/// A shadow look-up ES 3.00 does not have (a 3D shadow sampler, a texel
/// fetch); a later IR change would have to bring it.
pub(super) const SHADOW_SHAPE_NOT_SELECTED: &str = "a GC7000 shadow look-up of this shape (3D, or a texel fetch) \
                                                    is not selected";

impl Sel<'_> {
    /// A look-up with `shadow: true`, whatever else it carries (the module
    /// comment's table).
    pub(super) fn tex_shadow(&mut self, id: ir::InstrId, op: &ir::Op) -> Result<(), SelectError> {
        let ir::Op::Tex { dim, proj, sampler, coord, lod, offset, .. } = *op else {
            return Err(SelectError::Unsupported(SHADOW_SHAPE_NOT_SELECTED));
        };
        if proj {
            return Err(SelectError::Unsupported(SHADOW_PROJ_NOT_SELECTED));
        }
        if offset.is_some() {
            return Err(SelectError::Unsupported(SHADOW_OFFSET_NOT_SELECTED));
        }
        /* ir.rs, `Op::Tex`: the reference follows the coordinate. `width`
         * is the coordinate's own lanes, which a gradient has too. */
        let (ref_lane, width) = match dim {
            ir::TexDim::D2 => (2, 2),
            ir::TexDim::Cube => (3, 3),
            ir::TexDim::D2Array => (3, 2),
            ir::TexDim::D3 => return Err(SelectError::Unsupported(SHADOW_SHAPE_NOT_SELECTED)),
        };
        /* One lane, x; TEX_SWIZ the identity (the module comment). */
        let dst = SelDst::Virtual { v: VReg(id.0), write_mask: 0x1 };
        /* A texture instruction applies no source modifier: `plain`. The
         * reference is in w for every shape this way (a 2D coordinate's z
         * read twice), which the gradient form needs and the others do not
         * mind: their shapes read fewer lanes. */
        let c = self.src(coord)?;
        let c = self.plain(c)?;
        let c = pick(c, [0, 1, 2, ref_lane]);
        let reference = pick(c, [3; 4]);

        let (op, src1, src2) = match lod {
            ir::TexLod::Implicit => (TexOp::Texld, None, reference),
            ir::TexLod::Bias(b) => (TexOp::Texldb, Some(self.plain_src(b)?), reference),
            ir::TexLod::Lod(l) => (TexOp::Texldlpcf, Some(self.plain_src(l)?), reference),
            ir::TexLod::Grad { ddx, ddy } => {
                let along_x = self.displaced(c, ddx, width)?;
                let along_y = self.displaced(c, ddy, width)?;
                (TexOp::Texldgpcf, Some(along_x), along_y)
            }
            ir::TexLod::Fetch(_) => return Err(SelectError::Unsupported(SHADOW_SHAPE_NOT_SELECTED)),
        };
        let t = TexInstr { op, sampler, swizzle: [0, 1, 2, 3], dst, src0: c, src1, src2: Some(src2) };
        let mut built = None;
        builtins::tex_instr(t, &mut |i| built = Some(i))?;
        match built {
            Some(i) => self.emit(i),
            None => Err(SelectError::Unsupported(SHADOW_SHAPE_NOT_SELECTED)),
        }
    }

    /// An IR source as a texture instruction reads it: no modifier.
    fn plain_src(&mut self, s: ir::Src) -> Result<SelSrc, SelectError> {
        let s = self.src(s)?;
        self.plain(s)
    }

    /// `coord + d` over the coordinate's `width` lanes, in a new register:
    /// the coordinate a derivative displaces it to, which is what a GC7000
    /// gradient operand holds (Mesa's `legalize_txd_derivatives`). The lanes
    /// past `width` repeat the last one, so no lane reads what was never
    /// written.
    fn displaced(&mut self, coord: SelSrc, d: ir::ValueId, width: usize) -> Result<SelSrc, SelectError> {
        let lanes = core::array::from_fn(|i| i.min(width - 1));
        let d = ir::Src { val: d, swizzle: lanes.map(|l| l as u8) };
        let d = self.plain_src(d)?;
        let add = build::op_id("add").ok_or(SelectError::Unsupported("the instruction set has no `add`"))?;
        let v = VReg(self.next_vreg);
        self.next_vreg += 1;
        self.emit(
            SelInstr::new(add, OpType::F32)
                .dst(SelDst::Virtual { v, write_mask: build::WRITE_MASK_ALL })
                .operand(0, pick(coord, lanes))
                .operand(1, d),
        )?;
        Ok(SelSrc::Virtual { v, swizzle: ir::SWIZZLE_IDENTITY, neg: false, abs: false })
    }
}

/// `s` read with its lanes picked: lane `i` of the result is lane
/// `lanes[i]` of `s`. An immediate is one value in every lane and its
/// swizzle bits are payload, so it is left as it is.
fn pick(s: SelSrc, lanes: [usize; 4]) -> SelSrc {
    let mut s = s;
    let apply = |sw: &[u8; 4]| lanes.map(|l| sw[l]);
    match &mut s {
        SelSrc::Virtual { swizzle, .. } | SelSrc::Input { swizzle, .. } => *swizzle = apply(swizzle),
        SelSrc::Physical(p) if p.is_immediate() => {}
        SelSrc::Physical(p) => p.swizzle = apply(&p.swizzle),
    }
    s
}
