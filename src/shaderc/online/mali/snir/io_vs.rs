// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// SPDX-FileCopyrightText: 2019 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2019 Raspberry Pi Ltd
// SPDX-FileCopyrightText: 2020-2023 Collabora, Ltd.
// SPDX-FileCopyrightText: 2025-2026 Collabora, Ltd.
// SPDX-FileCopyrightText: 2014, 2018 Intel Corporation
// SPDX-FileCopyrightText: 2023 Collabora, Ltd.
// SPDX-FileCopyrightText: 2020, 2026 Collabora Ltd.
// SPDX-FileCopyrightText: 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// SPDX-FileCopyrightText: 2015 Intel Corporation
// Derived from Mesa 26.2.1 src/compiler/nir/nir_builder.h,
// nir_lower_viewport_transform.c, nir_lower_point_size.c,
// nir_lower_io_vars_to_temporaries.c, nir_split_var_copies.c,
// nir_lower_var_copies.c,
// nir_lower_mem_access_bit_sizes.c, nir_lower_io.c (nir_io_offset_iadd),
// src/gallium/drivers/panfrost/pan_nir_lower_sysvals.c,
// src/panfrost/compiler/pan_nir_lower_vs_outputs.c and bifrost/bifrost_nir.c
// (mem_access_size_align_cb) (MIT; holders from those files' headers). The upstream part stays under its licence
// (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! The vertex shader's IO lowering on the shader NIR: step S9a of
//! docs/notes/mali-shader-nir.md (sections 5.1 to 5.3).
//!
//! Each pass is a port of Mesa 26.2.1's: the same visiting order
//! (`nir_shader_intrinsics_pass`: blocks in program order, instructions
//! with the next one saved first) and the same instructions inserted in the
//! same order, so the defs are numbered as Mesa numbers them. Where Mesa's
//! C evaluates two builder calls as arguments of one call, the order is the
//! one the drm-shim build shows (GCC evaluates such arguments right to left:
//! `nir_fclamp`'s two constants and `nir_vec4`'s channels in
//! nir_lower_viewport_transform; `nir_load_ubo`'s offset before its index
//! in panfrost_nir_lower_sysvals). A shape a pass does not port is a
//! refusal by name ([`IoVsError`]), never a different result. A pass that
//! refuses may have changed the shader already; the caller drops it.
//!
//! The builder helpers at the top (`nir_swizzle`, `nir_channel`,
//! `nir_vec`, ...) are nir_builder.h's; the fragment IO step may need the
//! same ones.

use super::*;

/// Why a vertex IO pass refused the shader: the Mesa shape it does not
/// port, by name. A core error (out of scratch, a refused opcode) passes
/// through as [`IoVsError::Core`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IoVsError {
    Core(MaliError),
    /// What the pass met that it does not port.
    Refused(&'static str),
}

impl From<MaliError> for IoVsError {
    fn from(e: MaliError) -> IoVsError {
        IoVsError::Core(e)
    }
}

type R<T> = Result<T, IoVsError>;

/// `gl_varying_slot` values the passes name (shader_enums.h).
pub mod slot {
    pub const POS: u8 = 0;
    pub const PSIZ: u8 = 12;
    pub const PRIMITIVE_ID: u8 = 21;
    pub const LAYER: u8 = 22;
    pub const VIEWPORT: u8 = 23;
    pub const VAR0: u8 = 32;
}

// ---- nir_builder.h helpers ----

/// `nir_mov_alu` (nir_builder.h:737-768) without `constant_fold_alu` (off
/// in the passes' builders): the def itself when the swizzle is the
/// identity over all its components.
pub fn mov_alu(b: &mut Builder, src: AluSrc, num_components: u8) -> Result<DefId, MaliError> {
    if b.sh.def(src.def).comps == num_components && (0..num_components).all(|i| src.swizzle[i as usize] == i) {
        return Ok(src.def);
    }
    b.alu_comps(NirOp::Mov, num_components, &[src])
}

/// `nir_swizzle` (nir_builder.h:780-797).
pub fn swizzle(b: &mut Builder, src: DefId, swiz: &[u8]) -> Result<DefId, MaliError> {
    let n = swiz.len() as u8;
    let identity = swiz.iter().enumerate().all(|(i, &s)| s == i as u8);
    if n == b.sh.def(src).comps && identity {
        return Ok(src);
    }
    mov_alu(b, AluSrc::swz(src, swiz), n)
}

/// `nir_channel`.
pub fn channel(b: &mut Builder, src: DefId, c: u8) -> Result<DefId, MaliError> {
    swizzle(b, src, &[c])
}

/// `nir_channels`: the components of `mask`, in order.
pub fn channels(b: &mut Builder, src: DefId, mask: u32) -> Result<DefId, MaliError> {
    let mut swz = [0u8; 16];
    let mut n = 0;
    for i in 0..16u8 {
        if mask & (1 << i) != 0 {
            swz[n] = i;
            n += 1;
        }
    }
    swizzle(b, src, &swz[..n])
}

/// `nir_trim_vector` (nir_builder.h:1609-1616).
pub fn trim_vector(b: &mut Builder, src: DefId, n: u8) -> Result<DefId, MaliError> {
    if b.sh.def(src).comps == n {
        return Ok(src);
    }
    channels(b, src, (1 << n) - 1)
}

/// `nir_vec` (nir_builder.h:728-731): `nir_op_vec(n)`, a `mov` for one.
pub fn vec(b: &mut Builder, comps: &[DefId]) -> Result<DefId, MaliError> {
    let op = match comps.len() {
        1 => NirOp::Mov,
        2 => NirOp::Vec2,
        3 => NirOp::Vec3,
        4 => NirOp::Vec4,
        _ => return Err(MaliError::Arithmetic),
    };
    let mut srcs = [AluSrc::from(comps[0]); 4];
    for (k, &d) in comps.iter().enumerate() {
        srcs[k] = d.into();
    }
    b.alu(op, &srcs[..comps.len()])
}

