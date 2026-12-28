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
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_point_size.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_mem_access_bit_sizes.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_io.c (nir_io_offset_iadd)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_io_vars_to_temporaries.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_split_var_copies.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_var_copies.c
// Upstream: Mesa 26.2.1 src/gallium/drivers/panfrost/pan_nir_lower_sysvals.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_lower_vs_outputs.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_nir.c (mem_access_size_align_cb)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom (nir_builder.h)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-Copyright: Copyright (C) 2019 Raspberry Pi Ltd (nir_lower_point_size.c)
// Upstream-Copyright: Copyright (C) 2014, 2015, 2018 Intel Corporation (nir_lower_io.c,
//    nir_lower_io_vars_to_temporaries.c, nir_split_var_copies.c, nir_lower_var_copies.c,
//    nir_lower_mem_access_bit_sizes.c)
// Upstream-Copyright: Copyright (C) 2020-2023, 2025-2026 Collabora, Ltd. (pan_nir_lower_sysvals.c,
//    nir_lower_mem_access_bit_sizes.c, pan_nir_lower_vs_outputs.c, bifrost_nir.c)
// Upstream-Copyright: Copyright (C) 2022 Alyssa Rosenzweig and Copyright (C) 2025 Arm Ltd.
//    (bifrost_nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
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
//! refusal by name ([`PassError::Refused`]), never a different result. A pass that
//! refuses may have changed the shader already; the caller drops it.
//!
//! The nir_builder.h helpers both IO steps use (`nir_swizzle`,
//! `nir_channel`, `nir_vec`, `nir_load_var`, ...) are in nir_builder.rs.

use super::nir_builder::*;
use super::*;

type R<T> = Result<T, PassError>;

/// `gl_varying_slot` values the passes name (shader_enums.h).
pub mod slot {
    pub const POS: u8 = 0;
    pub const PSIZ: u8 = 12;
    pub const PRIMITIVE_ID: u8 = 21;
    pub const LAYER: u8 = 22;
    pub const VIEWPORT: u8 = 23;
    pub const VAR0: u8 = 32;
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
        _ => Err(PassError::Refused { pass: "nir_imm_floatN_t", shape: "a float constant of 64 bits" }),
    }
}

/// The instruction that defines a source's def, if it is a variable deref.
fn deref_of(sh: &Shader, d: DefId) -> Option<Deref> {
    match sh.instr(sh.def_instr(d)).kind {
        Kind::Deref(dr) => Some(dr),
        _ => None,
    }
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
            return Err(PassError::Refused {
                pass: "nir_lower_viewport_transform",
                shape: "a position of other than four components",
            });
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
            return Err(PassError::Refused {
                pass: "nir_lower_point_size",
                shape: "a point size of more than one component",
            });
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
/// `PAN_SYSVAL_TEXTURE_SIZE` (pan_context.h:293).
pub const PAN_SYSVAL_TEXTURE_SIZE: u32 = 3;

/// A `TEXTURE_SIZE` sysval's (texture index, dimensions, is an array)
/// (`PAN_SYSVAL_ID_TO_TXS_*`, pan_context.h), or None for another sysval.
pub fn texture_size_sysval(sysval: u32) -> Option<(u32, u32, bool)> {
    let id = sysval >> 16;
    (sysval & 0xffff == PAN_SYSVAL_TEXTURE_SIZE).then_some((id & 0x7f, id >> 7 & 3, id >> 9 & 1 != 0))
}
/// `PAN_SYSVAL_BLEND_CONSTANTS` (pan_context.h:305).
pub const PAN_SYSVAL_BLEND_CONSTANTS: u32 = 16;
/// `PAN_SYSVAL_VERTEX_INSTANCE_OFFSETS` (pan_context.h:303).
pub const PAN_SYSVAL_VERTEX_INSTANCE_OFFSETS: u32 = 14;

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
            return Err(PassError::Refused {
                pass: "panfrost_nir_lower_sysvals",
                shape: "more than MAX_SYSVAL_COUNT sysvals",
            });
        }
        self.sysvals[self.count] = sysval;
        self.count += 1;
        Ok(self.count - 1)
    }
}

