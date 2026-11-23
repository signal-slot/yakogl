// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// SPDX-FileCopyrightText: 2019 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2019 Raspberry Pi Ltd
// Derived from Mesa 26.2.1 src/compiler/nir/nir_builder.h,
// nir_lower_viewport_transform.c and nir_lower_point_size.c (MIT; holders
// from those files' headers). The upstream part stays under its licence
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
//! nir_lower_viewport_transform). A shape a pass does not port is a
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