/// `_mesa_float_to_half` (util/half_float.c): round to nearest even.
fn float_to_half(v: f32) -> u16 {
    let x = v.to_bits();
    let sign = ((x >> 16) & 0x8000) as u16;
    let exp = ((x >> 23) & 0xff) as i32;
    let mant = x & 0x7f_ffff;
    if exp == 0xff {
        return sign | 0x7c00 | if mant != 0 { 0x200 } else { 0 };
    }
    let e = exp - 127 + 15;
    if e >= 0x1f {
        return sign | 0x7c00;
    }
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        let m = mant | 0x80_0000;
        let shift = (14 - e) as u32;
        let half = 1u32 << (shift - 1);
        let mut r = m >> shift;
        let rest = m & ((1 << shift) - 1);
        if rest > half || (rest == half && r & 1 != 0) {
            r += 1;
        }
        return sign | r as u16;
    }
    let mut r = ((e as u32) << 10) | (mant >> 13);
    let rest = mant & 0x1fff;
    if rest > 0x1000 || (rest == 0x1000 && r & 1 != 0) {
        r += 1;
    }
    sign | r as u16
}

/// `nir_imm_floatN_t` of 16 or 32 bits.
pub fn imm_float_n(b: &mut Builder, v: f32, bits: u8) -> R<DefId> {
    match bits {
        16 => Ok(b.imm(16, float_to_half(v) as u64)?),
        32 => Ok(b.imm_f32(v)?),
        _ => Err(IoVsError::Refused("a float constant of 64 bits")),
    }
}

/// `nir_iadd_imm` (nir_builder.h:1055-1065): `x` itself for 0.
pub fn iadd_imm(b: &mut Builder, x: DefId, y: u64) -> Result<DefId, MaliError> {
    let bits = b.sh.def(x).bits;
    let y = if bits >= 64 { y } else { y & ((1u64 << bits) - 1) };
    if y == 0 {
        return Ok(x);
    }
    let c = b.imm(bits, y)?;
    b.alu(NirOp::Iadd, &[x.into(), c.into()])
}

/// `nir_iand_imm` (nir_builder.h:1213-1225).
pub fn iand_imm(b: &mut Builder, x: DefId, y: u64) -> Result<DefId, MaliError> {
    let bits = b.sh.def(x).bits;
    let mask = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
    let y = y & mask;
    if y == 0 {
        return b.imm(bits, 0);
    }
    if y == mask {
        return Ok(x);
    }
    let c = b.imm(bits, y)?;
    b.alu(NirOp::Iand, &[x.into(), c.into()])
}

/// `nir_ine_imm` and so `nir_i2b`: `ine(x, 0)` for `y` 0.
pub fn ine_imm(b: &mut Builder, x: DefId, y: u64) -> Result<DefId, MaliError> {
    let bits = b.sh.def(x).bits;
    let c = b.imm(bits, y)?;
    b.alu(NirOp::Ine, &[x.into(), c.into()])
}

/// The instruction that defines a source's def, if it is a variable deref.
fn deref_of(sh: &Shader, d: DefId) -> Option<Deref> {
    match sh.instr(sh.def_instr(d)).kind {
        Kind::Deref(dr) => Some(dr),
        _ => None,
    }
}

/// `nir_shader_intrinsics_pass` (nir_builder.h:154-172): every intrinsic,
/// blocks in program order (`nir_foreach_block_safe`), the next
/// instruction saved before the callback (`nir_foreach_instr_safe`); on
/// progress only `preserved` metadata stays (`nir_progress`).
pub fn intrinsics_pass(sh: &mut Shader, preserved: u32, f: &mut dyn FnMut(&mut Shader, InstrId) -> R<bool>) -> R<bool> {
    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        let next_block = sh.block_cf_tree_next(b);
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            let next = sh.instr_next(i);
            if let Kind::Intrinsic { .. } = sh.instr(i).kind {
                progress |= f(sh, i)?;
            }
            i = next;
        }
        b = next_block;
    }
    if progress {
        sh.metadata_preserve(preserved);
    }
    Ok(progress)
}

/// The output a store writes and its value source, for the two forms
/// nir_lower_viewport_transform and nir_lower_point_size take
/// (`store_deref` of a shader output, `store_output`): (location, source).
fn output_store(sh: &Shader, i: InstrId) -> Option<(i32, SrcId)> {
    let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return None };
    match op {
        NirIntrinsic::StoreDeref => {
            let dr = deref_of(sh, sh.src_def(sh.instr_src(i, 0)))?;
            if dr.modes != mode::SHADER_OUT {
                return None;
            }
            Some((sh.var(dr.var).location, sh.instr_src(i, 1)))
        }
        NirIntrinsic::StoreOutput => Some((sh.io_semantics(i)?.location as i32, sh.instr_src(i, 0))),
        _ => None,
    }
}

// ---- nir_lower_viewport_transform ----

/// `MAX_W_RECIP_ABS` (nir_lower_viewport_transform.c:45).
const MAX_W_RECIP_ABS: f32 = (1i64 << 15) as f32;

/// `nir_lower_viewport_transform` (nir_lower_viewport_transform.c:47-119):
/// the position store's value becomes its screen-space form, built before
/// the store from `load_viewport_scale` and `load_viewport_offset`.
pub fn lower_viewport_transform(sh: &mut Shader) -> R<bool> {
    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Some((location, pos_src)) = output_store(sh, i) else { return Ok(false) };
        if location != slot::POS as i32 {
            return Ok(false);
        }
        let input_point = sh.src_def(pos_src);
        if sh.def(input_point).comps != 4 {
            return Err(IoVsError::Refused("a position of other than four components"));
        }
        let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
        let scale = b.intrinsic(NirIntrinsic::LoadViewportScale, 0, 32, &[], &[])?;
        let offset = b.intrinsic(NirIntrinsic::LoadViewportOffset, 0, 32, &[], &[])?;
        let w = channel(&mut b, input_point, 3)?;
        let w_recip = b.alu(NirOp::Frcp, &[w.into()])?;
        /* nir_fclamp(b, w_recip, -MAX, MAX): the arguments are built right
         * to left (the drm-shim dump has 32768 first), then fmin(fmax()). */
        let hi = b.imm_f32(MAX_W_RECIP_ABS)?;
        let lo = b.imm_f32(-MAX_W_RECIP_ABS)?;
        let clamped = b.alu(NirOp::Fmax, &[w_recip.into(), lo.into()])?;
        let w_recip = b.alu(NirOp::Fmin, &[clamped.into(), hi.into()])?;
        let xyz = trim_vector(&mut b, input_point, 3)?;
        let ndc_point = b.alu(NirOp::Fmul, &[xyz.into(), w_recip.into()])?;
        let scaled = b.alu(NirOp::Fmul, &[ndc_point.into(), scale.into()])?;
        let screen = b.alu(NirOp::Fadd, &[scaled.into(), offset.into()])?;
        /* nir_vec4's channel arguments, right to left. */
        let z = channel(&mut b, screen, 2)?;
        let y = channel(&mut b, screen, 1)?;
        let x = channel(&mut b, screen, 0)?;
        let screen_space = vec(&mut b, &[x, y, z, w_recip])?;
        sh.src_rewrite(pos_src, screen_space);
        Ok(true)
    })
}