/// `sysval_for_intrinsic` (pan_nir_lower_sysvals.c:38-133) for the
/// intrinsics the generated table has: the viewport ones and the vertex
/// offset of `pan_nir_lower_vertex_id` (:70-71, at offset 0). The others
/// are not in [`NirIntrinsic`], so no shader here holds them.
fn sysval_for_intrinsic(op: NirIntrinsic) -> Option<u32> {
    match op {
        NirIntrinsic::LoadViewportScale => Some(PAN_SYSVAL_VIEWPORT_SCALE),
        NirIntrinsic::LoadViewportOffset => Some(PAN_SYSVAL_VIEWPORT_OFFSET),
        NirIntrinsic::LoadRawVertexOffsetPan => Some(PAN_SYSVAL_VERTEX_INSTANCE_OFFSETS),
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
/// shader without a sysval is left as it is (`uses_sysvals`, :135-159);
/// a fragment shader always uses one, the blend constants, which takes
/// the first slot (:250-254) and changes no instruction.
pub fn lower_sysvals(sh: &mut Shader, sysvals: &mut Sysvals) -> R<bool> {
    *sysvals = Sysvals { sysvals: [0; MAX_SYSVAL_COUNT], count: 0 };
    /* a fragment shader always uses the blend constants */
    let mut uses = sh.stage == Stage::Fragment;
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            match sh.instr(i).kind {
                Kind::Intrinsic { op, .. } => uses |= sysval_for_intrinsic(op).is_some(),
                /* a txs reaches here below arch 9 only: va_lower_tex_query
                 * lowers it before on v9 and up */
                Kind::Tex(n) if sh.tex(n).op == TexOp::Txs => uses = true,
                _ => {}
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    if !uses {
        return Ok(false);
    }
    if sh.stage == Stage::Fragment {
        /* the first slot is the blend constants' (:250-254) */
        sysvals.lookup(PAN_SYSVAL_BLEND_CONSTANTS)?;
    }
    instructions_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| -> R<bool> {
        let op = match sh.instr(i).kind {
            Kind::Intrinsic { op, .. } => op,
            Kind::Tex(n) if sh.tex(n).op == TexOp::Txs => {
                /* PAN_SYSVAL(TEXTURE_SIZE, PAN_TXS_SYSVAL_ID(texture_index,
                 * nir_tex_instr_dest_size - is_array, is_array)) (:197-210);
                 * the LOD is not read ("XXX: This is broken for dynamic
                 * indexing") */
                let t = *sh.tex(n);
                let dim = sh.def(sh.instr(i).def).comps as u32 - t.is_array as u32;
                let id = t.texture_index | dim << 7 | (t.is_array as u32) << 9;
                return sysval_load(sh, i, sysvals, id << 16 | PAN_SYSVAL_TEXTURE_SIZE, 0);
            }
            _ => return Ok(false),
        };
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
        sysval_load(sh, i, sysvals, sysval, 0)
    })?;
    /* the pass reports progress whenever the shader uses sysvals (:267) */
    Ok(true)
}

/// The tail of `lower` (pan_nir_lower_sysvals.c:216-225): the value
/// of instruction `i` read from `sysval`'s vec4 of UBO 1 at `offset` bytes
/// into it, by a `load_ubo` after `i` that takes its uses.
fn sysval_load(sh: &mut Shader, i: InstrId, sysvals: &mut Sysvals, sysval: u32, offset: u32) -> R<bool> {
    let old = sh.instr(i).def;
    let (comps, bits) = (sh.def(old).comps, sh.def(old).bits);
    let vec4_index = sysvals.lookup(sysval)?;
    let ubo_offset = (vec4_index * 16) as u64 + offset as u64;
    let mut b = Builder::at(sh, Cursor::AfterInstr(i));
    /* nir_load_ubo's arguments, right to left: the offset first. */
    let ubo_offset = b.imm(32, ubo_offset)?;
    let index = b.imm(32, PAN_UBO_SYSVALS as u64)?;
    let val = b.intrinsic(
        NirIntrinsic::LoadUbo,
        comps,
        bits,
        &[index, ubo_offset],
        &[
            Ix::Set(NirIndex::Access, 0),
            Ix::Set(NirIndex::AlignMul, bits as i32 / 8),
            Ix::Set(NirIndex::AlignOffset, 0),
            Ix::Set(NirIndex::RangeBase, offset as i32),
            Ix::Set(NirIndex::Range, bits as i32 / 8),
        ],
    )?;
    sh.def_rewrite_uses(old, val);
    Ok(true)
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

/// `build_attr_desc_write` (pan_nir_lower_vs_outputs.c:100-114), arch 6
/// to 8: the attribute descriptor `base`'s address and conversion for the
/// vertex and instance (`lea_attr_pan`), and a converting store of `data`
/// there.
fn build_attr_desc_write(b: &mut Builder, data: DefId, base: u32, src_type: AluType) -> R<()> {
    let index = b.imm(32, base as u64)?;
    let vertex_id = b.intrinsic(NirIntrinsic::LoadRawVertexIdPan, 0, 32, &[], &[])?;
    let instance_id = b.intrinsic(NirIntrinsic::LoadInstanceId, 0, 32, &[], &[])?;
    let ty = Ix::Set(NirIndex::SrcType, src_type.0 as i32);
    let addr_cvt = b.intrinsic(NirIntrinsic::LeaAttrPan, 0, 32, &[index, vertex_id, instance_id], &[ty])?;
    let xy = trim_vector(b, addr_cvt, 2)?;
    let addr = b.alu(NirOp::Pack64_2x32, &[xy.into()])?;
    let cvt = channel(b, addr_cvt, 2)?;
    let comps = b.sh.def(data).comps;
    b.intrinsic(NirIntrinsic::StoreGlobalCvtPan, comps, 0, &[data, addr, cvt], &[ty])?;
    Ok(())
}

/// `pan_nir_lower_vs_outputs` (pan_nir_lower_vs_outputs.c:271-345): each
/// `store_output` becomes a store
/// to a function temporary `vs_out_tmp` per output (`gather_vs_outputs`,
/// :204-269), and at the end of the impl, per output bucket used
/// (position, attribute FIFO, varyings), the buffer stores of its outputs
/// in layout order (`lower_vs_output_store`, :136-160): `build_attr_buf_write`
/// on Valhall (arch 9 and up), `build_attr_desc_write` on Bifrost (arch 6
/// to 8, which has no extended FIFO to report, :294-305). With IDVS
/// (`has_idvs`) each bucket's stores are in an `if` on
/// `load_shader_output_pan` (:308-342); without, on Bifrost, they are not.
///
/// `layout[i]` is the varying layout's slot at driver location `i`
/// (`pan_varying_layout_slot_at`), `None` for an empty one.
///
/// Refused by name: no IDVS on arch 9 and up (`build_attr_desc_write`
/// there, which this port does not make), an arch before 6
/// (`build_store_output`), an output of several slots or at an offset other
/// than a constant 0, an output the layout does not hold, a partial store
/// with a component other than 0 that fills the slot, a store of another
/// base type than the slot's first one.
pub fn lower_vs_outputs(sh: &mut Shader, arch: u32, layout: &[Option<VaryingSlot>], has_idvs: bool) -> R<VsOutputs> {
    if sh.stage != Stage::Vertex {
        return Err(PassError::Refused {
            pass: "pan_nir_lower_vs_outputs",
            shape: "pan_nir_lower_vs_outputs on a fragment shader",
        });
    }
    if !has_idvs && arch >= 9 {
        return Err(PassError::Refused {
            pass: "pan_nir_lower_vs_outputs",
            shape: "a vertex shader without IDVS on arch 9 or later (build_attr_desc_write)",
        });
    }
    if arch < 6 {
        return Err(PassError::Refused {
            pass: "pan_nir_lower_vs_outputs",
            shape: "an arch before 6 (build_store_output)",
        });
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
            return Err(PassError::Refused { pass: "pan_nir_lower_vs_outputs", shape: "an output of several slots" });
        }
        if !offset_is_zero {
            return Err(PassError::Refused {
                pass: "pan_nir_lower_vs_outputs",
                shape: "an output at an indirect offset",
            });
        }
        let base = match src_type.base() {
            AluType::FLOAT if src_type.size() == 16 => BaseType::Float16,
            AluType::FLOAT => BaseType::Float,
            AluType::INT => BaseType::Int,
            AluType::UINT => BaseType::Uint,
            _ => {
                return Err(PassError::Refused {
                    pass: "pan_nir_lower_vs_outputs",
                    shape: "an output of a type pan_nir_lower_vs_outputs does not store",
                })
            }
        };
        if slot_idx >= PAN_MAX_VARYINGS {
            return Err(PassError::Refused {
                pass: "pan_nir_lower_vs_outputs",
                shape: "an output the varying layout does not hold",
            });
        }
        let mut var = variables[slot_idx];
        if var.is_none() {
            let Some(Some(s)) = layout.get(slot_idx) else {
                return Err(PassError::Refused {
                    pass: "pan_nir_lower_vs_outputs",
                    shape: "an output the varying layout does not hold",
                });
            };
            if s.section == VaryingSection::Special || s.location != sem.location {
                return Err(PassError::Refused {
                    pass: "pan_nir_lower_vs_outputs",
                    shape: "an output the varying layout does not hold",
                });
            }
            var = sh.var_create(Var {
                mode: mode::FUNCTION_TEMP,
                ty: Type::vec(base, s.ncomps),
                precision: 0,
                location: 0,
                location_frac: 0,
                driver_location: 0,
                interpolation: 0,
                centroid: false,
                name: "vs_out_tmp",
            })?;
            variables[slot_idx] = var;
        } else if sh.var(var).ty.base != base {
            return Err(PassError::Refused {
                pass: "pan_nir_lower_vs_outputs",
                shape: "stores of two base types to one output",
            });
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
                return Err(PassError::Refused {
                    pass: "pan_nir_lower_vs_outputs",
                    shape: "an output wider than four components",
                });
            }
            for k in 0..n {
                channels[(component + k as u32) as usize] = channel(&mut b, stored, k)?;
            }
            stored = vec(&mut b, &channels[..ncomps as usize])?;
            mask <<= component;
        } else if component != 0 {
            return Err(PassError::Refused {
                pass: "pan_nir_lower_vs_outputs",
                shape: "a whole-slot output store at a component other than 0",
            });
        }
        store_var(&mut b, var, stored, mask)?;
        Ok(true)
    })?;
    if !progress {
        return Ok(VsOutputs::default());
    }
    let out = VsOutputs { needs_extended_fifo: arch >= 9 && writes_extended_fifo(outputs_written, true) };

    let at = sh.after_impl();
    let mut b = Builder::at(sh, at);
    let shader_output =
        if has_idvs { Some(b.intrinsic(NirIntrinsic::LoadShaderOutputPan, 0, 32, &[], &[])?) } else { None };
    for bucket in 0..SHADER_OUTPUT_COUNT {
        if used_buckets & (1 << bucket) == 0 {
            continue;
        }
        let nif = match shader_output {
            Some(shader_output) => {
                let bit = iand_imm(&mut b, shader_output, 1 << bucket)?;
                let should_write = ine_imm(&mut b, bit, 0)?;
                Some(b.push_if(should_write)?)
            }
            None => None,
        };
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
            if arch >= 9 {
                build_attr_buf_write(&mut b, data, s, arch)?;
            } else {
                /* nir_get_nir_type_for_glsl_type of the variable's type */
                let ty = b.sh.var(var).ty;
                let src_type = match ty.base {
                    BaseType::Float16 => AluType::FLOAT16,
                    BaseType::Float => AluType::FLOAT32,
                    BaseType::Int => AluType::INT32,
                    _ => AluType::UINT32,
                };
                build_attr_desc_write(&mut b, data, idx as u32, src_type)?;
            }
        }
        if let Some(nif) = nif {
            b.pop_if(nif);
        }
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

/// `bytes_can_straddle_boundary` (bifrost_nir.c:662-674): whether
/// `bytes` at `k * align_mul + align_off` may cross a multiple of
/// `boundary`.
fn bytes_can_straddle_boundary(bytes: u32, align_mul: u32, align_off: u32, boundary: u32) -> bool {
    if align_mul >= boundary {
        (align_off % boundary) + bytes > boundary
    } else {
        align_off + bytes > align_mul
    }
}

/// `scratch_access_size_align_v9` (bifrost_nir.c:696-705) with
/// `size_align_for_bytes` (:676-694): the G610 is v10, where a scratch
/// access never straddles 16 bytes; the bit size is the largest power of
/// two that divides the bytes, at most the access's own.
fn scratch_access_size_align_v9(bytes: u32, bit_size: u32, align_mul: u32, align_off: u32) -> SizeAlign {
    let mut bytes = bytes;
    while bytes_can_straddle_boundary(bytes, align_mul, align_off, 16) {
        bytes -= 1;
    }
    let bytes_max_bit_size = 8 << bytes.trailing_zeros();
    let bit_size = bit_size.min(bytes_max_bit_size).min(64);
    SizeAlign { num_components: bytes * 8 / bit_size, bit_size, align: combined_align(align_mul, align_off) }
}

/// `mem_access_size_align_cb` (bifrost_nir.c:775-845) for what is not
/// push constants: at most 16 bytes; scratch from arch 9 up by
/// [`scratch_access_size_align_v9`]; the rest, scratch before arch 9 among
/// it, split to the alignment, 32-bit components when the size and
/// alignment allow.
fn mem_access_size_align(
    arch: u32,
    op: NirIntrinsic,
    bytes: u32,
    bit_size: u32,
    align_mul: u32,
    align_offset: u32,
) -> SizeAlign {
    let align = combined_align(align_mul, align_offset);
    let mut bytes = bytes.min(16);
    if arch >= 9 && matches!(op, NirIntrinsic::LoadScratch | NirIntrinsic::StoreScratch) {
        return scratch_access_size_align_v9(bytes, bit_size, align_mul, align_offset);
    }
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
    let Kind::Intrinsic { op, .. } = b.sh.instr(intrin).kind else {
        return Err(PassError::Refused {
            pass: "nir_lower_mem_access_bit_sizes",
            shape: "a memory access that is no intrinsic",
        });
    };
    let info = op.info();
    let off_n = print::io_offset_src_number(info.name).ok_or(PassError::Refused {
        pass: "nir_lower_mem_access_bit_sizes",
        shape: "a memory access without an offset",
    })?;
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
    /* the same opcode: slot for slot */
    for k in 0..info.num_index_slots as usize {
        let v = b.sh.const_indices(intrin)[k];
        b.sh.const_indices_mut(dup)[k] = v;
    }
    b.sh.set_index(dup, NirIndex::AlignMul, align_mul as i32);
    b.sh.set_index(dup, NirIndex::AlignOffset, align_offset as i32);
    if !info.has_dest {
        b.sh.set_index(dup, NirIndex::WriteMask, (1 << num_components) - 1);
    }
    b.insert(dup)?;
    Ok(dup)
}

/// A chunk of another bit size than the access: `nir_extract_bits` would
/// split or join its components with the pack and unpack operations. No
/// GLES access here needs it (Bifrost's callback asks for the access's own
/// size on its alignment), and no Mesa print checks the form, so it is
/// refused.
const SPLIT_ACROSS_BIT_SIZES: PassError = PassError::Refused {
    pass: "nir_lower_mem_access_bit_sizes",
    shape: "a chunk of another bit size than the access (no Mesa print checks nir_extract_bits' repacking here)",
};

/// `lower_mem_load` (:152-292) for loads whose chunks keep the alignment
/// (the last branch, :265-280); the shifted and the misaligned chunks are
/// refused.
fn lower_mem_load(sh: &mut Shader, intrin: InstrId, arch: u32) -> R<bool> {
    let def = sh.instr(intrin).def;
    let (bit_size, num_components) = (sh.def(def).bits as u32, sh.def(def).comps as u32);
    let bytes_read = num_components * (bit_size / 8);
    let align_mul = sh.index(intrin, NirIndex::AlignMul).unwrap_or(0) as u32;
    let whole_align_offset = sh.index(intrin, NirIndex::AlignOffset).unwrap_or(0) as u32;
    let whole_align = combined_align(align_mul, whole_align_offset);
    let Kind::Intrinsic { op, .. } = sh.instr(intrin).kind else { return Ok(false) };
    let off_n = print::io_offset_src_number(op.name()).ok_or(PassError::Refused {
        pass: "nir_lower_mem_access_bit_sizes",
        shape: "a memory access without an offset",
    })?;
    let offset = sh.src_def(sh.instr_src(intrin, off_n));

    let requested = mem_access_size_align(arch, op, bytes_read, bit_size, align_mul, whole_align_offset);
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
        let requested = mem_access_size_align(arch, op, bytes_left, bit_size, align_mul, chunk_align_offset);
        if align_mul < requested.align {
            return Err(PassError::Refused {
                pass: "nir_lower_mem_access_bit_sizes",
                shape: "a load that needs shifting (align_mul below the access size)",
            });
        }
        if !chunk_align_offset.is_multiple_of(requested.align) {
            return Err(PassError::Refused {
                pass: "nir_lower_mem_access_bit_sizes",
                shape: "a load chunk at a misaligned offset",
            });
        }
        if requested.bit_size != bit_size {
            return Err(SPLIT_ACROSS_BIT_SIZES);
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
            return Err(PassError::Refused {
                pass: "nir_lower_mem_access_bit_sizes",
                shape: "a load of more than 16 chunks",
            });
        }
        chunks[num_chunks] = b.sh.instr(load).def;
        num_chunks += 1;
        chunk_start += requested.num_components * (requested.bit_size / 8);
    }
    let result =
        extract_bits(&mut b, &chunks[..num_chunks], 0, num_components, bit_size, "nir_lower_mem_access_bit_sizes")?;
    /* nir_def_replace */
    sh.def_rewrite_uses(def, result);
    sh.instr_remove(intrin);
    Ok(true)
}

