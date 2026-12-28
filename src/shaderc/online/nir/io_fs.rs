// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020 Mike Blumenkrantz
// SPDX-FileCopyrightText: 2023 Collabora, Ltd.
// SPDX-FileCopyrightText: 2025 Collabora, Ltd.
// SPDX-FileCopyrightText: 2026 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_fragcolor.c
// Upstream: Mesa 26.2.1 src/gallium/drivers/panfrost/pan_nir_remove_fragcolor_stores.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_lower_fs_inputs.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_lower_fs_outputs.c
// Upstream-Copyright: Copyright (C) 2020 Mike Blumenkrantz (nir_lower_fragcolor.c)
// Upstream-Copyright: Copyright (C) 2023, 2025, 2026 Collabora, Ltd. (the Panfrost files)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The fragment shader's IO lowering on the shader NIR: step S9b of
//! docs/notes/mali-shader-nir.md (its section 5, rows D1, C1, C9 and C10).
//!
//! Four Mesa passes, each a port with Mesa's visiting order
//! (`nir_shader_intrinsics_pass`: blocks, then instructions, the next one
//! taken before the callback, nir_builder.h:153-172) and Mesa's
//! instructions in Mesa's order:
//!
//! - `nir_lower_fragcolor` (`pan_shader.c:555-562`, at create time):
//!   the store to gl_FragColor becomes a store to gl_FragData[0] and a copy
//!   to each other draw buffer;
//! - `panfrost_nir_remove_fragcolor_stores` (`pan_shader.c:139-142`):
//!   the stores past the framebuffer's colour buffers go;
//! - `pan_nir_lower_fs_inputs` (`bifrost_nir.c:927-928`): varying loads
//!   become `load_var_buf_pan`, flat ones `load_var_buf_flat_pan`;
//! - `pan_nir_lower_fs_outputs` (`bifrost_nir.c:940`): the colour store
//!   goes through a local and ends in `atest_pan` and `blend_pan`.
//!
//! What a pass does not port is a refusal by name ([`PassError::Refused`]),
//! checked before the pass changes anything, so a refused shader is left
//! as it was. Every other instruction is passed over, as in Mesa: the four
//! walk only intrinsics (`nir_shader_intrinsics_pass`,
//! `nir_function_intrinsics_pass`), return false for each intrinsic they
//! do not lower (a discard's `demote_if`, a system value; e.g.
//! nir_lower_fragcolor.c:56-57, pan_nir_remove_fragcolor_stores.c:12-13)
//! and build only after the lowered intrinsic, at the start or at the end
//! of the shader.

use super::io_vs::{slot, VaryingSlot};
use super::nir_builder::{channel, intrinsics_pass, load_var, shift_channels, src_as_const, store_var, swizzle};
use super::{
    metadata, mode, AluType, BaseType, BlockId, Builder, Cursor, InstrId, IoSemantics, Ix, Kind, NirIndex,
    NirIntrinsic, PassError, Shader, Stage, Type, Var, VarId,
};

/// `gl_frag_result` (shader_enums.h).
pub const FRAG_RESULT_DEPTH: u8 = 0;
pub const FRAG_RESULT_STENCIL: u8 = 1;
pub const FRAG_RESULT_COLOR: u8 = 2;
pub const FRAG_RESULT_SAMPLE_MASK: u8 = 3;
pub const FRAG_RESULT_DATA0: u8 = 4;
pub const FRAG_RESULT_DATA1: u8 = 5;
pub const FRAG_RESULT_DATA7: u8 = 11;

type R<T> = Result<T, PassError>;