// ---- nir_lower_point_size ----

/// `nir_lower_point_size` (nir_lower_point_size.c:36-91) with the bounds
/// Panfrost passes (bifrost_nir.c:943: min 1.0, max 0.0, so only the
/// `fmax`): the point size store's value is clamped before the store.
pub fn lower_point_size(sh: &mut Shader, min: f32, max: f32) -> R<bool> {
    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Some((location, psiz_src)) = output_store(sh, i) else { return Ok(false) };
        if location != slot::PSIZ as i32 {
            return Ok(false);
        }
        let mut psiz = sh.src_def(psiz_src);
        if sh.def(psiz).comps != 1 {
            return Err(IoVsError::Refused("a point size of more than one component"));
        }
        let bits = sh.def(psiz).bits;
        let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
        if min > 0.0 {
            let c = imm_float_n(&mut b, min, bits)?;
            psiz = b.alu(NirOp::Fmax, &[psiz.into(), c.into()])?;
        }
        if max > 0.0 {
            let c = imm_float_n(&mut b, max, bits)?;
            psiz = b.alu(NirOp::Fmin, &[psiz.into(), c.into()])?;
        }
        sh.src_rewrite(psiz_src, psiz);
        Ok(true)
    })
}

// ---- panfrost_nir_lower_sysvals ----

/// `PAN_UBO_SYSVALS` (pan_context.h:320): the UBO the sysvals are in.
pub const PAN_UBO_SYSVALS: u32 = 1;
/// `MAX_SYSVAL_COUNT` (pan_context.h:278).
pub const MAX_SYSVAL_COUNT: usize = 32;
/// `PAN_SYSVAL_VIEWPORT_SCALE`, `PAN_SYSVAL_VIEWPORT_OFFSET`
/// (pan_context.h:291-292); `PAN_SYSVAL(type, 0)` is the type itself.
pub const PAN_SYSVAL_VIEWPORT_SCALE: u32 = 1;
pub const PAN_SYSVAL_VIEWPORT_OFFSET: u32 = 2;

/// `struct panfrost_sysvals`: the sysval of each vec4 of UBO 1, in the
/// order the pass met them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sysvals {
    pub sysvals: [u32; MAX_SYSVAL_COUNT],
    pub count: usize,
}

impl Sysvals {
    /// `lookup_sysval` (pan_nir_lower_sysvals.c:15-36): the vec4 index of
    /// `sysval`, given at its first use.
    fn lookup(&mut self, sysval: u32) -> R<usize> {
        if let Some(k) = self.sysvals[..self.count].iter().position(|&s| s == sysval) {
            return Ok(k);
        }
        if self.count == MAX_SYSVAL_COUNT {
            return Err(IoVsError::Refused("more than MAX_SYSVAL_COUNT sysvals"));
        }
        self.sysvals[self.count] = sysval;
        self.count += 1;
        Ok(self.count - 1)
    }
}

/// `sysval_for_intrinsic` (pan_nir_lower_sysvals.c:38-133) for the
/// intrinsics the generated table has: the viewport ones. The others are
/// not in [`NirIntrinsic`], so no shader here holds them.
fn sysval_for_intrinsic(op: NirIntrinsic) -> Option<u32> {
    match op {
        NirIntrinsic::LoadViewportScale => Some(PAN_SYSVAL_VIEWPORT_SCALE),
        NirIntrinsic::LoadViewportOffset => Some(PAN_SYSVAL_VIEWPORT_OFFSET),
        _ => None,
    }
}

/// The constant value of a scalar source, when its def is a load_const
/// (`nir_src_is_const` and `nir_src_as_uint`).
pub fn src_as_const(sh: &Shader, s: SrcId) -> Option<u64> {
    let d = sh.src_def(s);
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } if sh.def(d).comps == 1 => Some(sh.const_values(i)[0]),
        _ => None,
    }
}

/// The part of `panfrost_nir_lower_sysvals` (pan_nir_lower_sysvals.c:
/// 223-268) after its clean-up loop: each sysval load gets a `load_ubo` of
/// UBO 1 after it, which takes its uses (the old load stays for
/// `nir_opt_dce`), and an indexed `load_ubo` of UBO 1 or above moves up by
/// one (`remap_load_ubo`, :161-181).
///
/// Mesa first runs `nir_opt_copy_prop`, `nir_opt_constant_folding` and
/// `nir_opt_dce` until none progresses (:226-235); those passes are step
/// S6a's, so the pipeline (step S7) runs that loop and then this. A vertex
/// shader without a sysval is left as it is (`uses_sysvals`, :135-159).
/// A fragment shader is refused: its blend constants sysval is the
/// fragment IO step's.
pub fn lower_sysvals(sh: &mut Shader, sysvals: &mut Sysvals) -> R<bool> {
    if sh.stage != Stage::Vertex {
        return Err(IoVsError::Refused("panfrost_nir_lower_sysvals on a fragment shader"));
    }
    *sysvals = Sysvals { sysvals: [0; MAX_SYSVAL_COUNT], count: 0 };
    let mut uses = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            match sh.instr(i).kind {
                Kind::Intrinsic { op, .. } => uses |= sysval_for_intrinsic(op).is_some(),
                Kind::Tex(n) if sh.tex(n).op == TexOp::Txs => {
                    return Err(IoVsError::Refused("a texture size query (the TEXTURE_SIZE sysval)"))
                }
                _ => {}
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    if !uses {
        return Ok(false);
    }
    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(false) };
        if op == NirIntrinsic::LoadUbo {
            /* remap_load_ubo */
            let old_idx = sh.instr_src(i, 0);
            if src_as_const(sh, old_idx).is_some_and(|v| v < PAN_UBO_SYSVALS as u64) {
                return Ok(false);
            }
            let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
            let idx = b.sh.src_def(old_idx);
            let new = iadd_imm(&mut b, idx, 1)?;
            sh.src_rewrite(old_idx, new);
            return Ok(true);
        }
        let Some(sysval) = sysval_for_intrinsic(op) else { return Ok(false) };
        let old = sh.instr(i).def;
        let (comps, bits) = (sh.def(old).comps, sh.def(old).bits);
        let vec4_index = sysvals.lookup(sysval)?;
        let ubo_offset = (vec4_index * 16) as u64;
        let mut b = Builder::at(sh, Cursor::AfterInstr(i));
        /* nir_load_ubo's arguments, right to left: the offset first. */
        let offset = b.imm(32, ubo_offset)?;
        let index = b.imm(32, PAN_UBO_SYSVALS as u64)?;
        let val = b.intrinsic(
            NirIntrinsic::LoadUbo,
            comps,
            bits,
            &[index, offset],
            &[
                Ix::Set(NirIndex::Access, 0),
                Ix::Set(NirIndex::AlignMul, bits as i32 / 8),
                Ix::Set(NirIndex::AlignOffset, 0),
                Ix::Set(NirIndex::RangeBase, 0),
                Ix::Set(NirIndex::Range, bits as i32 / 8),
            ],
        )?;
        sh.def_rewrite_uses(old, val);
        Ok(true)
    })
}