/// `lower_mem_store` (:294-477) for stores whose chunks keep the
/// alignment (the last branch, :455-468); a chunk that would need the
/// atomics of :386-453 is refused.
fn lower_mem_store(sh: &mut Shader, intrin: InstrId, arch: u32) -> R<bool> {
    let value = sh.src_def(sh.instr_src(intrin, 0));
    let Kind::Intrinsic { op, num_components, .. } = sh.instr(intrin).kind else { return Ok(false) };
    let bit_size = sh.def(value).bits as u32;
    let byte_size = bit_size / 8;
    let num_components = num_components as u32;
    let bytes_written = num_components * byte_size;
    let align_mul = sh.index(intrin, NirIndex::AlignMul).unwrap_or(0) as u32;
    let whole_align_offset = sh.index(intrin, NirIndex::AlignOffset).unwrap_or(0) as u32;
    let whole_align = combined_align(align_mul, whole_align_offset);
    let off_n = print::io_offset_src_number(op.name()).ok_or(PassError::Refused {
        pass: "nir_lower_mem_access_bit_sizes",
        shape: "a memory access without an offset",
    })?;
    let offset = sh.src_def(sh.instr_src(intrin, off_n));
    let writemask = sh.index(intrin, NirIndex::WriteMask).unwrap_or(0) as u32;

    let requested = mem_access_size_align(arch, op, bytes_written, bit_size, align_mul, whole_align_offset);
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
        let requested = mem_access_size_align(arch, op, max_chunk_bytes, bit_size, align_mul, chunk_align_offset);
        let chunk_bytes = requested.num_components * (requested.bit_size / 8);
        if chunk_align < requested.align || chunk_bytes > max_chunk_bytes {
            return Err(PassError::Refused {
                pass: "nir_lower_mem_access_bit_sizes",
                shape: "an unaligned store (lowered to atomics)",
            });
        }
        if requested.bit_size != bit_size {
            return Err(SPLIT_ACROSS_BIT_SIZES);
        }
        let packed = extract_bits(
            &mut b,
            &[value],
            chunk_start * 8,
            requested.num_components,
            requested.bit_size,
            "nir_lower_mem_access_bit_sizes",
        )?;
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
/// component at a time. `arch`: `pan_arch(gpu_id)`.
pub fn lower_mem_access_bit_sizes(sh: &mut Shader, arch: u32) -> R<bool> {
    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(false) };
        match op {
            NirIntrinsic::LoadUbo | NirIntrinsic::LoadScratch => lower_mem_load(sh, i, arch),
            NirIntrinsic::StoreGlobal | NirIntrinsic::StoreScratch => lower_mem_store(sh, i, arch),
            _ => Ok(false),
        }
    })
}