/// The `shader_info` fields of a fragment shader the passes and the
/// selection read: those [`nir_lower_fragcolor`] keeps up to date, and the
/// two `info.fs` facts `nir_shader_gather_info` sets from the instructions
/// (nir_gather_info.c:483-493, 918-933) that pan_compiler.c:255, 276 turn
/// into `can_discard` and `contains_barrier`. Mesa reads them as last
/// gathered: a `demote` folded away after the last gather leaves
/// `uses_discard` set (route_if_condition's print).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FsInfo {
    /// `outputs_written`: bit `FRAG_RESULT_*` per output.
    pub outputs_written: u64,
    /// `num_outputs`: the next output's `driver_location`.
    pub num_outputs: u32,
    /// `fs.uses_discard`: a `demote`, `demote_if`, `terminate` or
    /// `terminate_if`.
    pub uses_discard: bool,
    /// `fs.needs_coarse_quad_helper_invocations`: a derivative or a
    /// look-up with an implicit derivative.
    pub needs_coarse_quad_helper_invocations: bool,
}

// ---- helpers ----

/// The intrinsic's opcode, `None` for another kind of instruction.
fn intrinsic_op(sh: &Shader, i: InstrId) -> Option<NirIntrinsic> {
    match sh.instr(i).kind {
        Kind::Intrinsic { op, .. } => Some(op),
        _ => None,
    }
}

fn index(sh: &Shader, i: InstrId, idx: NirIndex) -> i32 {
    sh.index(i, idx).unwrap_or(0)
}

// ---- nir_lower_fragcolor ----

const FRAG_DATA_NAMES: [&str; 8] = [
    "gl_FragData[0]",
    "gl_FragData[1]",
    "gl_FragData[2]",
    "gl_FragData[3]",
    "gl_FragData[4]",
    "gl_FragData[5]",
    "gl_FragData[6]",
    "gl_FragData[7]",
];

/// `nir_lower_fragcolor` (nir_lower_fragcolor.c:50-101): each
/// `store_deref` to the gl_FragColor output makes that output
/// gl_FragData[0] (`FRAG_RESULT_DATA0`) and, after the store, stores the
/// same value with the same write mask to `max_draw_buffers - 1` new
/// outputs gl_FragData[1..], each with the next `driver_location`.
/// Panfrost calls it with 8, or 1 for a dual-source colour
/// (pan_shader.c:555-562).
///
/// Not ported: the variable's `data.index` (dual-source blending). [`Var`]
/// has no index, so the outputs are index 0, "gl_FragData[n]". Refused: an
/// output stored through an array element (gl_FragData), and more than 8
/// draw buffers.
pub fn nir_lower_fragcolor(sh: &mut Shader, max_draw_buffers: u32, info: &mut FsInfo) -> R<bool> {
    const PASS: &str = "nir_lower_fragcolor";
    if sh.stage != Stage::Fragment {
        return Ok(false);
    }
    if max_draw_buffers as usize > FRAG_DATA_NAMES.len() {
        return Err(PassError::Refused { pass: PASS, shape: "more than 8 draw buffers" });
    }
    intrinsics_pass(sh, metadata::NONE, &mut |sh, i| {
        if intrinsic_op(sh, i) != Some(NirIntrinsic::StoreDeref) {
            return Ok(false);
        }
        let di = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
        match sh.instr(di).kind {
            Kind::Deref(d) if d.deref_type != super::DerefType::Var && d.modes & mode::SHADER_OUT != 0 => {
                Err(PassError::Refused { pass: PASS, shape: "an output stored through an array element (gl_FragData)" })
            }
            _ => Ok(false),
        }
    })?;

    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| lower_fragcolor_intrin(sh, i, max_draw_buffers, info))
}