// ---- variables: nir_load_var, nir_store_var ----

/// `nir_load_var` (nir_builder.h): a deref of `var` and a `load_deref` of
/// all its components, access none.
pub fn load_var(b: &mut Builder, var: VarId) -> Result<DefId, MaliError> {
    let ty = b.sh.var(var).ty;
    let bits = ty_bits(ty);
    let deref = b.deref_var(var)?;
    b.intrinsic(NirIntrinsic::LoadDeref, ty.components() as u8, bits, &[deref], &[Ix::Set(NirIndex::Access, 0)])
}

/// `nir_store_var` (nir_builder.h, `nir_store_deref_with_access`): a
/// deref of `var` and a `store_deref` with the mask cut to the value's
/// components, access none.
pub fn store_var(b: &mut Builder, var: VarId, value: DefId, writemask: u32) -> Result<(), MaliError> {
    let comps = b.sh.def(value).comps;
    let deref = b.deref_var(var)?;
    b.intrinsic(
        NirIntrinsic::StoreDeref,
        comps,
        0,
        &[deref, value],
        &[Ix::Set(NirIndex::WriteMask, (writemask & ((1 << comps) - 1)) as i32), Ix::Set(NirIndex::Access, 0)],
    )?;
    Ok(())
}

/// The bit size of a scalar or vector type's components.
fn ty_bits(ty: Type) -> u8 {
    match ty.base {
        BaseType::Float16 => 16,
        BaseType::Bool => 1,
        _ => 32,
    }
}

// ---- pan_nir_lower_vs_outputs ----

/// `enum pan_varying_section` (pan_compiler.h:216-222).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VaryingSection {
    Position,
    Attribs,
    Special,
    Generic,
}

/// `struct pan_varying_slot` (pan_compiler.h:237-255): what the vertex
/// varying layout says of one output, by its driver location.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VaryingSlot {
    /// `gl_varying_slot`.
    pub location: u8,
    pub alu_type: AluType,
    pub ncomps: u8,
    pub section: VaryingSection,
    /// Bytes into the section (into the position header for the
    /// attribute section).
    pub offset: i32,
}

/// `ACCESS_ISTREAM_PAN`, `ACCESS_ESTREAM_PAN` (shader_enums.h).
pub const ACCESS_ISTREAM_PAN: i32 = 1 << 21;
pub const ACCESS_ESTREAM_PAN: i32 = 1 << 22;

/// `va_shader_output_from_loc` (valhall.h:197-210): position 0, the
/// attribute FIFO 1, varyings 2.
fn shader_output_bucket(location: u8) -> u32 {
    match location {
        slot::POS => 0,
        slot::PSIZ | slot::LAYER | slot::PRIMITIVE_ID => 1,
        _ => 2,
    }
}

/// `VA_SHADER_OUTPUT_COUNT`.
const SHADER_OUTPUT_COUNT: u32 = 3;
/// `PAN_MAX_VARYINGS`.
pub const PAN_MAX_VARYINGS: usize = 32;

/// What pan_nir_lower_vs_outputs gives back besides the shader.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct VsOutputs {
    /// `*needs_extended_fifo` (pan_nir_lower_vs_outputs.c:313-314).
    pub needs_extended_fifo: bool,
}

/// `valhal_writes_extended_fifo` (pan_nir_lower_vs_outputs.c:27-47)
/// without multiview.
fn writes_extended_fifo(outputs_written: u64, no_psiz: bool) -> bool {
    let bits = 1u64 << slot::PSIZ | 1u64 << slot::LAYER | 1u64 << slot::PRIMITIVE_ID;
    let mut ex = outputs_written & bits;
    if no_psiz {
        ex &= !(1u64 << slot::PSIZ);
    }
    ex != 0
}

/// `pan_res_handle` (pan_compiler.h:627-634).
fn pan_res_handle(table: u32, index: u32) -> u32 {
    (table << 24) | index
}

/// `build_attr_buf_write` (pan_nir_lower_vs_outputs.c:49-99) for view 0.
fn build_attr_buf_write(b: &mut Builder, data: DefId, s: &VaryingSlot, arch: u32) -> R<()> {
    let index = b.intrinsic(NirIntrinsic::LoadIdvsOutputBufIndexPan, 0, 32, &[], &[])?;
    let res = if s.section == VaryingSection::Generic {
        /* The varying buffer is bound at index 1 on v12+ */
        pan_res_handle(61, if arch >= 12 { 1 } else { 0 })
    } else {
        pan_res_handle(61, 0)
    };
    let index_offset = if s.section == VaryingSection::Attribs { 4 } else { 0 };
    let access = if s.section == VaryingSection::Generic { ACCESS_ESTREAM_PAN } else { ACCESS_ISTREAM_PAN };
    let index = iadd_imm(b, index, index_offset)?;
    let res = b.imm(32, res as u64)?;
    let addr = b.intrinsic(NirIntrinsic::LeaBufPan, 0, 32, &[res, index], &[])?;
    let addr = b.alu(NirOp::Pack64_2x32, &[addr.into()])?;
    let off = b.imm(64, s.offset as i64 as u64)?;
    let addr = b.alu(NirOp::Iadd, &[addr.into(), off.into()])?;
    let comps = b.sh.def(data).comps;
    let mask = Ix::Set(NirIndex::WriteMask, (1 << comps) - 1);
    if s.location == slot::PSIZ {
        b.intrinsic(
            NirIntrinsic::StoreGlobalPsizPan,
            comps,
            0,
            &[data, addr],
            &[mask, Ix::Set(NirIndex::Access, access)],
        )?;
    } else {
        let bits = b.sh.def(data).bits;
        b.intrinsic(
            NirIntrinsic::StoreGlobal,
            comps,
            0,
            &[data, addr],
            &[mask, Ix::Set(NirIndex::Access, access), Ix::Set(NirIndex::AlignMul, bits as i32 / 8)],
        )?;
    }
    Ok(())
}

