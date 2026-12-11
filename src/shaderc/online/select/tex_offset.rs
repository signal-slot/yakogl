// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The offset family: a float, non-shadow, non-projective `Op::Tex` with
//! `offset: Some` on the GC7000 -- `textureOffset`, `textureLodOffset`,
//! `textureGradOffset` and `texelFetchOffset` -- and the projective offset
//! forms once [`Sel::tex_proj`] has divided. Step 4 of the dispatcher's order
//! (`tex_es3.rs`).
//!
//! # No offset in the instruction: the coordinate moves
//!
//! The GC7000UL's sampling instructions carry no texel offset. Mesa 26.2.1's
//! etnaviv lowers every offset into the coordinate before the instruction is
//! emitted, and this family does the same, form by form:
//!
//! - **`texelFetchOffset`** (`txf`): nir_lower_tex.c `lower_offset`
//!   (lines 112-159), chosen by etnaviv_nir_lower_texture.c
//!   `lower_offset_filter` (lines 428-446, `nir_texop_txf`): the offset is an
//!   integer add on the integer coordinate, never on an array's layer. Then
//!   the ordinary `txf` (`Sel::tex_fetch`'s level, `builtins::texel_fetch`).
//! - **`textureOffset` with a bias** (`txb`), and **`textureOffset` in a
//!   vertex shader** (`tex` in the vertex stage, which the front end gives
//!   here as `Lod` at a literal 0): the same `lower_offset_filter`, so
//!   nir_lower_tex.c `lower_offset` with no texture scaling: `coord +
//!   offset * rcp(float(textureSize(s, 0)))`, the layer untouched.
//! - **`textureLodOffset`** (`txl`): etnaviv_nir_lower_texture.c
//!   `lower_txl_offset` (lines 151-185): the level rounded
//!   (`floor(lod + 0.5)`), clamped to the sampler's level range, and the
//!   offset scaled by that level's size (`calculate_coord`, lines 34-73:
//!   `max(size >> level, 1)`).
//! - **`textureGradOffset`** (`txd`): `lower_txd_offset` (lines 187-252):
//!   the level `floor(log2(max(|dPdx * size|, |dPdy * size|)) + 0.5)`,
//!   clamped, then `calculate_coord`.
//! - **`textureOffset`** in a fragment shader (`tex`): `lower_tex_offset`
//!   (lines 75-149): the level the hardware would pick, computed from the
//!   coordinate's derivatives in the core's 4.4 fixed point, clamped, then
//!   `calculate_coord`.
//!
//! The pass order is Mesa's too (`etna_nir_lower_texture`, lines 448-499):
//! `nir_lower_tex` (the projective divide, `lower_txp`, then the offsets it
//! owns) before etnaviv's own offset passes, which is why [`Sel::tex_proj`]
//! divides first and hands the divided coordinate to [`Sel::tex_offset_at`].
//!
//! The sizes are the driver's per-draw constants `textureSize` already reads
//! (`SHC_VIV_CONST_TEXTURE_WIDTH` / `_HEIGHT` / `_DEPTH`, through
//! `Sel::driver_reg`, as `Sel::tex_size` does; Mesa's
//! `load_texture_size_etna`), the level range the driver's
//! `SHC_VIV_CONST_SAMPLER_LOD_MIN` / `_MAX` (Mesa's
//! `load_sampler_lod_parameters`).
//!
//! # The look-up after the move
//!
//! A bias, a level or an implicit level ends in `texldb`, `texldl` or `texld`
//! through `builtins::tex_instr`, as `Sel::tex` would emit it; a fetch in
//! `txf`. A gradient ends in `texldd` with the derivatives as Mesa hands them
//! to the instruction (`legalize_txd_derivatives`, lines 322-348: the moved
//! coordinate plus each derivative). That last step is the gradient family's
//! instruction, emitted here because [`Sel::tex_grad`] takes an `ir::Op`,
//! whose coordinate this family cannot replace; see [`Sel::grad_lookup`].