/// `lower_fragcolor_intrin` (nir_lower_fragcolor.c:50-90).
fn lower_fragcolor_intrin(sh: &mut Shader, instr: InstrId, max_draw_buffers: u32, info: &mut FsInfo) -> R<bool> {
    if intrinsic_op(sh, instr) != Some(NirIntrinsic::StoreDeref) {
        return Ok(false);
    }
    /* nir_intrinsic_get_var(instr, 0) */
    let deref = sh.def_instr(sh.src_def(sh.instr_src(instr, 0)));
    let Kind::Deref(d) = sh.instr(deref).kind else { return Ok(false) };
    let out = d.var;
    let v = *sh.var(out);
    if v.location != FRAG_RESULT_COLOR as i32 || v.mode != mode::SHADER_OUT {
        return Ok(false);
    }
    let frag_color = sh.src_def(sh.instr_src(instr, 1));

    /* nir_variable_set_name; translate gl_FragColor -> gl_FragData */
    let var = sh.var_mut(out);
    var.name = FRAG_DATA_NAMES[0];
    var.location = FRAG_RESULT_DATA0 as i32;
    let writemask = index(sh, instr, NirIndex::WriteMask) as u32;
    info.outputs_written &= !(1u64 << FRAG_RESULT_COLOR);
    info.outputs_written |= 1u64 << FRAG_RESULT_DATA0;

    let mut b = Builder::at(sh, Cursor::AfterInstr(instr));
    for i in 1..max_draw_buffers {
        let out_color = b.sh.var_create(Var {
            mode: mode::SHADER_OUT,
            ty: v.ty,
            precision: 0,
            location: FRAG_RESULT_DATA0 as i32 + i as i32,
            location_frac: v.location_frac,
            driver_location: info.num_outputs,
            interpolation: 0,
            centroid: false,
            name: FRAG_DATA_NAMES[i as usize],
        })?;
        info.num_outputs += 1;
        store_var(&mut b, out_color, frag_color, writemask)?;
        info.outputs_written |= 1u64 << (FRAG_RESULT_DATA0 as u32 + i);
    }
    Ok(true)
}

// ---- panfrost_nir_remove_fragcolor_stores ----

/// `panfrost_nir_remove_fragcolor_stores`
/// (pan_nir_remove_fragcolor_stores.c:9-32): removes each `store_output`
/// to `FRAG_RESULT_DATA0 + n` with `n >= nr_cbufs`. Panfrost calls it with
/// the framebuffer's `nr_cbufs_for_fragcolor` when that is not 0
/// (pan_shader.c:139-142).
pub fn panfrost_nir_remove_fragcolor_stores(sh: &mut Shader, nr_cbufs: u32) -> R<bool> {
    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        if intrinsic_op(sh, i) != Some(NirIntrinsic::StoreOutput) {
            return Ok(false);
        }
        let location = sh.io_semantics(i).unwrap_or_default().location as u32;
        if location >= FRAG_RESULT_DATA0 as u32 && location - FRAG_RESULT_DATA0 as u32 >= nr_cbufs {
            sh.instr_remove(i);
            Ok(true)
        } else {
            Ok(false)
        }
    })
}

// ---- pan_nir_lower_fs_inputs ----

/// Whether source `n` of `i` is the constant 0 (`nir_src_as_uint` of a
/// constant source).
fn src_is_zero(sh: &Shader, i: InstrId, n: u32) -> bool {
    src_as_const(sh, sh.instr_src(i, n)) == Some(0)
}

/// `pan_varying_layout_find_slot` (pan_compiler.h:303-317) on a layout
/// by driver location (`None` for an empty slot): the first slot of
/// `location`.
fn find_slot(layout: &[Option<VaryingSlot>], location: u8) -> Option<VaryingSlot> {
    layout.iter().flatten().find(|s| s.location == location).copied()
}

/// `pan_ld_var_buf_off_size` (pan_compiler.h:592-600): the first byte
/// offset a `LD_VAR_BUF` cannot reach.
fn ld_var_buf_off_size(arch: u32) -> i32 {
    if arch >= 11 {
        2048
    } else if arch >= 9 {
        256
    } else {
        0
    }
}

/// The type `pan_varying_collect_formats` gives a varying load before
/// [`pan_nir_lower_fs_inputs`] (bifrost_nir.c:920-924): its `walk_varyings`
/// (pan_nir_collect_varyings.c:133-174) does not trust the type of a
/// varying at or past `VARYING_SLOT_VAR0` that is not of medium precision
/// (the link's `nir_opt_varyings` may have made every varying a float) and
/// sets the load's `dest_type` to `uint32` for a 32-bit flat load (a
/// `load_input`), else to a float of the load's size. Panfrost's gallium
/// driver passes `trust_varying_flat_highp_types` false (pan_shader.c:136)
/// and a program here is linked, never separable
/// (`info.separate_shader` false). A load marked `no_varying` is not
/// walked and keeps its type.
fn collected_type(sh: &Shader, load: InstrId, sem: IoSemantics) -> i32 {
    let dest_type = index(sh, load, NirIndex::DestType);
    if sem.no_varying || sem.location < slot::VAR0 || sem.medium_precision {
        return dest_type;
    }
    let size = AluType(dest_type as u8).size();
    let flat = intrinsic_op(sh, load) != Some(NirIntrinsic::LoadInterpolatedInput);
    let base = if flat && size == 32 { AluType::UINT } else { AluType::FLOAT };
    (base.0 | size) as i32
}