/// `pan_nir_lower_vs_outputs` (pan_nir_lower_vs_outputs.c:271-345) on
/// Valhall with IDVS (arch 9 and up): each `store_output` becomes a store
/// to a function temporary `vs_out_tmp` per output (`gather_vs_outputs`,
/// :204-269), and at the end of the impl, per output bucket used
/// (position, attribute FIFO, varyings), an `if` on
/// `load_shader_output_pan` holds the buffer stores of its outputs in
/// layout order (`lower_vs_output_store`, :136-160, `build_attr_buf_write`).
///
/// `layout[i]` is the varying layout's slot at driver location `i`
/// (`pan_varying_layout_slot_at`), `None` for an empty one.
///
/// Refused by name: no IDVS or an arch before 9 (`build_attr_desc_write`
/// and `build_store_output` make intrinsics the generated table does not
/// have), an output of several slots or at an offset other than a
/// constant 0, an output the layout does not hold, a partial store with a
/// component other than 0 that fills the slot, a store of another base
/// type than the slot's first one.
pub fn lower_vs_outputs(sh: &mut Shader, arch: u32, layout: &[Option<VaryingSlot>], has_idvs: bool) -> R<VsOutputs> {
    if sh.stage != Stage::Vertex {
        return Err(IoVsError::Refused("pan_nir_lower_vs_outputs on a fragment shader"));
    }
    if arch < 9 || !has_idvs {
        return Err(IoVsError::Refused("a vertex shader without IDVS (build_attr_desc_write)"));
    }
    let mut variables = [VarId::NONE; PAN_MAX_VARYINGS];
    let mut used_buckets = 0u32;
    let mut outputs_written = 0u64;
    let progress = intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Kind::Intrinsic { op: NirIntrinsic::StoreOutput, .. } = sh.instr(i).kind else {
            return Ok(false);
        };
        /* gather_vs_outputs */
        let mask = sh.index(i, NirIndex::WriteMask).unwrap_or(0) as u32;
        let slot_idx = sh.index(i, NirIndex::Base).unwrap_or(0) as usize;
        let component = sh.index(i, NirIndex::Component).unwrap_or(0) as u32;
        let sem = sh.io_semantics(i).unwrap_or_default();
        let src_type = AluType(sh.index(i, NirIndex::SrcType).unwrap_or(0) as u8);
        used_buckets |= 1 << shader_output_bucket(sem.location);
        outputs_written |= 1u64 << (sem.location as u64 & 63);

        let stored = sh.src_def(sh.instr_src(i, 0));
        let offset_is_zero = src_as_const(sh, sh.instr_src(i, 1)) == Some(0);
        /* b->cursor = nir_instr_remove(&intr->instr) */
        let prev = sh.instr_prev(i);
        let cursor = if prev.is_none() { Cursor::BeforeBlock(sh.instr(i).block) } else { Cursor::AfterInstr(prev) };
        sh.instr_remove(i);

        /* get_or_create_var */
        if sem.num_slots != 1 {
            return Err(IoVsError::Refused("an output of several slots"));
        }
        if !offset_is_zero {
            return Err(IoVsError::Refused("an output at an indirect offset"));
        }
        let base = match src_type.base() {
            AluType::FLOAT if src_type.size() == 16 => BaseType::Float16,
            AluType::FLOAT => BaseType::Float,
            AluType::INT => BaseType::Int,
            AluType::UINT => BaseType::Uint,
            _ => return Err(IoVsError::Refused("an output of a type pan_nir_lower_vs_outputs does not store")),
        };
        if slot_idx >= PAN_MAX_VARYINGS {
            return Err(IoVsError::Refused("an output the varying layout does not hold"));
        }
        let mut var = variables[slot_idx];
        if var.is_none() {
            let Some(Some(s)) = layout.get(slot_idx) else {
                return Err(IoVsError::Refused("an output the varying layout does not hold"));
            };
            if s.section == VaryingSection::Special || s.location != sem.location {
                return Err(IoVsError::Refused("an output the varying layout does not hold"));
            }
            var = sh.var_create(Var {
                mode: mode::FUNCTION_TEMP,
                ty: Type::vec(base, s.ncomps),
                precision: 0,
                location: 0,
                location_frac: 0,
                driver_location: 0,
                name: "vs_out_tmp",
            })?;
            variables[slot_idx] = var;
        } else if sh.var(var).ty.base != base {
            return Err(IoVsError::Refused("stores of two base types to one output"));
        }
        let ncomps = sh.var(var).ty.vec;

        let mut b = Builder::at(sh, cursor);
        let mut stored = stored;
        let mut mask = mask;
        let n = b.sh.def(stored).comps;
        if n != ncomps {
            /* store_output writes a subset of the components: re-swizzle */
            let bits = b.sh.def(stored).bits;
            let undef = b.undef(1, bits)?;
            let mut channels = [undef; 4];
            if ncomps > 4 || component + n as u32 > 4 {
                return Err(IoVsError::Refused("an output wider than four components"));
            }
            for k in 0..n {
                channels[(component + k as u32) as usize] = channel(&mut b, stored, k)?;
            }
            stored = vec(&mut b, &channels[..ncomps as usize])?;
            mask <<= component;
        } else if component != 0 {
            return Err(IoVsError::Refused("a whole-slot output store at a component other than 0"));
        }
        store_var(&mut b, var, stored, mask)?;
        Ok(true)
    })?;
    if !progress {
        return Ok(VsOutputs::default());
    }
    let out = VsOutputs { needs_extended_fifo: writes_extended_fifo(outputs_written, true) };

    let at = sh.after_impl();
    let mut b = Builder::at(sh, at);
    let shader_output = b.intrinsic(NirIntrinsic::LoadShaderOutputPan, 0, 32, &[], &[])?;
    for bucket in 0..SHADER_OUTPUT_COUNT {
        if used_buckets & (1 << bucket) == 0 {
            continue;
        }
        let bit = iand_imm(&mut b, shader_output, 1 << bucket)?;
        let should_write = ine_imm(&mut b, bit, 0)?;
        let nif = b.push_if(should_write)?;
        for (idx, &var) in variables.iter().enumerate() {
            if var.is_none() {
                continue;
            }
            let Some(Some(s)) = layout.get(idx) else { continue };
            if shader_output_bucket(s.location) != bucket {
                continue;
            }
            /* lower_vs_output_store for view 0 */
            let data = load_var(&mut b, var)?;
            build_attr_buf_write(&mut b, data, s, arch)?;
        }
        b.pop_if(nif);
    }
    sh.metadata_preserve(metadata::NONE);
    Ok(out)
}

