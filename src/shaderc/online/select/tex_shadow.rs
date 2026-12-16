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
//! # The projective and offset forms (note section 4.5)
//!
//! The dispatcher hands a shadow look-up here before the projective and
//! offset families' transforms, so this family does both itself, in Mesa's
//! pass order (`etna_nir_lower_texture`: `nir_lower_tex` first, then
//! etnaviv's own offset passes), and then selects the look-up above on the
//! moved coordinate:
//!
//! 1. **The divide** (`textureProj*`, 2D only in ES 3.00): nir_lower_tex.c
//!    `project_src` multiplies the coordinate *and the comparator* by
//!    `rcp(q)`. The IR coordinate is `(s, t, r, q)` with the reference in z
//!    and the divisor in w, so one `rcp` of w and one `mul` of all four lanes
//!    leave the quotient with the divided reference where the plain 2D
//!    look-up reads it. A gradient is not divided (`textureProjGrad`'s
//!    derivatives are of the divided coordinate already).
//! 2. **The offset**: the GC7000UL's sampling instructions carry no texel
//!    offset (`tex_offset.rs`), so the coordinate moves by `offset / size`,
//!    the layer and the reference untouched. The size is the one Mesa uses
//!    for the same form on any sampler (none of these passes looks at
//!    `is_shadow`): the base level's for a bias and a vertex `texture`
//!    (nir_lower_tex.c `lower_offset`, chosen by `lower_offset_filter`), the
//!    level's for an explicit level (`lower_txl_offset`: `floor(lod + 0.5)`
//!    clamped), a gradient (`lower_txd_offset`) and a fragment `texture`
//!    (`lower_tex_offset`, the level from the derivatives in the core's 4.4
//!    fixed point), `max(size >> level, 1)` (`calculate_coord`). That is the
//!    arithmetic `tex_offset.rs` does for the non-shadow forms, repeated here
//!    because its helpers are private to that family.
//!
//! Still refused: a texel fetch and a 3D shadow look-up (neither exists in
//! ES 3.00), and a projective look-up on a sampler other than 2D (GLSL ES
//! 3.00 has none).

use super::super::abi::ConstSlot;
use super::super::ir;
use super::super::vivante::build;
use super::super::vivante::builtins::{self, TexInstr, TexOp};
use super::{lane_of, op_type, OpType, Sel, SelDst, SelInstr, SelSrc, SelectError, VReg};

/// A shadow look-up ES 3.00 does not have (a 3D shadow sampler, a texel
/// fetch, a projective look-up on a cube or a 2D array); a later IR change
/// would have to bring it.
pub(super) const SHADOW_SHAPE_NOT_SELECTED: &str = "a GC7000 shadow look-up of this shape (3D, or a texel fetch) \
                                                    is not selected";

/// `393216.0` (2^18 + 2^17): the bias that leaves a level's 4.4 fixed point
/// in a float's low mantissa bits (etnaviv_nir_lower_texture.c,
/// `lower_tex_offset`; `tex_offset.rs` has the same constant).
const LOD_FIXED_POINT_BIAS: f32 = 393216.0;