/// `nir_get_io_offset_src` (nir.c) of a varying load: source 0 of
/// `load_input`, source 1 of `load_interpolated_input` (source 0 is its
/// barycentric).
fn io_offset_src(sh: &Shader, load: InstrId) -> u32 {
    match intrinsic_op(sh, load) {
        Some(NirIntrinsic::LoadInterpolatedInput) => 1,
        _ => 0,
    }
}

/// `pan_nir_lower_fs_inputs` (pan_nir_lower_fs_inputs.c:18-120) for the
/// Valhall form: each varying load becomes, before it, a constant of its
/// slot's byte offset in `varying_layout` (the vertex shader's,
/// `pan_build_varying_layout_compact`) and a load of that offset with the
/// load's components, bit size, type (as `src_type`, the type
/// `pan_varying_collect_formats` gives it, [`collected_type`]) and io
/// semantics: `load_var_buf_pan` with the barycentric of a
/// `load_interpolated_input`, `load_var_buf_flat_pan` for a `load_input`
/// (a flat varying, :67-77). The load's uses go to it and the load is
/// removed (`nir_def_replace`).
///
/// Below arch 9 (Bifrost) it is the `LD_VAR` form instead (:78-92): a
/// constant of the load's `base` and `load_var_pan` (with the barycentric)
/// or `load_var_flat_pan` of it, with the load's components from x,
/// `dest_type` the collected type and the io semantics, then a
/// `nir_swizzle` to the load's components when it starts past x.
///
/// Refused (no reference reaches them): on arch 9 and up the `LD_VAR` form
/// (no layout, or an offset past `pan_ld_var_buf_off_size`) and a load at
/// a component other than x (the `nir_swizzle` after it); an indirect
/// varying; a built-in input (a location before `VARYING_SLOT_VAR0`); a
/// varying the layout lacks or has no offset for; an interpolated load
/// other than a 32-bit float; a flat load other than of 32 bits, or one of
/// medium precision or marked `no_varying` (its type is kept, a case no
/// reference has).
pub fn pan_nir_lower_fs_inputs(sh: &mut Shader, arch: u32, varying_layout: Option<&[Option<VaryingSlot>]>) -> R<bool> {
    const PASS: &str = "pan_nir_lower_fs_inputs";
    let refuse = |shape| Err(PassError::Refused { pass: PASS, shape });
    intrinsics_pass(sh, metadata::NONE, &mut |sh, i| {
        let flat = match intrinsic_op(sh, i) {
            Some(NirIntrinsic::LoadInput) => true,
            Some(NirIntrinsic::LoadInterpolatedInput) => false,
            _ => return Ok(false),
        };
        let sem = sh.io_semantics(i).unwrap_or_default();
        let dest_type = AluType(index(sh, i, NirIndex::DestType) as u8);
        if sem.num_slots != 1 || !src_is_zero(sh, i, io_offset_src(sh, i)) {
            return refuse("an indirect varying");
        }
        if arch < 9 {
            /* LD_VAR (:78-92): an interpolated load of any float size, a
             * flat one of any type, at any component */
            if !flat && dest_type.base() != AluType::FLOAT {
                return refuse("an interpolated input that is not a float");
            }
            if sem.location < slot::VAR0 {
                return refuse("a built-in input (gl_FragCoord, gl_PointCoord, gl_FrontFacing)");
            }
            return Ok(false);
        }
        if !flat && (dest_type.base() != AluType::FLOAT || dest_type.size() != 32) {
            return refuse("an interpolated input that is not a 32-bit float");
        }
        if flat && dest_type.size() != 32 {
            return refuse("a flat input that is not of 32 bits");
        }
        if sem.location < slot::VAR0 {
            return refuse("a built-in input (gl_FragCoord, gl_PointCoord, gl_FrontFacing)");
        }
        if flat && (sem.medium_precision || sem.no_varying) {
            return refuse("a flat input of medium precision or marked no_varying");
        }
        if index(sh, i, NirIndex::Component) != 0 {
            return refuse("a varying load at a component other than x");
        }
        let Some(layout) = varying_layout.filter(|_| arch >= 9) else {
            return refuse("LD_VAR (no varying layout)");
        };
        let Some(slot) = find_slot(layout, sem.location) else {
            return refuse("a varying the vertex shader's layout does not have");
        };
        if slot.offset < 0 {
            return refuse("a varying layout without offsets");
        }
        if slot.offset >= ld_var_buf_off_size(arch) {
            return refuse("LD_VAR (an offset past LD_VAR_BUF's range)");
        }
        Ok(false)
    })?;

    if arch < 9 {
        return intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| lower_fs_input_load_var(sh, i));
    }
    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| lower_fs_input_load(sh, i, varying_layout.unwrap_or(&[])))
}