// ---- nir_lower_mem_access_bit_sizes ----

/// `nir_mem_access_size_align`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct SizeAlign {
    num_components: u32,
    bit_size: u32,
    align: u32,
}

/// `nir_combined_align` (nir.h): the largest power of two dividing both.
fn combined_align(align_mul: u32, align_offset: u32) -> u32 {
    if align_offset != 0 {
        align_mul.min(1 << align_offset.trailing_zeros())
    } else {
        align_mul
    }
}

/// `mem_access_size_align_cb` (bifrost_nir.c:775-845) for what is not
/// scratch or push constants: at most 16 bytes, split to the alignment,
/// 32-bit components when the size and alignment allow.
fn mem_access_size_align(bytes: u32, bit_size: u32, align_mul: u32, align_offset: u32) -> SizeAlign {
    let align = combined_align(align_mul, align_offset);
    let mut bytes = bytes.min(16);
    let mut required_align = bytes.next_power_of_two();
    if align < required_align {
        bytes = align;
        required_align = bytes;
    }
    let bit_size = if bytes & 1 != 0 || align == 1 {
        8
    } else if bytes & 2 != 0 || align == 2 {
        16
    } else if bit_size >= 32 {
        32
    } else {
        bit_size
    };
    SizeAlign { num_components: (bytes / (bit_size / 8)).min(4), bit_size, align: required_align }
}

/// `nir_extract_bits` (nir_builder.h:1533-1600) where every source and the
/// destination have one bit size and the first bit is a whole component:
/// the components taken with `nir_channel` and put together by `nir_vec`.
/// Other forms need the pack and unpack opcodes and are refused.
fn extract_bits(b: &mut Builder, srcs: &[DefId], first_bit: u32, n: u32, bits: u32) -> R<DefId> {
    let mut common = bits;
    for &s in srcs {
        common = common.min(b.sh.def(s).bits as u32);
    }
    if first_bit > 0 {
        common = common.min(1 << first_bit.trailing_zeros());
    }
    if common != bits || srcs.iter().any(|&s| b.sh.def(s).bits as u32 != bits) {
        return Err(IoVsError::Refused("nir_extract_bits across bit sizes"));
    }
    let mut comps = [DefId::NONE; 16];
    let (mut src_idx, mut src_start, mut src_end) = (usize::MAX, 0u32, 0u32);
    for (i, c) in comps.iter_mut().enumerate().take(n as usize) {
        let bit = first_bit + i as u32 * common;
        while bit >= src_end {
            src_idx = src_idx.wrapping_add(1);
            let s = srcs[src_idx];
            src_start = src_end;
            src_end += b.sh.def(s).bits as u32 * b.sh.def(s).comps as u32;
        }
        let rel = bit - src_start;
        *c = channel(b, srcs[src_idx], (rel / bits) as u8)?;
    }
    Ok(vec(b, &comps[..n as usize])?)
}

/// `dup_mem_intrinsic` (nir_lower_mem_access_bit_sizes.c:28-68): a copy
/// of `intrin` with the offset source `offset`, the alignment, the data
/// (for a store) and the size given, inserted at the cursor.
/// `align` is (align_mul, align_offset), `size` (num_components,
/// bit_size).
fn dup_mem_intrinsic(
    b: &mut Builder,
    intrin: InstrId,
    offset: DefId,
    align: (u32, u32),
    data: Option<DefId>,
    size: (u32, u32),
) -> R<InstrId> {
    let ((align_mul, align_offset), (num_components, bit_size)) = (align, size);
    let Kind::Intrinsic { op, const_index, .. } = b.sh.instr(intrin).kind else {
        return Err(IoVsError::Refused("a memory access that is no intrinsic"));
    };
    let info = op.info();
    let off_n =
        print::io_offset_src_number(info.name).ok_or(IoVsError::Refused("a memory access without an offset"))?;
    let mut srcs = [DefId::NONE; 4];
    let num_srcs = info.src_components.len();
    for (k, s) in srcs.iter_mut().enumerate().take(num_srcs) {
        *s = match data {
            Some(d) if k == 0 => d,
            _ if k as u32 == off_n => offset,
            _ => b.sh.src_def(b.sh.instr_src(intrin, k as u32)),
        };
    }
    let dest = if info.has_dest { Some((num_components as u8, bit_size as u8)) } else { None };
    let dup = b.sh.intrinsic_create(op, num_components as u8, &srcs[..num_srcs], dest)?;
    if let Kind::Intrinsic { const_index: ref mut ci, .. } = b.sh.instr_mut(dup).kind {
        *ci = const_index;
    }
    b.sh.set_index(dup, NirIndex::AlignMul, align_mul as i32);
    b.sh.set_index(dup, NirIndex::AlignOffset, align_offset as i32);
    if !info.has_dest {
        b.sh.set_index(dup, NirIndex::WriteMask, (1 << num_components) - 1);
    }
    b.insert(dup)?;
    Ok(dup)
}