impl Sel<'_> {
    /// A look-up with `shadow: true`, whatever else it carries (the module
    /// comment's table and its section on the projective and offset forms).
    pub(super) fn tex_shadow(&mut self, id: ir::InstrId, op: &ir::Op) -> Result<(), SelectError> {
        let ir::Op::Tex { dim, proj, sampler, coord, lod, offset, .. } = *op else {
            return Err(SelectError::Unsupported(SHADOW_SHAPE_NOT_SELECTED));
        };
        /* ir.rs, `Op::Tex`: the reference follows the coordinate. `width`
         * is the coordinate's own lanes, which a gradient has too. */
        let (ref_lane, width) = match dim {
            ir::TexDim::D2 => (2, 2),
            ir::TexDim::Cube => (3, 3),
            ir::TexDim::D2Array => (3, 2),
            ir::TexDim::D3 => return Err(SelectError::Unsupported(SHADOW_SHAPE_NOT_SELECTED)),
        };
        if matches!(lod, ir::TexLod::Fetch(_)) || (proj && dim != ir::TexDim::D2) {
            return Err(SelectError::Unsupported(SHADOW_SHAPE_NOT_SELECTED));
        }
        /* One lane, x; TEX_SWIZ the identity (the module comment). */
        let dst = SelDst::Virtual { v: VReg(id.0), write_mask: 0x1 };
        /* A texture instruction applies no source modifier: `plain`. */
        let c = self.src(coord)?;
        let mut c = self.plain(c)?;
        if proj {
            c = self.shadow_proj_divide(c)?;
        }
        /* The reference is in w for every shape this way (a 2D coordinate's
         * z read twice), which the gradient form needs and the others do not
         * mind: their shapes read fewer lanes. */
        let mut c = pick(c, [0, 1, 2, ref_lane]);
        if let Some(off) = offset {
            /* The coordinate's lanes before the reference: a 2D array's
             * layer is one of them (Mesa's `coord_components`). */
            let lanes = if dim == ir::TexDim::D2Array { 3 } else { 2 };
            let level = self.shadow_offset_level(sampler, lanes, c, lod)?;
            c = self.shadow_offset_moved(sampler, c, off, level)?;
        }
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

    /// `coord * rcp(coord.w)`, all four lanes: the coordinate and the
    /// reference divided by q (nir_lower_tex.c `project_src`, which divides
    /// the comparator too).
    fn shadow_proj_divide(&mut self, coord: SelSrc) -> Result<SelSrc, SelectError> {
        let r = self.shadow_calc(ir::AluOp::Frcp, 0x1, &[lane_of(coord, 3)])?;
        self.shadow_calc(ir::AluOp::Fmul, build::WRITE_MASK_ALL, &[coord, lane_of(r, 0)])
    }

    /// The level whose size scales the offset (the module comment): `None`
    /// for the base level (a bias, a literal level 0 -- a vertex `texture`
    /// as the front end hands it), else the level Mesa's etnaviv pass for the
    /// form computes, clamped to the sampler's range. `lanes` is the
    /// coordinate's lanes before the reference; `coord` is read in them.
    fn shadow_offset_level(
        &mut self,
        sampler: u8,
        lanes: u8,
        coord: SelSrc,
        lod: ir::TexLod,
    ) -> Result<Option<SelSrc>, SelectError> {
        let mask = (1u8 << lanes) - 1;
        let level = match lod {
            ir::TexLod::Bias(_) | ir::TexLod::Fetch(_) => return Ok(None),
            ir::TexLod::Lod(l) if self.const_lane(l, 0).is_some_and(|b| b & 0x7fff_ffff == 0) => return Ok(None),
            /* lower_txl_offset: floor(lod + 0.5). */
            ir::TexLod::Lod(l) => {
                let ls = self.plain_src(l)?;
                let half = self.float_literal(0.5)?;
                let r = self.shadow_calc(ir::AluOp::Fadd, 0x1, &[ls, half])?;
                self.shadow_calc(ir::AluOp::Ffloor, 0x1, &[r])?
            }
            /* lower_txd_offset: floor(log2(max(|dPdx * size|, |dPdy *
             * size|)) + 0.5) over the two gradient lanes ES 3.00 gives a 2D
             * and a 2D array sampler. */
            ir::TexLod::Grad { ddx, ddy } => {
                let sizef = self.shadow_base_size_f(sampler, 0x3)?;
                let dx = self.plain_src(ir::Src::id(ddx))?;
                let dy = self.plain_src(ir::Src::id(ddy))?;
                let sdx = self.shadow_calc(ir::AluOp::Fmul, 0x3, &[dx, sizef])?;
                let sdy = self.shadow_calc(ir::AluOp::Fmul, 0x3, &[dy, sizef])?;
                /* `select` passes its sources through as bits: the absolute
                 * values are made by a `mov` first (`plain`). */
                let ax = self.plain(abs(sdx))?;
                let ay = self.plain(abs(sdy))?;
                let m = self.shadow_calc(ir::AluOp::Fmax, 0x3, &[ax, ay])?;
                let r = self.shadow_calc(ir::AluOp::Fmax, 0x1, &[lane_of(m, 0), lane_of(m, 1)])?;
                let l = self.shadow_calc(ir::AluOp::Flog2, 0x1, &[lane_of(r, 0)])?;
                let half = self.float_literal(0.5)?;
                let l = self.shadow_calc(ir::AluOp::Fadd, 0x1, &[lane_of(l, 0), half])?;
                self.shadow_calc(ir::AluOp::Ffloor, 0x1, &[l])?
            }
            /* lower_tex_offset: the level the hardware picks, from the
             * coordinate's derivatives in the core's 4.4 fixed point. As in
             * `tex_offset.rs`, the sign-extended fixed point is converted
             * with `i2f` where Mesa has `u2f32` (its note: a negative level
             * clamps to the minimum, as the hardware's own selection does).
             * The squared lengths do not depend on the sign of `dy`, so the
             * per-draw y flip of a `dFdy` is not needed. */
            ir::TexLod::Implicit => {
                let sizef = self.shadow_base_size_f(sampler, mask)?;
                let dx = self.shadow_calc(ir::AluOp::Fddx, mask, &[coord])?;
                let dy = self.shadow_calc(ir::AluOp::Fddy, mask, &[coord])?;
                let sdx = self.shadow_calc(ir::AluOp::Fmul, mask, &[dx, sizef])?;
                let sdy = self.shadow_calc(ir::AluOp::Fmul, mask, &[dy, sizef])?;
                let dot = if lanes == 3 { ir::AluOp::Fdot3 } else { ir::AluOp::Fdot2 };
                let dx2 = self.shadow_calc(dot, 0x1, &[sdx, sdx])?;
                let dy2 = self.shadow_calc(dot, 0x1, &[sdy, sdy])?;
                let m = self.shadow_calc(ir::AluOp::Fmax, 0x1, &[lane_of(dx2, 0), lane_of(dy2, 0)])?;
                let raw = self.shadow_calc(ir::AluOp::Flog2, 0x1, &[lane_of(m, 0)])?;
                let (half, bias) = (self.float_literal(0.5)?, self.float_literal(LOD_FIXED_POINT_BIAS)?);
                let fixed = self.shadow_calc(ir::AluOp::Ffma, 0x1, &[lane_of(raw, 0), half, bias])?;
                let low = self.int_literal_src([0xFFFF; 4], ir::SWIZZLE_IDENTITY)?;
                let masked = self.shadow_calc(ir::AluOp::Iand, 0x1, &[fixed, low])?;
                let sign_bit = self.int_literal_src([0x8000; 4], ir::SWIZZLE_IDENTITY)?;
                let sign = self.shadow_calc(ir::AluOp::Iand, 0x1, &[masked, sign_bit])?;
                /* From the constant file: -65536 as an s20 immediate would be
                 * copied by a `mov.s32` of an immediate, a form the
                 * reference never emits (`tex_offset.rs`). */
                let high = self.const_file_src([0xFFFF_0000; 4], ir::SWIZZLE_IDENTITY)?;
                let extended = self.shadow_calc(ir::AluOp::Ior, 0x1, &[masked, high])?;
                let quantised = self.shadow_calc(ir::AluOp::Bcsel, 0x1, &[sign, extended, masked])?;
                let levelf = self.shadow_calc(ir::AluOp::I2f, 0x1, &[quantised])?;
                let (sixteenth_half, half) = (self.float_literal(1.0 / 32.0)?, self.float_literal(0.5)?);
                let level = self.shadow_calc(ir::AluOp::Ffma, 0x1, &[levelf, sixteenth_half, half])?;
                self.shadow_calc(ir::AluOp::Ffloor, 0x1, &[level])?
            }
        };
        Ok(Some(self.shadow_clamp_level(sampler, level)?))
    }

    /// The coordinate moved by `off` texels of the level `level` (the base
    /// level when `None`): `off * rcp(max(size >> level, 1)) + coord` in all
    /// four lanes, the offset 0 on the layer and the reference so they come
    /// out as they went in (Mesa's `calculate_coord`; nir_lower_tex.c
    /// `lower_offset` for the base level). The sizes read in z and w repeat
    /// the height, never an unwritten or zero lane.
    fn shadow_offset_moved(
        &mut self,
        sampler: u8,
        coord: SelSrc,
        off: [i8; 3],
        level: Option<SelSrc>,
    ) -> Result<SelSrc, SelectError> {
        let size = self.shadow_base_size(sampler)?;
        let size = match level {
            None => size,
            Some(l) => {
                let li = self.shadow_calc(ir::AluOp::F2i, 0x1, &[l])?;
                let shifted = self.shadow_calc(ir::AluOp::Ushr, 0x3, &[size, lane_of(li, 0)])?;
                let one = self.int_literal_src([1; 4], ir::SWIZZLE_IDENTITY)?;
                self.shadow_calc(ir::AluOp::Imax, 0x3, &[shifted, one])?
            }
        };
        let sizef = self.shadow_calc(ir::AluOp::I2f, 0x3, &[size])?;
        let inv = self.shadow_calc(ir::AluOp::Frcp, 0x3, &[sizef])?;
        let inv = pick(inv, [0, 1, 1, 1]);
        let k = [f32::from(off[0]), f32::from(off[1]), 0.0, 0.0].map(f32::to_bits);
        let k = self.literal_src(k, ir::SWIZZLE_IDENTITY)?;
        self.shadow_calc(ir::AluOp::Ffma, build::WRITE_MASK_ALL, &[k, inv, coord])
    }

    /// The sampler's base-level size, width, height and depth (an array's
    /// layers), as integers: `Sel::tex_size`'s driver register (Mesa's
    /// `load_texture_size_etna`).
    fn shadow_base_size(&mut self, sampler: u8) -> Result<SelSrc, SelectError> {
        let kinds = [
            crate::shaderc::SHC_VIV_CONST_TEXTURE_WIDTH,
            crate::shaderc::SHC_VIV_CONST_TEXTURE_HEIGHT,
            crate::shaderc::SHC_VIV_CONST_TEXTURE_DEPTH,
        ];
        let (reg, l) = self.driver_reg(kinds.map(|k| ConstSlot { contents: k, data: u32::from(sampler) }))?;
        let mut p = build::Src::reg(build::RGROUP_UNIFORM_0, reg);
        p.swizzle = [l[0], l[1], l[2], l[2]];
        Ok(SelSrc::Physical(p))
    }

    /// The base-level size as floats in the lanes of `mask`.
    fn shadow_base_size_f(&mut self, sampler: u8, mask: u8) -> Result<SelSrc, SelectError> {
        let size = self.shadow_base_size(sampler)?;
        self.shadow_calc(ir::AluOp::I2f, mask, &[size])
    }

    /// `clamp(level, min_lod, max_lod)` with the sampler's range from the
    /// driver (etnaviv_nir_lower_texture.c `clamp_lod`).
    fn shadow_clamp_level(&mut self, sampler: u8, level: SelSrc) -> Result<SelSrc, SelectError> {
        let kinds = [
            crate::shaderc::SHC_VIV_CONST_SAMPLER_LOD_MIN,
            crate::shaderc::SHC_VIV_CONST_SAMPLER_LOD_MAX,
            crate::shaderc::SHC_VIV_CONST_SAMPLER_LOD_BIAS,
        ];
        let (reg, l) = self.driver_reg(kinds.map(|k| ConstSlot { contents: k, data: u32::from(sampler) }))?;
        let range = |lane: u8| {
            let mut p = build::Src::reg(build::RGROUP_UNIFORM_0, reg);
            p.swizzle = [lane; 4];
            SelSrc::Physical(p)
        };
        let lo = self.shadow_calc(ir::AluOp::Fmax, 0x1, &[level, range(l[0])])?;
        self.shadow_calc(ir::AluOp::Fmin, 0x1, &[lo, range(l[1])])
    }

    /// One operation into a fresh register, written in the lanes of `mask`:
    /// the native instruction (a scalar one once per lane), else its
    /// lowering. The sources must carry no modifier the operation would not
    /// apply (`plain`). `tex_offset.rs`'s `calc`, which is private to it.
    fn shadow_calc(&mut self, op: ir::AluOp, mask: u8, srcs: &[SelSrc]) -> Result<SelSrc, SelectError> {
        let ty = op_type(op).ok_or(SelectError::Unsupported("an operation with no settled type"))?;
        let v = VReg(self.next_vreg);
        self.next_vreg += 1;
        let dst = |m: u8| SelDst::Virtual { v, write_mask: m };
        match builtins::native(op, ty) {
            Some(name) => {
                let opid = build::op_id(name).ok_or(SelectError::Unsupported(
                    "the instruction set lacks a native opcode the lowering library names",
                ))?;
                if opid.reads_one_component() {
                    for lane in (0..4u8).filter(|l| mask & (1 << l) != 0) {
                        let at = |i: usize| srcs.get(i).map(|s| lane_of(*s, lane));
                        self.scalar(op, opid, ty, dst(1 << lane), [at(0), at(1), at(2)])?;
                    }
                } else {
                    let mut i = SelInstr::new(opid, ty).dst(dst(mask));
                    for (ord, s) in srcs.iter().enumerate() {
                        i = i.operand(ord, *s);
                    }
                    /* `dsx` / `dsy` read their one source from SRC0 and SRC2
                     * (`Sel::alu`, after Mesa's etnaviv). */
                    if matches!(op, ir::AluOp::Fddx | ir::AluOp::Fddy) {
                        i = i.operand(1, srcs[0]);
                    }
                    self.emit(i)?;
                }
            }
            None => self.lower_one(op, dst(mask), srcs)?,
        }
        Ok(SelSrc::Virtual { v, swizzle: ir::SWIZZLE_IDENTITY, neg: false, abs: false })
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

/// `|s|` on the operand's modifier.
fn abs(s: SelSrc) -> SelSrc {
    match s {
        SelSrc::Virtual { v, swizzle, .. } => SelSrc::Virtual { v, swizzle, neg: false, abs: true },
        other => other,
    }
}