/// `lower_fs_input_load` (pan_nir_lower_fs_inputs.c:18-105), the `LD_VAR`
/// path (:78-92) and the swizzle after it (:94-100), below arch 9.
fn lower_fs_input_load_var(sh: &mut Shader, load: InstrId) -> R<bool> {
    let op = match intrinsic_op(sh, load) {
        Some(NirIntrinsic::LoadInterpolatedInput) => NirIntrinsic::LoadVarPan,
        Some(NirIntrinsic::LoadInput) => NirIntrinsic::LoadVarFlatPan,
        _ => return Ok(false),
    };
    let sem = sh.io_semantics(load).unwrap_or_default();
    let dest_type = collected_type(sh, load, sem);
    let base = index(sh, load, NirIndex::Base);
    let component = index(sh, load, NirIndex::Component) as u8;
    let Kind::Intrinsic { num_components, .. } = sh.instr(load).kind else { return Ok(false) };
    let def = sh.instr(load).def;
    let bits = sh.def(def).bits;
    let bary = (op == NirIntrinsic::LoadVarPan).then(|| sh.src_def(sh.instr_src(load, 0)));

    let mut b = Builder::at(sh, Cursor::BeforeInstr(load));
    let idx = b.imm(32, base as u32 as u64)?;
    let ix = [Ix::Set(NirIndex::DestType, dest_type), Ix::Io(sem)];
    let comps = num_components + component;
    let mut res = match bary {
        Some(bary) => b.intrinsic(op, comps, bits, &[idx, bary], &ix)?,
        None => b.intrinsic(op, comps, bits, &[idx], &ix)?,
    };
    if component > 0 {
        let mut swiz = [0u8; 4];
        for (c, w) in swiz.iter_mut().enumerate().take(num_components as usize) {
            *w = component + c as u8;
        }
        res = swizzle(&mut b, res, &swiz[..num_components as usize])?;
    }

    /* nir_def_replace */
    sh.def_rewrite_uses(def, res);
    sh.instr_remove(load);
    Ok(true)
}