/// `lower_mem_load` (:152-292) for loads whose chunks keep the alignment
/// (the last branch, :265-280); the shifted and the misaligned chunks are
/// refused.
fn lower_mem_load(sh: &mut Shader, intrin: InstrId) -> R<bool> {
    let def = sh.instr(intrin).def;
    let (bit_size, num_components) = (sh.def(def).bits as u32, sh.def(def).comps as u32);
    let bytes_read = num_components * (bit_size / 8);
    let align_mul = sh.index(intrin, NirIndex::AlignMul).unwrap_or(0) as u32;
    let whole_align_offset = sh.index(intrin, NirIndex::AlignOffset).unwrap_or(0) as u32;
    let whole_align = combined_align(align_mul, whole_align_offset);
    let Kind::Intrinsic { op, .. } = sh.instr(intrin).kind else { return Ok(false) };
    let off_n =
        print::io_offset_src_number(op.name()).ok_or(IoVsError::Refused("a memory access without an offset"))?;
    let offset = sh.src_def(sh.instr_src(intrin, off_n));

    let requested = mem_access_size_align(bytes_read, bit_size, align_mul, whole_align_offset);
    if requested.num_components == num_components && requested.bit_size == bit_size && requested.align <= whole_align {
        return Ok(false);
    }
    let mut b = Builder::at(sh, Cursor::AfterInstr(intrin));
    let mut chunks = [DefId::NONE; 16];
    let mut num_chunks = 0;
    let mut chunk_start = 0;
    while chunk_start < bytes_read {
        let bytes_left = bytes_read - chunk_start;
        let chunk_align_offset = (whole_align_offset + chunk_start) % align_mul;
        let requested = mem_access_size_align(bytes_left, bit_size, align_mul, chunk_align_offset);
        if align_mul < requested.align {
            return Err(IoVsError::Refused("a load that needs shifting (align_mul below the access size)"));
        }
        if !chunk_align_offset.is_multiple_of(requested.align) {
            return Err(IoVsError::Refused("a load chunk at a misaligned offset"));
        }
        /* nir_io_offset_iadd without offset_shift: nir_iadd_imm */
        let chunk_offset = iadd_imm(&mut b, offset, chunk_start as u64)?;
        let load = dup_mem_intrinsic(
            &mut b,
            intrin,
            chunk_offset,
            (align_mul, chunk_align_offset),
            None,
            (requested.num_components, requested.bit_size),
        )?;
        if num_chunks == chunks.len() {
            return Err(IoVsError::Refused("a load of more than 16 chunks"));
        }
        chunks[num_chunks] = b.sh.instr(load).def;
        num_chunks += 1;
        chunk_start += requested.num_components * (requested.bit_size / 8);
    }
    let result = extract_bits(&mut b, &chunks[..num_chunks], 0, num_components, bit_size)?;
    /* nir_def_replace */
    sh.def_rewrite_uses(def, result);
    sh.instr_remove(intrin);
    Ok(true)
}

/// `lower_mem_store` (:294-477) for stores whose chunks keep the
/// alignment (the last branch, :455-468); a chunk that would need the
/// atomics of :386-453 is refused.
fn lower_mem_store(sh: &mut Shader, intrin: InstrId) -> R<bool> {
    let value = sh.src_def(sh.instr_src(intrin, 0));
    let Kind::Intrinsic { op, num_components, .. } = sh.instr(intrin).kind else { return Ok(false) };
    let bit_size = sh.def(value).bits as u32;
    let byte_size = bit_size / 8;
    let num_components = num_components as u32;
    let bytes_written = num_components * byte_size;
    let align_mul = sh.index(intrin, NirIndex::AlignMul).unwrap_or(0) as u32;
    let whole_align_offset = sh.index(intrin, NirIndex::AlignOffset).unwrap_or(0) as u32;
    let whole_align = combined_align(align_mul, whole_align_offset);
    let off_n =
        print::io_offset_src_number(op.name()).ok_or(IoVsError::Refused("a memory access without an offset"))?;
    let offset = sh.src_def(sh.instr_src(intrin, off_n));
    let writemask = sh.index(intrin, NirIndex::WriteMask).unwrap_or(0) as u32;

    let requested = mem_access_size_align(bytes_written, bit_size, align_mul, whole_align_offset);
    if requested.num_components == num_components
        && requested.bit_size == bit_size
        && requested.align <= whole_align
        && writemask == (1 << num_components) - 1
    {
        return Ok(false);
    }
    /* the byte mask of the written components */
    let mut mask = 0u128;
    for i in 0..num_components {
        if writemask & (1 << i) != 0 {
            mask |= ((1u128 << byte_size) - 1) << (i * byte_size);
        }
    }
    let mut b = Builder::at(sh, Cursor::AfterInstr(intrin));
    while mask != 0 {
        let chunk_start = mask.trailing_zeros();
        let mut end = chunk_start + 1;
        while end < bytes_written && mask & (1 << end) != 0 {
            end += 1;
        }
        let max_chunk_bytes = end - chunk_start;
        let chunk_align_offset = (whole_align_offset + chunk_start) % align_mul;
        let chunk_align = combined_align(align_mul, chunk_align_offset);
        let requested = mem_access_size_align(max_chunk_bytes, bit_size, align_mul, chunk_align_offset);
        let chunk_bytes = requested.num_components * (requested.bit_size / 8);
        if chunk_align < requested.align || chunk_bytes > max_chunk_bytes {
            return Err(IoVsError::Refused("an unaligned store (lowered to atomics)"));
        }
        let packed = extract_bits(&mut b, &[value], chunk_start * 8, requested.num_components, requested.bit_size)?;
        let chunk_offset = iadd_imm(&mut b, offset, chunk_start as u64)?;
        dup_mem_intrinsic(
            &mut b,
            intrin,
            chunk_offset,
            (align_mul, chunk_align_offset),
            Some(packed),
            (requested.num_components, requested.bit_size),
        )?;
        mask &= !(((1u128 << chunk_bytes) - 1) << chunk_start);
    }
    sh.instr_remove(intrin);
    Ok(true)
}