use super::super::abi::ConstSlot;
use super::super::ir;
use super::super::vivante::build;
use super::super::vivante::builtins::{self, TexInstr, TexOp};
use super::{lane_of, op_type, push_one_constant_register, Sel, SelDst, SelInstr, SelSrc, SelectError, VReg};

/// The refusal of an offset look-up on a shape this family does not take (a
/// cube, which has no offset in ES 3.00, or a non-float result the
/// dispatcher does not send here).
pub(super) const OFFSET_NOT_SELECTED: &str =
    "a GC7000 offset look-up (textureOffset, texelFetchOffset) is not selected yet";

/// `393216.0` (2^18 + 2^17): the bias that leaves a level's 4.4 fixed point
/// in a float's low mantissa bits (etnaviv_nir_lower_texture.c,
/// `lower_tex_offset`, lines 114-122).
const LOD_FIXED_POINT_BIAS: f32 = 393216.0;

impl Sel<'_> {
    /// A float, non-shadow look-up with a constant texel offset, its
    /// coordinate read from the IR.
    pub(super) fn tex_offset(&mut self, id: ir::InstrId, op: &ir::Op) -> Result<(), SelectError> {
        let ir::Op::Tex { coord, .. } = *op else {
            return Err(SelectError::Unsupported(OFFSET_NOT_SELECTED));
        };
        let c = self.src(coord)?;
        let c = self.plain(c)?;
        self.tex_offset_at(id, op, c)
    }

    /// The same look-up with its coordinate already selected: the entry the
    /// projective family hands its divided coordinate to (`proj` in `op` is
    /// then ignored; `coord` is what is sampled).
    pub(super) fn tex_offset_at(&mut self, id: ir::InstrId, op: &ir::Op, coord: SelSrc) -> Result<(), SelectError> {
        let ir::Op::Tex { dim, shadow: false, ret: ir::ScalarType::F32, sampler, lod, offset: Some(off), .. } = *op
        else {
            return Err(SelectError::Unsupported(OFFSET_NOT_SELECTED));
        };
        /* The lanes the coordinate has (an array's layer included), and the
         * ones the offset moves. */
        let (lanes, spatial) = match dim {
            ir::TexDim::D2 => (2, 2),
            ir::TexDim::D2Array => (3, 2),
            ir::TexDim::D3 => (3, 3),
            ir::TexDim::Cube => return Err(SelectError::Unsupported(OFFSET_NOT_SELECTED)),
        };
        let shape = Shape { sampler, lanes, spatial, off };
        let dst = SelDst::Virtual { v: VReg(id.0), write_mask: build::WRITE_MASK_ALL };
        match lod {
            ir::TexLod::Fetch(level) => {
                let c = self.offset_int(coord, &shape)?;
                self.fetch_at(dst, sampler, c, level)
            }
            ir::TexLod::Bias(b) => {
                let c = self.offset_scaled(coord, &shape, None)?;
                let b = self.src(b)?;
                let b = self.plain(b)?;
                self.lookup(TexOp::Texldb, sampler, dst, c, Some(b), None)
            }
            ir::TexLod::Lod(l) => {
                /* A literal level 0 is a vertex shader's `textureOffset` as
                 * the front end hands it: Mesa scales that by the base size
                 * (`lower_offset_filter`, a vertex `tex`). It is also what
                 * `lower_txl_offset` gives a literal 0, `floor(0.5)` clamped
                 * to a range that starts at 0 (the driver's LOD_MIN is 0). */
                let zero = self.const_lane(l, 0).is_some_and(|b| b & 0x7fff_ffff == 0);
                let level = if zero {
                    None
                } else {
                    let ls = self.src(l)?;
                    let ls = self.plain(ls)?;
                    let half = self.float_literal(0.5)?;
                    let r = self.calc(ir::AluOp::Fadd, 0x1, &[ls, half])?;
                    let r = self.calc(ir::AluOp::Ffloor, 0x1, &[r])?;
                    Some(self.clamp_level(sampler, r)?)
                };
                let c = self.offset_scaled(coord, &shape, level)?;
                let l = self.src(l)?;
                let l = self.plain(l)?;
                self.lookup(TexOp::Texldl, sampler, dst, c, Some(l), None)
            }
            ir::TexLod::Implicit => {
                let level = self.implicit_level(coord, &shape)?;
                let c = self.offset_scaled(coord, &shape, Some(level))?;
                self.lookup(TexOp::Texld, sampler, dst, c, None, None)
            }
            ir::TexLod::Grad { ddx, ddy } => {
                let g = if dim == ir::TexDim::D3 { 3 } else { 2 };
                let dx = self.src(ir::Src::id(ddx))?;
                let dx = self.plain(dx)?;
                let dy = self.src(ir::Src::id(ddy))?;
                let dy = self.plain(dy)?;
                let level = self.grad_level(&shape, g, dx, dy)?;
                let c = self.offset_scaled(coord, &shape, Some(level))?;
                self.grad_lookup(dst, sampler, g, c, dx, dy)
            }
        }
    }

    /// One operation into a fresh register, written in the lanes of `mask`:
    /// a native instruction as [`Sel::alu`] emits it (a scalar one once per
    /// lane), else its lowering ([`Sel::lower_one`]). The sources must carry
    /// no modifier the operation would not apply (`plain`).
    fn calc(&mut self, op: ir::AluOp, mask: u8, srcs: &[SelSrc]) -> Result<SelSrc, SelectError> {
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

    /// The sampler's base-level size, width, height and depth (an array's
    /// layers), as integers: `Sel::tex_size`'s driver register.
    fn base_size(&mut self, sampler: u8) -> Result<SelSrc, SelectError> {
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

    /// `clamp(level, min_lod, max_lod)` with the sampler's range from the
    /// driver (etnaviv_nir_lower_texture.c `clamp_lod`, lines 24-32).
    fn clamp_level(&mut self, sampler: u8, level: SelSrc) -> Result<SelSrc, SelectError> {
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
        let lo = self.calc(ir::AluOp::Fmax, 0x1, &[level, range(l[0])])?;
        self.calc(ir::AluOp::Fmin, 0x1, &[lo, range(l[1])])
    }

    /// The integer offset added to a fetch's integer coordinate, the layer
    /// left alone (nir_lower_tex.c `lower_offset`, the `nir_iadd` arm).
    fn offset_int(&mut self, coord: SelSrc, s: &Shape) -> Result<SelSrc, SelectError> {
        let k = s.offset_lanes().map(|o| o as u32);
        let k = self.int_literal_src(k, ir::SWIZZLE_IDENTITY)?;
        let c = self.calc(ir::AluOp::Iadd, s.mask(), &[coord, k])?;
        Ok(s.widen(c))
    }

    /// The offset scaled into normalised coordinates and added: by the base
    /// size when `level` is `None` (nir_lower_tex.c `lower_offset`), else by
    /// that level's size, `max(size >> level, 1)` (etnaviv
    /// `calculate_coord`). The layer's offset is 0, so its lane comes out as
    /// it went in.
    fn offset_scaled(&mut self, coord: SelSrc, s: &Shape, level: Option<SelSrc>) -> Result<SelSrc, SelectError> {
        let mask = s.mask();
        let size = self.base_size(s.sampler)?;
        let size = match level {
            None => size,
            Some(l) => {
                let li = self.calc(ir::AluOp::F2i, 0x1, &[l])?;
                let li = lane_of(li, 0);
                let shifted = self.calc(ir::AluOp::Ushr, mask, &[size, li])?;
                let one = self.int_literal_src([1; 4], ir::SWIZZLE_IDENTITY)?;
                self.calc(ir::AluOp::Imax, mask, &[shifted, one])?
            }
        };
        let sizef = self.calc(ir::AluOp::I2f, mask, &[size])?;
        let inv = self.calc(ir::AluOp::Frcp, mask, &[sizef])?;
        let k = s.offset_lanes().map(|o| (o as f32).to_bits());
        let k = self.literal_src(k, ir::SWIZZLE_IDENTITY)?;
        let c = self.calc(ir::AluOp::Ffma, mask, &[k, inv, coord])?;
        Ok(s.widen(c))
    }

    /// The level a fragment `textureOffset` samples, as Mesa's
    /// `lower_tex_offset` computes it (etnaviv_nir_lower_texture.c lines
    /// 94-142): the squared lengths of the size-scaled derivatives, their
    /// larger one's log2 halved into the core's 4.4 fixed point, rounded,
    /// clamped.
    ///
    /// One departure: Mesa converts the sign-extended fixed point with
    /// `nir_u2f32` (line 137), which turns every negative level (a magnified
    /// texture) into about 2^32 / 32 and so clamps it to the LARGEST level.
    /// The sign extension just before it (lines 127-132) is only meaningful
    /// for a signed conversion, so this is `i2f`: a negative level clamps to
    /// the sampler's minimum, as the hardware's own level selection does.
    fn implicit_level(&mut self, coord: SelSrc, s: &Shape) -> Result<SelSrc, SelectError> {
        let mask = s.mask();
        let size = self.base_size(s.sampler)?;
        let sizef = self.calc(ir::AluOp::I2f, mask, &[size])?;
        /* The squared lengths do not depend on the sign of `dy`, so the
         * per-draw y flip `Sel::alu` applies to a `dFdy` is not needed. */
        let dx = self.calc(ir::AluOp::Fddx, mask, &[coord])?;
        let dy = self.calc(ir::AluOp::Fddy, mask, &[coord])?;
        let sdx = self.calc(ir::AluOp::Fmul, mask, &[dx, sizef])?;
        let sdy = self.calc(ir::AluOp::Fmul, mask, &[dy, sizef])?;
        let dot = if s.lanes == 3 { ir::AluOp::Fdot3 } else { ir::AluOp::Fdot2 };
        let dx2 = self.calc(dot, 0x1, &[sdx, sdx])?;
        let dy2 = self.calc(dot, 0x1, &[sdy, sdy])?;
        let m = self.calc(ir::AluOp::Fmax, 0x1, &[lane_of(dx2, 0), lane_of(dy2, 0)])?;
        let raw = self.calc(ir::AluOp::Flog2, 0x1, &[lane_of(m, 0)])?;
        let (half, bias) = (self.float_literal(0.5)?, self.float_literal(LOD_FIXED_POINT_BIAS)?);
        let fixed = self.calc(ir::AluOp::Ffma, 0x1, &[lane_of(raw, 0), half, bias])?;
        let int = |sel: &mut Self, v: i32| sel.int_literal_src([v as u32; 4], ir::SWIZZLE_IDENTITY);
        let low = int(self, 0xFFFF)?;
        let masked = self.calc(ir::AluOp::Iand, 0x1, &[fixed, low])?;
        let sign_bit = int(self, 0x8000)?;
        let sign = self.calc(ir::AluOp::Iand, 0x1, &[masked, sign_bit])?;
        /* From the constant file: as an s20 immediate, -65536 would be
         * copied into a register by a `mov.s32` of an immediate, a form the
         * reference never emits (tests/encoding_vocabulary.rs). */
        let high = self.const_file_src([0xFFFF_0000; 4], ir::SWIZZLE_IDENTITY)?;
        let extended = self.calc(ir::AluOp::Ior, 0x1, &[masked, high])?;
        let quantised = self.calc(ir::AluOp::Bcsel, 0x1, &[sign, extended, masked])?;
        let levelf = self.calc(ir::AluOp::I2f, 0x1, &[quantised])?;
        let (sixteenth_half, half) = (self.float_literal(1.0 / 32.0)?, self.float_literal(0.5)?);
        let level = self.calc(ir::AluOp::Ffma, 0x1, &[levelf, sixteenth_half, half])?;
        let level = self.calc(ir::AluOp::Ffloor, 0x1, &[level])?;
        self.clamp_level(s.sampler, level)
    }

    /// The level a `textureGradOffset` samples, as Mesa's `lower_txd_offset`
    /// computes it (etnaviv_nir_lower_texture.c lines 212-245): `g` gradient
    /// lanes (two for 2D and 2D array, three for 3D).
    fn grad_level(&mut self, s: &Shape, g: u8, dx: SelSrc, dy: SelSrc) -> Result<SelSrc, SelectError> {
        let mask = (1u8 << g) - 1;
        let size = self.base_size(s.sampler)?;
        let sizef = self.calc(ir::AluOp::I2f, mask, &[size])?;
        let sdx = self.calc(ir::AluOp::Fmul, mask, &[dx, sizef])?;
        let sdy = self.calc(ir::AluOp::Fmul, mask, &[dy, sizef])?;
        /* `select` passes its sources through as bits: the absolute values
         * are made by a `mov` first (`plain`). */
        let ax = self.plain(abs(sdx))?;
        let ay = self.plain(abs(sdy))?;
        let m = self.calc(ir::AluOp::Fmax, mask, &[ax, ay])?;
        let mut r = self.calc(ir::AluOp::Fmax, 0x1, &[lane_of(m, 0), lane_of(m, 1)])?;
        if g == 3 {
            r = self.calc(ir::AluOp::Fmax, 0x1, &[lane_of(r, 0), lane_of(m, 2)])?;
        }
        let level = self.calc(ir::AluOp::Flog2, 0x1, &[lane_of(r, 0)])?;
        let half = self.float_literal(0.5)?;
        let level = self.calc(ir::AluOp::Fadd, 0x1, &[lane_of(level, 0), half])?;
        let level = self.calc(ir::AluOp::Ffloor, 0x1, &[level])?;
        self.clamp_level(s.sampler, level)
    }

    /// `texldd` on the moved coordinate, the derivatives as Mesa gives them
    /// to the instruction: the coordinate (cut to the gradient's lanes) plus
    /// each (etnaviv_nir_lower_texture.c `legalize_txd_derivatives`, lines
    /// 322-348; etnaviv_compiler_nir_emit.c `etna_emit_tex`, `nir_texop_txd`
    /// -> TEXLDD with the two in SRC1 and SRC2).
    ///
    /// This is the gradient family's instruction (`tex_grad.rs`). Its entry
    /// takes the whole `ir::Op` and reads the coordinate from the IR, so it
    /// cannot sample a moved one; once it has an entry that takes the
    /// coordinate as selected, this should call that instead.
    fn grad_lookup(
        &mut self,
        dst: SelDst,
        sampler: u8,
        g: u8,
        coord: SelSrc,
        dx: SelSrc,
        dy: SelSrc,
    ) -> Result<(), SelectError> {
        let mask = (1u8 << g) - 1;
        let px = self.calc(ir::AluOp::Fadd, mask, &[coord, dx])?;
        let py = self.calc(ir::AluOp::Fadd, mask, &[coord, dy])?;
        let w = |s: SelSrc| widen(s, g);
        self.lookup(TexOp::Texldd, sampler, dst, coord, Some(w(px)), Some(w(py)))
    }

    /// One sampling instruction through `builtins::tex_instr`.
    fn lookup(
        &mut self,
        op: TexOp,
        sampler: u8,
        dst: SelDst,
        src0: SelSrc,
        src1: Option<SelSrc>,
        src2: Option<SelSrc>,
    ) -> Result<(), SelectError> {
        self.emit_through(|out| {
            builtins::tex_instr(TexInstr { op, sampler, swizzle: [0, 1, 2, 3], dst, src0, src1, src2 }, out)
        })
    }

    /// Run a `builtins` emitter, its instructions pushed as `Sel::tex` pushes
    /// them (`push_one_constant_register`).
    fn emit_through(
        &mut self,
        f: impl FnOnce(&mut dyn FnMut(SelInstr)) -> Result<(), builtins::LowerError>,
    ) -> Result<(), SelectError> {
        let arena = self.arena;
        let mov = self.mov;
        let instrs = &mut self.instrs;
        let next = core::cell::Cell::new(self.next_vreg);
        let mut push_err = None;
        let r = f(&mut |i: SelInstr| {
            if push_err.is_none() {
                push_err = push_one_constant_register(instrs, arena, &next, mov, i).err();
            }
        });
        self.next_vreg = next.get();
        r?;
        match push_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// A fetch on the moved integer coordinate: `Sel::tex_fetch`'s level
    /// (Mesa's `legalize_txf_lod`: a literal folded into the f20 immediate,
    /// the constant file where f20 literals are misread, else one `i2f`) and
    /// `builtins::texel_fetch`.
    fn fetch_at(&mut self, dst: SelDst, sampler: u8, coord: SelSrc, lod: ir::Src) -> Result<(), SelectError> {
        let literal = match self.m.def(lod.val) {
            Some(ir::Op::ConstI32(bits)) if self.f20_literals => {
                build::Src::imm_f32(bits[usize::from(lod.swizzle[0])] as f32).ok().map(SelSrc::Physical)
            }
            Some(ir::Op::ConstI32(bits)) => {
                let level = (bits[usize::from(lod.swizzle[0])] as f32).to_bits();
                Some(self.const_file_src([level; 4], ir::SWIZZLE_IDENTITY)?)
            }
            _ => None,
        };
        let level = match literal {
            Some(imm) => imm,
            None => {
                let l = self.src(lod)?;
                let f = self.calc(ir::AluOp::I2f, build::WRITE_MASK_ALL, &[l])?;
                lane_of(f, 0)
            }
        };
        self.emit_through(|out| builtins::texel_fetch(sampler, dst, coord, level, out))
    }
}

/// What the offset arithmetic needs of the look-up.
struct Shape {
    sampler: u8,
    /// The coordinate's lanes: 2 for 2D, 3 for 3D and 2D array.
    lanes: u8,
    /// The lanes the offset moves: 2 for 2D and 2D array, 3 for 3D.
    spatial: u8,
    off: [i8; 3],
}

impl Shape {
    /// The write mask of the coordinate's lanes.
    fn mask(&self) -> u8 {
        (1u8 << self.lanes) - 1
    }

    /// The offset per coordinate lane: 0 on the layer and on the lanes the
    /// coordinate does not have (the last real lane's value there, so a
    /// literal whose lanes agree can still be one immediate).
    fn offset_lanes(&self) -> [i32; 4] {
        let mut k = [0i32; 4];
        for (l, v) in k.iter_mut().enumerate() {
            *v = if l < usize::from(self.spatial) { i32::from(self.off[l]) } else { 0 };
        }
        if self.lanes == 2 {
            k[2] = k[1];
            k[3] = k[1];
        }
        k
    }

    /// A value computed in the coordinate's lanes, read with its last lane
    /// repeated in the ones it does not have.
    fn widen(&self, s: SelSrc) -> SelSrc {
        widen(s, self.lanes)
    }
}

/// `s`, computed in its first `n` lanes, read with lane `n - 1` repeated
/// beyond them.
fn widen(s: SelSrc, n: u8) -> SelSrc {
    let last = n - 1;
    let sw = [0, 1.min(last), 2.min(last), 3.min(last)];
    match s {
        SelSrc::Virtual { v, .. } => SelSrc::Virtual { v, swizzle: sw, neg: false, abs: false },
        other => other,
    }
}

/// `|s|` on the operand's modifier.
fn abs(s: SelSrc) -> SelSrc {
    match s {
        SelSrc::Virtual { v, swizzle, .. } => SelSrc::Virtual { v, swizzle, neg: false, abs: true },
        other => other,
    }
}
