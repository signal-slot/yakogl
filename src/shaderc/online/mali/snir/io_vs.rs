// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// SPDX-FileCopyrightText: 2019 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2019 Raspberry Pi Ltd
// SPDX-FileCopyrightText: 2020-2023 Collabora, Ltd.
// Derived from Mesa 26.2.1 src/compiler/nir/nir_builder.h,
// nir_lower_viewport_transform.c, nir_lower_point_size.c and
// src/gallium/drivers/panfrost/pan_nir_lower_sysvals.c (MIT; holders from
// those files' headers). The upstream part stays under its licence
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
//! refusal by name ([`IoVsError`]), never a different result.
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