/// `lower_fs_input_load` (pan_nir_lower_fs_inputs.c:18-105), the
/// `use_ld_var_buf` path of a load at component 0 (what
/// [`pan_nir_lower_fs_inputs`] checked).
fn lower_fs_input_load(sh: &mut Shader, load: InstrId, layout: &[Option<VaryingSlot>]) -> R<bool> {
    let op = match intrinsic_op(sh, load) {
        Some(NirIntrinsic::LoadInterpolatedInput) => NirIntrinsic::LoadVarBufPan,
        Some(NirIntrinsic::LoadInput) => NirIntrinsic::LoadVarBufFlatPan,
        _ => return Ok(false),
    };
    let sem = sh.io_semantics(load).unwrap_or_default();
    let src_type = collected_type(sh, load, sem);
    let Kind::Intrinsic { num_components, .. } = sh.instr(load).kind else { return Ok(false) };
    let def = sh.instr(load).def;
    let bits = sh.def(def).bits;
    let Some(slot) = find_slot(layout, sem.location) else { return Ok(false) };
    /* the barycentric of an interpolated load (nir_src_as_intrinsic,
     * :43); a flat one has none (:38) */
    let bary = (op == NirIntrinsic::LoadVarBufPan).then(|| sh.src_def(sh.instr_src(load, 0)));

    let mut b = Builder::at(sh, Cursor::BeforeInstr(load));
    let offset_b = b.imm(32, slot.offset as u64)?;
    let ix = [Ix::Set(NirIndex::SrcType, src_type), Ix::Io(sem)];
    let res = match bary {
        Some(bary) => b.intrinsic(op, num_components, bits, &[offset_b, bary], &ix)?,
        None => b.intrinsic(op, num_components, bits, &[offset_b], &ix)?,
    };

    /* nir_def_replace */
    sh.def_rewrite_uses(def, res);
    sh.instr_remove(load);
    Ok(true)
}

// ---- pan_nir_lower_fs_outputs ----