// ---- outputs written at the end: nir_lower_io_vars_to_temporaries ----

/// `nir_lower_io_vars_to_temporaries(shader, main, nir_var_shader_out)`
/// (nir_lower_io_vars_to_temporaries.c:388-470) for a vertex or fragment
/// shader (the two take the same path: no output here is an
/// `fb_fetch_output`, which would be copied in at the start), with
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
/// first); for a vector this makes that form directly. An array output's
/// copy is split as `nir_split_var_copies` does (`split_deref_copy_instr`,
/// nir_split_var_copies.c:60-82: a `copy_deref` of two array wildcards,
/// the source's built first as the reference build evaluates arguments
/// right to left) and lowered per element by `nir_lower_var_copies`
/// ([`super::lower_var_copies::lower_var_copies`]). The outputs' list
/// order is the order the translation created them in, which must be
/// glsl_to_nir's.
///
/// A matrix output's copy is split by column as an array's
/// (`split_deref_copy_instr` takes a matrix as it takes an array). Refused
/// by name: an output of an array of matrices; one of a structure type (`nir_split_var_copies` splits its copy by field,
/// and the fields here are only those a print names,
/// [`super::StructEntry`]); one of an unsized array type (its copy has no
/// element).
pub fn lower_outputs_to_temporaries(sh: &mut Shader) -> R<bool> {
    let n = sh.num_vars();
    let mut pairs = [(VarId::NONE, VarId::NONE); PAN_MAX_VARYINGS];
    let mut count = 0;
    for v in (0..n).map(VarId) {
        let var = *sh.var(v);
        if var.mode != mode::SHADER_OUT {
            continue;
        }
        if var.ty.holds_struct() {
            return Err(PassError::Refused {
                pass: "nir_lower_io_vars_to_temporaries",
                shape: "an output of a structure type",
            });
        }
        if var.ty.is_unsized_array() {
            return Err(PassError::Refused {
                pass: "nir_lower_io_vars_to_temporaries",
                shape: "an output of an unsized array type",
            });
        }
        if var.ty.cols != 1 && var.ty.array != 0 {
            return Err(PassError::Refused {
                pass: "nir_lower_io_vars_to_temporaries",
                shape: "an output of an array of matrices",
            });
        }
        if count == pairs.len() {
            return Err(PassError::Refused {
                pass: "nir_lower_io_vars_to_temporaries",
                shape: "more than PAN_MAX_VARYINGS outputs",
            });
        }
        /* create_shadow_temp: the original becomes the temporary */
        let mut buf = [0u8; 128];
        let len = 4 + var.name.len() + 5;
        if len > buf.len() {
            return Err(PassError::Refused {
                pass: "nir_lower_io_vars_to_temporaries",
                shape: "an output name longer than 119 bytes",
            });
        }
        buf[..4].copy_from_slice(b"out@");
        buf[4..4 + var.name.len()].copy_from_slice(var.name.as_bytes());
        buf[4 + var.name.len()..len].copy_from_slice(b"-temp");
        let name = core::str::from_utf8(&buf[..len]).map_err(|_| PassError::Refused {
            pass: "nir_lower_io_vars_to_temporaries",
            shape: "an output name not in UTF-8",
        })?;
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
    super::io_link::fixup_deref_modes(sh);
    /* the copies before the end block's one predecessor (no jumps here) */
    let at = sh.after_impl();
    let mut bld = Builder::at(sh, at);
    let mut array_copies = false;
    for &(output, temp) in &pairs[..count] {
        let src = bld.deref_var(temp)?;
        let dst = bld.deref_var(output)?;
        let ty = bld.sh.var(temp).ty;
        /* a matrix's copy too: split_deref_copy_instr takes a matrix as
         * it takes an array (nir_split_var_copies.c:76-80) */
        if ty.array != 0 || ty.cols != 1 {
            let (si, di) = (bld.sh.def_instr(src), bld.sh.def_instr(dst));
            let sw = super::deref::build_array_wildcard(&mut bld, si)?;
            let dw = super::deref::build_array_wildcard(&mut bld, di)?;
            super::deref::build_copy(&mut bld, dw, sw)?;
            array_copies = true;
            continue;
        }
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
    if array_copies {
        super::lower_var_copies::lower_var_copies(sh)?;
    }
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