/// `nir_lower_mem_access_bit_sizes` (:540-586) with Bifrost's options
/// (bifrost_nir.c:1009-1017) on the memory intrinsics the generated table
/// has: `load_ubo` and `store_global` (`store_global_psiz_pan` is no
/// memory access of the pass's modes). Each is split into the accesses
/// `mem_access_size_align_cb` allows: on a 4-byte alignment, one 32-bit
/// component at a time.
pub fn lower_mem_access_bit_sizes(sh: &mut Shader) -> R<bool> {
    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(false) };
        match op {
            NirIntrinsic::LoadUbo => lower_mem_load(sh, i),
            NirIntrinsic::StoreGlobal => lower_mem_store(sh, i),
            _ => Ok(false),
        }
    })
}

// ---- outputs written at the end: nir_lower_io_vars_to_temporaries ----

/// `nir_lower_io_vars_to_temporaries(shader, main, nir_var_shader_out)`
/// (nir_lower_io_vars_to_temporaries.c:388-470) for a vertex shader, with
/// the `nir_split_var_copies` and `nir_lower_var_copies` that follow it
/// (nir_lower_io.c:1453-1459, the note's section 4.5): every output
/// variable becomes a shader temporary named `out@<name>-temp`, which the
/// shader's derefs now point to (`create_shadow_temp`, :348-373, and
/// `nir_fixup_deref_modes`), a new output variable takes the name, and at
/// the end of the impl each temporary is copied to its output in the
/// variable list's order (`emit_output_copies_impl`, :113-147; the copy
/// at the start, from the output into the temporary, is skipped for an
/// output, :62-64). Mesa's copy is a `copy_deref` that the two copy passes
/// turn into a `load_deref` of the temporary and a `store_deref` to the
/// output, after the two derefs (`nir_copy_var` builds the source's deref
/// first); `copy_deref` is not in the generated table, so this makes that
/// form directly. The outputs' list order is the order the translation
/// created them in, which must be glsl_to_nir's.
///
/// Refused by name: an output of an array or matrix type (the copy
/// passes split those per element).
pub fn lower_outputs_to_temporaries(sh: &mut Shader) -> R<bool> {
    if sh.stage != Stage::Vertex {
        return Err(IoVsError::Refused("the vertex output model on a fragment shader"));
    }
    let n = sh.num_vars();
    let mut pairs = [(VarId::NONE, VarId::NONE); PAN_MAX_VARYINGS];
    let mut count = 0;
    for v in (0..n).map(VarId) {
        let var = *sh.var(v);
        if var.mode != mode::SHADER_OUT {
            continue;
        }
        if var.ty.array != 0 || var.ty.cols != 1 {
            return Err(IoVsError::Refused("an output of an array or matrix type"));
        }
        if count == pairs.len() {
            return Err(IoVsError::Refused("more than PAN_MAX_VARYINGS outputs"));
        }
        /* create_shadow_temp: the original becomes the temporary */
        let mut buf = [0u8; 128];
        let len = 4 + var.name.len() + 5;
        if len > buf.len() {
            return Err(IoVsError::Refused("an output name longer than 119 bytes"));
        }
        buf[..4].copy_from_slice(b"out@");
        buf[4..4 + var.name.len()].copy_from_slice(var.name.as_bytes());
        buf[4 + var.name.len()..len].copy_from_slice(b"-temp");
        let name = core::str::from_utf8(&buf[..len]).map_err(|_| IoVsError::Refused("an output name not in UTF-8"))?;
        let temp_name = sh.arena.alloc_str(name).map_err(|_| MaliError::OutOfScratch)?;
        let output = sh.var_create(var)?;
        let t = sh.var_mut(v);
        t.name = temp_name;
        t.mode = mode::SHADER_TEMP;
        pairs[count] = (output, v);
        count += 1;
    }
    if count == 0 {
        return Ok(false);
    }
    /* nir_fixup_deref_modes */
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            if let Kind::Deref(Deref { deref_type: DerefType::Var, var, .. }) = sh.instr(i).kind {
                let m = sh.var(var).mode;
                if let Kind::Deref(ref mut dr) = sh.instr_mut(i).kind {
                    dr.modes = m;
                }
            }
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }
    /* the copies before the end block's one predecessor (no jumps here) */
    let at = sh.after_impl();
    let mut bld = Builder::at(sh, at);
    for &(output, temp) in &pairs[..count] {
        let src = bld.deref_var(temp)?;
        let dst = bld.deref_var(output)?;
        let ty = bld.sh.var(temp).ty;
        let comps = ty.components() as u8;
        let value =
            bld.intrinsic(NirIntrinsic::LoadDeref, comps, ty_bits(ty), &[src], &[Ix::Set(NirIndex::Access, 0)])?;
        bld.intrinsic(
            NirIntrinsic::StoreDeref,
            comps,
            0,
            &[dst, value],
            &[Ix::Set(NirIndex::WriteMask, (1 << comps) - 1), Ix::Set(NirIndex::Access, 0)],
        )?;
    }
    sh.metadata_preserve(metadata::CONTROL_FLOW);
    Ok(true)
}

// ---- the load_ubo form of a uniform ----

/// A uniform read as `st_nir_lower_uniforms` (st_glsl_to_nir.cpp:701-720:
/// `nir_lower_io` of the uniforms with the packed layout,
/// `PackedDriverUniformStorage`) and `nir_lower_uniforms_to_ubo`
/// (nir_lower_uniforms_to_ubo.c:45-110, dword packed) leave it once the
/// offset is folded: `load_ubo` of UBO 0 at `offset` bytes, `align_mul`
/// of the dword multiplier (the offset was not a constant then), the
/// variable's range in bytes. The index constant comes first, as
/// `nir_lower_uniforms_to_ubo` builds it before the offset. The translation
/// (step S10a) places these, and gives `offset` from its own layout.
pub fn load_uniform_ubo(
    b: &mut Builder,
    comps: u8,
    bits: u8,
    offset: u32,
    range_base: u32,
    range: u32,
) -> Result<DefId, MaliError> {
    let index = b.imm(32, 0)?;
    let offset = b.imm(32, offset as u64)?;
    b.intrinsic(
        NirIntrinsic::LoadUbo,
        comps,
        bits,
        &[index, offset],
        &[
            Ix::Set(NirIndex::Access, 0),
            Ix::Set(NirIndex::AlignMul, 4.max(bits as i32 / 8)),
            Ix::Set(NirIndex::AlignOffset, 0),
            Ix::Set(NirIndex::RangeBase, range_base as i32),
            Ix::Set(NirIndex::Range, range as i32),
        ],
    )
}