/// `pan_nir_lower_fs_outputs` (pan_nir_lower_fs_outputs.c:90-203) for
/// the colour outputs and the depth: each `store_output` to `FRAG_RESULT_DATA0 + n`
/// becomes a store of the value, at its component, to the local
/// `data_tmp` of render target n (a vec4 of the store's type) and is
/// removed; at the start a float colour 0's alpha is set to 1.0; at the
/// end come the coverage (`load_cumulative_coverage_pan`), colour 0's
/// alpha (1.0 when colour 0 is not a float or not written) into
/// `atest_pan`, and for each render target written, in order, `blend_pan`
/// of its local with its blend descriptor. A store to `FRAG_RESULT_DEPTH`
/// goes to the local `depth_tmp`, a scalar, which `zs_emit_pan` takes
/// between the two, with an undefined stencil.
///
/// Refused: stencil and sample-mask outputs; a
/// dual-source colour; `FRAG_RESULT_COLOR` (a shader `nir_lower_fragcolor`
/// has not run on); a colour other than a 16- or 32-bit float or
/// integer; a store past the fourth component; an indirect store; a shader
/// without a colour or depth store and without the Panfrost output intrinsics; one
/// with both; `skip_atest` (a blit shader) with a colour store. A shader
/// with the Panfrost output intrinsics and no colour store (a blend
/// shader), or a blit shader without one, is left as it is, as Mesa does.
pub fn pan_nir_lower_fs_outputs(sh: &mut Shader, skip_atest: bool) -> R<bool> {
    const PASS: &str = "pan_nir_lower_fs_outputs";
    /* a shader without store_output that has the Panfrost output
     * intrinsics already (a blend shader), or is a blit shader, is left as
     * it is (:96-101). Of the four Mesa checks (:23-27), blend2_pan is not
     * in snir's intrinsic table, so no shader has it. */
    let any = |sh: &Shader, ops: &[NirIntrinsic]| {
        let mut b: BlockId = sh.start_block();
        while !b.is_none() {
            if sh.block_instrs(b).any(|i| intrinsic_op(sh, i).is_some_and(|op| ops.contains(&op))) {
                return true;
            }
            b = sh.block_cf_tree_next(b);
        }
        false
    };
    if !any(sh, &[NirIntrinsic::StoreOutput])
        && (skip_atest || any(sh, &[NirIntrinsic::AtestPan, NirIntrinsic::ZsEmitPan, NirIntrinsic::BlendPan]))
    {
        return Ok(false);
    }
    let refuse = |shape| Err(PassError::Refused { pass: PASS, shape });
    if skip_atest {
        return refuse("skip_atest (a blit shader)");
    }
    let mut has_store = false;
    let mut has_pan_ops = false;
    intrinsics_pass(sh, metadata::NONE, &mut |sh, i| {
        match intrinsic_op(sh, i) {
            Some(NirIntrinsic::AtestPan | NirIntrinsic::ZsEmitPan | NirIntrinsic::BlendPan) => {
                has_pan_ops = true;
                return Ok(false);
            }
            Some(NirIntrinsic::StoreOutput) => has_store = true,
            _ => return Ok(false),
        }
        let io = sh.io_semantics(i).unwrap_or_default();
        let src_type = AluType(index(sh, i, NirIndex::SrcType) as u8);
        let value = sh.src_def(sh.instr_src(i, 0));
        if !src_is_zero(sh, i, 1) {
            return refuse("an indirect output store");
        }
        match io.location {
            FRAG_RESULT_DEPTH if src_type != AluType::FLOAT32 || sh.def(value).comps != 1 => {
                return refuse("a depth output that is not a 32-bit float")
            }
            FRAG_RESULT_DEPTH => return Ok(false),
            FRAG_RESULT_STENCIL | FRAG_RESULT_SAMPLE_MASK => return refuse("a stencil or sample mask output"),
            FRAG_RESULT_COLOR => return refuse("FRAG_RESULT_COLOR (nir_lower_fragcolor has not run)"),
            l if (FRAG_RESULT_DATA0..FRAG_RESULT_DATA0 + 8).contains(&l) => {}
            _ => return refuse("an output that is not a colour (gl_FragData[n])"),
        }
        if io.dual_source_blend_index {
            return refuse("a dual-source colour output");
        }
        if data_base_type(src_type).is_none() {
            return refuse("a colour output that is not a 16- or 32-bit float or integer");
        }
        if index(sh, i, NirIndex::Component) as u32 + u32::from(sh.def(value).comps) > 4 {
            return refuse("a colour store past its fourth component");
        }
        Ok(false)
    })?;
    if !has_store {
        return refuse("a fragment shader without a colour or depth store");
    }
    if has_pan_ops {
        return refuse("a shader with both store_output and the Panfrost output intrinsics");
    }

    /* gather_output_intrin: out.data[slot][0] (checked above) */
    let mut data: [Option<VarId>; 8] = [None; 8];
    let mut depth: Option<VarId> = None;
    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| gather_output_intrin(sh, i, &mut data, &mut depth))?;
    /* color0: out.data[0][0], none when only gl_FragData[n], n > 0, is
     * written */
    let color0 = data[0];

    /* Default alpha to 1.0 for the sake of atest */
    let at = sh.before_impl();
    let mut b = Builder::at(sh, at);
    let mut float0 = None;
    if let Some(color0) = color0 {
        let one = match b.sh.var(color0).ty.base {
            BaseType::Float16 => Some(b.load_const(16, &[0, 0, 0, 0x3c00])?),
            BaseType::Float => Some(b.load_const(32, &[0, 0, 0, 0x3f80_0000])?),
            _ => None,
        };
        if let Some(one) = one {
            store_var(&mut b, color0, one, 0b1000)?;
            float0 = Some(color0);
        }
    }

    b.cursor = b.sh.after_impl();
    let coverage = b.intrinsic(NirIntrinsic::LoadCumulativeCoveragePan, 0, 32, &[], &[])?;
    /* the alpha of colour 0 when it is a float, else 1.0 */
    let alpha = match float0 {
        Some(color0) => {
            let whole = load_var(&mut b, color0)?;
            channel(&mut b, whole, 3)?
        }
        None => b.imm_f32(1.0)?,
    };
    let mut coverage = b.intrinsic(NirIntrinsic::AtestPan, 0, 32, &[coverage, alpha], &[])?;

    /* the depth, the stencil undefined (GLSL ES 3.00 has no
     * early_fragment_tests) */
    if let Some(depth) = depth {
        let z = load_var(&mut b, depth)?;
        let s = b.undef(1, 32)?;
        let flags = [Ix::Set(NirIndex::Flags, 1 << FRAG_RESULT_DEPTH)];
        coverage = b.intrinsic(NirIntrinsic::ZsEmitPan, 0, 32, &[coverage, z, s], &flags)?;
    }

    /* the 8 render targets */
    for (rt, var) in data.iter().enumerate() {
        let Some(var) = *var else { continue };
        let color = load_var(&mut b, var)?;
        let color_type = b.sh.var(var).ty.alu_type();
        let desc =
            b.intrinsic(NirIntrinsic::LoadBlendDescriptorPan, 0, 64, &[], &[Ix::Set(NirIndex::Base, rt as i32)])?;
        let io = IoSemantics { location: FRAG_RESULT_DATA0 + rt as u8, num_slots: 1, ..Default::default() };
        let ix = [Ix::Set(NirIndex::SrcType, color_type.0 as i32), Ix::Io(io)];
        b.intrinsic(NirIntrinsic::BlendPan, 0, 0, &[coverage, desc, color], &ix)?;
    }

    /* nir_progress(true, impl, nir_metadata_control_flow) */
    sh.metadata_preserve(metadata::CONTROL_FLOW);
    Ok(true)
}

/// The base type of the local `gather_output_intrin` stores a colour of
/// `src_type` in (`nir_get_glsl_base_type_for_nir_type`): a 16- or 32-bit
/// float or integer; `None` for another.
fn data_base_type(src_type: AluType) -> Option<BaseType> {
    match (src_type.base(), src_type.size()) {
        (AluType::FLOAT, 32) => Some(BaseType::Float),
        (AluType::FLOAT, 16) => Some(BaseType::Float16),
        (AluType::INT, 32) => Some(BaseType::Int),
        (AluType::UINT, 32) => Some(BaseType::Uint),
        (AluType::INT, 16) => Some(BaseType::Int16),
        (AluType::UINT, 16) => Some(BaseType::Uint16),
        _ => None,
    }
}

/// `gather_output_intrin` (pan_nir_lower_fs_outputs.c:18-88) for a
/// `store_output` to `FRAG_RESULT_DATA0 + slot` or to `FRAG_RESULT_DEPTH`:
/// the value moved to its component in a vec4 (`nir_shift_channels`) and stored to the slot's
/// `data_tmp` local, made at its first store.
fn gather_output_intrin(
    sh: &mut Shader,
    intrin: InstrId,
    data: &mut [Option<VarId>; 8],
    depth: &mut Option<VarId>,
) -> R<bool> {
    if intrinsic_op(sh, intrin) != Some(NirIntrinsic::StoreOutput) {
        return Ok(false);
    }
    let value = sh.src_def(sh.instr_src(intrin, 0));
    let src_type = AluType(index(sh, intrin, NirIndex::SrcType) as u8);
    /* the variable of the location, its components and its name (:39-71) */
    let (out, comps, name) = match sh.io_semantics(intrin).unwrap_or_default().location {
        FRAG_RESULT_DEPTH => (depth, 1, "depth_tmp"),
        l => (&mut data[usize::from(l - FRAG_RESULT_DATA0)], 4, "data_tmp"),
    };
    let var = match *out {
        Some(v) => v,
        None => {
            /* glsl_vector_type(nir_get_glsl_base_type_for_nir_type) */
            let Some(base) = data_base_type(src_type) else {
                return Err(PassError::Refused { pass: "pan_nir_lower_fs_outputs", shape: "a colour of another type" });
            };
            let v = sh.var_create(Var {
                mode: mode::FUNCTION_TEMP,
                ty: Type::vec(base, comps),
                precision: 0,
                location: 0,
                location_frac: 0,
                driver_location: 0,
                interpolation: 0,
                centroid: false,
                name,
            })?;
            *out = Some(v);
            v
        }
    };
    let component = index(sh, intrin, NirIndex::Component) as u32;
    let write_mask = (index(sh, intrin, NirIndex::WriteMask) as u32) << component;
    let mut b = Builder::at(sh, Cursor::AfterInstr(intrin));
    let value = shift_channels(&mut b, value, component as u8, comps)?;
    store_var(&mut b, var, value, write_mask)?;
    sh.instr_remove(intrin);
    Ok(true)
}
