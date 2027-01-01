// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014, 2015 Intel Corporation
// SPDX-FileCopyrightText: 2015 Red Hat
// SPDX-FileCopyrightText: 2016 Broadcom
// SPDX-FileCopyrightText: 2017, 2021, 2024 Advanced Micro Devices, Inc.
// SPDX-FileCopyrightText: 2020 Google, Inc.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_io.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_global_vars_to_local.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_uniforms_to_ubo.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_recompute_io_bases.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_io_to_scalar.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_vectorize_io.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_unlower_io_to_vars.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_linking_helpers.c
// Upstream: Mesa 26.2.1 src/mesa/state_tracker/st_glsl_to_nir.cpp
// Upstream-Copyright: Copyright (C) 2014, 2015 Intel Corporation (nir_lower_io.c,
//    nir_lower_global_vars_to_local.c, nir_linking_helpers.c)
// Upstream-Copyright: Copyright (C) 2015 Red Hat (st_glsl_to_nir.cpp)
// Upstream-Copyright: Copyright (C) 2016 Broadcom (nir_lower_io_to_scalar.c)
// Upstream-Copyright: Copyright (C) 2017, 2021, 2024 Advanced Micro Devices, Inc.
//    (nir_lower_uniforms_to_ubo.c, nir_recompute_io_bases.c, nir_opt_vectorize_io.c,
//    nir_unlower_io_to_vars.c)
// Upstream-Copyright: Copyright (C) 2020 Google, Inc. (nir_recompute_io_bases.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The IO passes of the GLSL link and of the state tracker on the shader
//! NIR (docs/notes/mali-shader-nir.md, section 5.1, rows L5 and L8): step S7.
//!
//! Mesa lowers the stage's IO three times before the driver sees it:
//! `nir_lower_io_passes` at link (nir_lower_io.c:1418-1517: outputs to
//! temporaries, `nir_lower_io`, bases), `nir_opt_varyings_bulk` with the
//! fragment shader (scalar IO, the link, vectorised IO again), and the
//! state tracker's `nir_lower_io` of the uniforms with
//! `nir_lower_uniforms_to_ubo`, before `nir_unlower_io_to_vars` makes the
//! inputs and outputs variables again for the driver
//! (st_program.c:862-872). Each pass here is a port with Mesa's visiting
//! order and Mesa's instructions in Mesa's order, for the forms a straight
//! line ES 2 shader has; a form a pass does not port is a refusal by name.
//!
//! `nir_opt_varyings` itself, between the scalar IO and the vectorised IO,
//! is `super::opt_varyings`.

use super::super::MaliError;
use super::io_offset;
use super::link_varyings::Place;
use super::nir_builder::{channels, shift_channels, src_as_const, vec};
use super::shader::InstrNumbers;
use super::{
    metadata, mode, AluSrc, AluType, BaseType, Builder, Cursor, DefId, Deref, DerefType, InstrId, IoSemantics, Ix,
    Kind, NirIndex, NirIntrinsic, NirOp, PassError, Shader, Stage, Type, Var, VarId,
};

type R<T> = Result<T, PassError>;

/// `NIR_ALIGN_MUL_MAX` (nir.h).
const NIR_ALIGN_MUL_MAX: i32 = 0x4000_0000;

/// `VARYING_SLOT_VAR0` (shader_enums.h).
pub const VARYING_SLOT_VAR0: u8 = 32;

fn refuse<T>(pass: &'static str, shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass, shape })
}

fn intrinsic_op(sh: &Shader, i: InstrId) -> Option<NirIntrinsic> {
    match sh.instr(i).kind {
        Kind::Intrinsic { op, .. } => Some(op),
        _ => None,
    }
}

fn deref_of(sh: &Shader, d: DefId) -> Option<Deref> {
    match sh.instr(sh.def_instr(d)).kind {
        Kind::Deref(dr) => Some(dr),
        _ => None,
    }
}

/// An intrinsic's `num_components`.
fn ncomps(sh: &Shader, i: InstrId) -> u8 {
    match sh.instr(i).kind {
        Kind::Intrinsic { num_components, .. } => num_components,
        _ => 0,
    }
}

fn idx(sh: &Shader, i: InstrId, x: NirIndex) -> i32 {
    sh.index(i, x).unwrap_or(0)
}

/// Every instruction in program order, the next one taken first
/// (`nir_foreach_block` with `nir_foreach_instr_safe`).
fn each_instr(sh: &mut Shader, f: &mut dyn FnMut(&mut Shader, InstrId) -> R<bool>) -> R<bool> {
    super::nir_builder::instructions_pass(sh, metadata::CONTROL_FLOW, f)
}

/// `glsl_count_vec4_slots` (type_size_vec4) of the types ES 2 IO has.
pub fn type_size_vec4(ty: Type) -> u32 {
    ty.cols as u32 * ty.array.max(1)
}

/// `glsl_count_dword_slots` (glsl_types.c:2961-3011) of the types ES 2
/// uniforms have (samplers take none).
pub fn type_size_dwords(ty: Type) -> u32 {
    let elem = match ty.base {
        BaseType::Sampler(_) => 0,
        BaseType::Float16 | BaseType::Int16 | BaseType::Uint16 => (ty.vec as u32).div_ceil(2) * ty.cols as u32,
        _ => ty.vec as u32 * ty.cols as u32,
    };
    elem * ty.array.max(1)
}

// ---- nir_lower_global_vars_to_local ----

/// `nir_lower_global_vars_to_local` (nir_lower_global_vars_to_local.c:
/// 64-106): a shader temporary that `main` derefs (the only function)
/// becomes a function temporary, and the derefs of it take the mode
/// (`nir_fixup_deref_modes`).
pub fn lower_global_vars_to_local(sh: &mut Shader) -> R<bool> {
    let n = sh.num_vars() as usize;
    let used = sh.arena.alloc_filled(n, false).map_err(|_| MaliError::OutOfScratch)?;
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            if let Kind::Deref(Deref { deref_type: DerefType::Var, var, .. }) = sh.instr(i).kind {
                used[var.0 as usize] = true;
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    let mut progress = false;
    for v in 0..n {
        if used[v] && sh.var(VarId(v as u32)).mode == mode::SHADER_TEMP {
            sh.var_mut(VarId(v as u32)).mode = mode::FUNCTION_TEMP;
            progress = true;
        }
    }
    if progress {
        fixup_deref_modes(sh);
        sh.metadata_preserve(metadata::CONTROL_FLOW | metadata::LIVE_DEFS);
    }
    Ok(progress)
}

/// `nir_fixup_deref_modes` (nir_deref.c:412-454): a variable's deref takes
/// the variable's mode, any other deref its parent's when that is one
/// mode (a parent comes before its children in program order, so one walk
/// sees the parent fixed first).
pub(super) fn fixup_deref_modes(sh: &mut Shader) {
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            if let Kind::Deref(dr) = sh.instr(i).kind {
                let modes = if dr.deref_type == DerefType::Var {
                    Some(sh.var(dr.var).mode)
                } else {
                    match sh.instr(sh.def_instr(sh.src_def(sh.instr_src(i, 0)))).kind {
                        Kind::Deref(p) if p.modes.count_ones() == 1 => Some(p.modes),
                        _ => None,
                    }
                };
                if let (Some(m), Kind::Deref(ref mut d)) = (modes, &mut sh.instr_mut(i).kind) {
                    d.modes = m;
                }
            }
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }
}

// ---- nir_sort_variables_by_location ----

/// `nir_sort_variables_by_location` (nir_linking_helpers.c:1412-1455), as
/// `nir_lower_io_passes` calls it (nir_lower_io.c:1446-1449, no
/// `NIR_PASS`) on a vertex shader's outputs or a fragment shader's
/// inputs (`modes`): the variables of those modes leave the list and come
/// back at its tail, ordered by location, then component, the earlier
/// first among equal ones (`insert_sorted`). Only their order among
/// themselves is seen by the passes here, each of which walks one mode,
/// so the variables move only when that order changes: each becomes a
/// new variable at the list's end (in the sorted order) that its derefs
/// and intrinsic names take, and the old one leaves the list. Returns
/// whether they moved.
pub fn sort_variables_by_location(sh: &mut Shader, modes: u32) -> R<bool> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let n = sh.num_vars() as usize;
    let of_modes = |sh: &Shader, v: &VarId| sh.var(*v).mode & modes != 0;
    let count = (0..n as u32).map(VarId).filter(|v| of_modes(sh, v)).count();
    let order = sh.arena.alloc_filled(count, VarId::NONE).map_err(oom)?;
    for (o, v) in order.iter_mut().zip((0..n as u32).map(VarId).filter(|v| of_modes(sh, v))) {
        *o = v;
    }
    let key = |sh: &Shader, v: VarId| (sh.var(v).location, sh.var(v).location_frac);
    if order.windows(2).all(|w| key(sh, w[0]) <= key(sh, w[1])) {
        return Ok(false);
    }
    /* insert_sorted keeps the list order among equal keys: a stable sort
     * (an insertion sort, as Mesa's insert_sorted; no allocation) */
    for i in 1..order.len() {
        let mut j = i;
        while j > 0 && key(sh, order[j - 1]) > key(sh, order[j]) {
            order.swap(j - 1, j);
            j -= 1;
        }
    }
    let new = sh.arena.alloc_filled(n, VarId::NONE).map_err(oom)?;
    for &v in order.iter() {
        let var = *sh.var(v);
        new[v.0 as usize] = sh.var_create(var)?;
        sh.var_remove(v);
    }
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            match sh.instr(i).kind {
                Kind::Deref(Deref { var, .. }) if !var.is_none() && !new[var.0 as usize].is_none() => {
                    if let Kind::Deref(ref mut dr) = sh.instr_mut(i).kind {
                        dr.var = new[var.0 as usize];
                    }
                }
                Kind::Intrinsic { name, .. } if !name.is_none() && !new[name.0 as usize].is_none() => {
                    sh.set_intrinsic_name(i, new[name.0 as usize]);
                }
                _ => {}
            }
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(true)
}

// ---- nir_lower_io ----

/// The `type_size` callback `nir_lower_io` takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TypeSize {
    /// `type_size_vec4` (nir_lower_io_passes, nir_lower_io.c:1469).
    Vec4,
    /// `glsl_type_size` (pan_shader.c:570): `glsl_count_attribute_slots`,
    /// the same counts for the types ES 2 IO has.
    Glsl,
}

/// `nir_lower_io` (nir_lower_io.c:811-999) of `nir_var_shader_in |
/// nir_var_shader_out` with `nir_lower_io_use_interpolated_input_intrinsics`,
/// as the link (nir_lower_io.c:1468-1471) and the driver
/// (pan_shader.c:570-571) call it: a `load_deref` of an input becomes a
/// `load_input` (a fragment shader's smooth input `load_barycentric_pixel`
/// and `load_interpolated_input`), a `store_deref` to an output a
/// `store_output`, each after its offset in vec4 slots
/// ([`io_offset::io_offset`]: a constant 0, then each array or matrix
/// element's index times its slots; a run-time offset into a variable of
/// one slot becomes 0, `simplify_offset_src`, :340-348), named after the
/// variable (`add_variable_name`). The derefs stay for `nir_opt_dce`.
///
/// Refused: an access known to be out of bounds (:860-889), a 64-bit or
/// boolean value (:494-560, :657-700), a variable of a structure or an
/// unsized array type (its slots, `type_size_vec4`, are not known here:
/// a structure's fields are only those a print names,
/// [`super::StructEntry`]).
pub fn lower_io(sh: &mut Shader, _size: TypeSize) -> R<bool> {
    const PASS: &str = "nir_lower_io";
    let modes = mode::SHADER_IN | mode::SHADER_OUT;
    let progress = each_instr(sh, &mut |sh, i| {
        let Some(op) = intrinsic_op(sh, i) else { return Ok(false) };
        if op != NirIntrinsic::LoadDeref && op != NirIntrinsic::StoreDeref {
            return Ok(false);
        }
        let Some(dr) = deref_of(sh, sh.src_def(sh.instr_src(i, 0))) else { return Ok(false) };
        if dr.modes & modes == 0 {
            return Ok(false);
        }
        let deref = sh.src_def(sh.instr_src(i, 0));
        if io_offset::known_out_of_bounds(sh, deref) {
            return refuse(PASS, "an IO access known to be out of bounds");
        }
        let var = *sh.var(dr.var);
        if var.ty.holds_struct() {
            return refuse(PASS, "an IO variable of a structure type");
        }
        if var.ty.is_unsized_array() {
            return refuse(PASS, "an IO variable of an unsized array type");
        }
        /* get_number_of_slots, and the range */
        let num_slots = type_size_vec4(var.ty);
        let medium = var.precision == 2 || var.precision == 3;
        let io = IoSemantics {
            location: var.location as u8,
            num_slots: num_slots as u8,
            medium_precision: medium,
            ..IoSemantics::default()
        };
        let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
        /* get_io_offset, before the load or store is built */
        let offset = io_offset::io_offset(&mut b, PASS, deref, type_size_vec4)?;
        if op == NirIntrinsic::LoadDeref {
            let d = b.sh.instr(i).def;
            let (comps, bits) = (b.sh.def(d).comps, b.sh.def(d).bits);
            if bits != 32 {
                return refuse(PASS, "an IO load of other than 32 bits");
            }
            let dest_type = dr.ty.alu_type().0 as i32;
            /* emit_load (:351-395): a flat fragment input is a load_input */
            let new = if b.sh.stage == Stage::Fragment
                && dr.modes == mode::SHADER_IN
                && var.interpolation != INTERP_MODE_FLAT
            {
                /* the offset is built first (get_io_offset, :891), then
                 * in emit_load (:351-395) nir_load_barycentric(..,
                 * get_interp_mode): NONE is SMOOTH; simplify_offset_src
                 * after it (:474) */
                let bary = b.intrinsic(
                    if var.centroid {
                        NirIntrinsic::LoadBarycentricCentroid
                    } else {
                        NirIntrinsic::LoadBarycentricPixel
                    },
                    0,
                    32,
                    &[],
                    &[Ix::Set(NirIndex::InterpMode, INTERP_MODE_SMOOTH)],
                )?;
                let offset = io_offset::simplify_offset_src(&mut b, offset, num_slots)?;
                b.intrinsic(
                    NirIntrinsic::LoadInterpolatedInput,
                    comps,
                    bits,
                    &[bary, offset],
                    &[
                        Ix::Set(NirIndex::Base, var.driver_location as i32),
                        Ix::Set(NirIndex::Component, var.location_frac as i32),
                        Ix::Set(NirIndex::DestType, dest_type),
                        Ix::Io(io),
                    ],
                )?
            } else if dr.modes == mode::SHADER_IN {
                let offset = io_offset::simplify_offset_src(&mut b, offset, num_slots)?;
                b.intrinsic(
                    NirIntrinsic::LoadInput,
                    comps,
                    bits,
                    &[offset],
                    &[
                        Ix::Set(NirIndex::Base, var.driver_location as i32),
                        Ix::Set(NirIndex::Range, num_slots as i32),
                        Ix::Set(NirIndex::Component, var.location_frac as i32),
                        Ix::Set(NirIndex::DestType, dest_type),
                        Ix::Io(io),
                    ],
                )?
            } else {
                return refuse(PASS, "a load of an output (load_output)");
            };
            let ni = sh.def_instr(new);
            sh.set_intrinsic_name(ni, dr.var);
            sh.def_rewrite_uses(d, new);
        } else {
            if dr.modes != mode::SHADER_OUT {
                return refuse(PASS, "a store to an input");
            }
            let value = b.sh.src_def(b.sh.instr_src(i, 1));
            if b.sh.def(value).bits != 32 {
                return refuse(PASS, "an IO store of other than 32 bits");
            }
            let comps = ncomps(b.sh, i);
            let mask = idx(b.sh, i, NirIndex::WriteMask);
            let offset = io_offset::simplify_offset_src(&mut b, offset, num_slots)?;
            b.intrinsic(
                NirIntrinsic::StoreOutput,
                comps,
                0,
                &[value, offset],
                &[
                    Ix::Set(NirIndex::Base, var.driver_location as i32),
                    Ix::Set(NirIndex::Range, num_slots as i32),
                    Ix::Set(NirIndex::WriteMask, mask),
                    Ix::Set(NirIndex::Component, var.location_frac as i32),
                    Ix::Set(NirIndex::SrcType, dr.ty.alu_type().0 as i32),
                    Ix::Io(io),
                ],
            )?;
            let ni = sh.instr_prev(i);
            sh.set_intrinsic_name(ni, dr.var);
        }
        sh.instr_remove(i);
        Ok(true)
    })?;
    /* nir_progress(true, impl, nir_metadata_none) */
    sh.metadata_preserve(metadata::NONE);
    Ok(progress)
}

/// `INTERP_MODE_SMOOTH`, `INTERP_MODE_FLAT` (shader_enums.h).
const INTERP_MODE_SMOOTH: i32 = 1;
const INTERP_MODE_FLAT: u8 = 2;

// ---- the uniforms: nir_lower_io (packed) and nir_lower_uniforms_to_ubo ----

/// The state tracker's uniform lowering, `st_nir_lower_uniforms`
/// (st_glsl_to_nir.cpp:701-720) with `PackedDriverUniformStorage`, as one
/// step: `st_nir_assign_uniform_locations` (:135-173) gives each uniform
/// its dword in the parameter list (the variables in list order, each
/// `glsl_count_dword_slots` dwords), `nir_lower_io` of `nir_var_uniform`
/// makes each `load_deref` a `load_uniform` after its offset in dwords
/// ([`io_offset::io_offset`]: a constant 0, then each array or matrix
/// element's index times its size), and `nir_lower_uniforms_to_ubo(dword_packed)`
/// (nir_lower_uniforms_to_ubo.c:45-110) makes that a `load_ubo` of UBO 0
/// after its index, the offset times 4 (`nir_amul_imm`: an `ishl` by 2) and
/// the base in bytes (`nir_iadd_imm`, none for 0). The two passes run
/// back to back and each only inserts before the load, so the
/// `load_uniform` (not in the generated table) is never made. Returns
/// (`nir_lower_io`'s progress, `nir_lower_uniforms_to_ubo`'s).
///
/// A 16-bit load stays 16-bit through both passes (the `load_ubo` takes
/// the load's bit size, nir_lower_uniforms_to_ubo.c:79-81).
///
/// A sampler uniform takes no dword: its `driver_location` is its first
/// sampler unit (`glsl_count_attribute_slots`: one per element), and no
/// `load_deref` reads it (its derefs are a texture instruction's, which
/// `gl_nir_lower_samplers` lowers).
///
/// Refused before any change: a uniform of a structure type, or an array
/// of one (its dwords and its fields' places are not known: a
/// structure's fields are only those a print names,
/// [`super::StructEntry`]), and one of an unsized array type.
///
/// Refused: a read known to be out of bounds (`nir_lower_io` makes it a
/// zero), a read of a vector component through a deref, a 64-bit load.
pub fn lower_uniforms(sh: &mut Shader) -> R<(bool, bool)> {
    const PASS: &str = "nir_lower_io";
    let n = sh.num_vars();
    let mut state_seen = false;
    for v in (0..n).map(VarId) {
        let var = sh.var(v);
        if var.mode == mode::UNIFORM {
            let state = super::lower_wpos_ytransform::is_state_var(var);
            if state_seen && !state {
                return refuse(PASS, "a uniform after a state variable (its parameter place is not known)");
            }
            state_seen |= state;
        }
        /* a structure's layout is its fields' when every one is known
         * (from_ir/struct_uniforms.rs; a print names only those a deref
         * reaches) */
        if var.mode == mode::UNIFORM && var.ty.holds_struct() {
            io_offset::size_of(sh, PASS, var.ty, type_size_dwords)?;
        }
        if var.mode == mode::UNIFORM && var.ty.is_unsized_array() {
            return refuse(PASS, "a uniform of an unsized array type");
        }
    }
    let mut dword = 0u32;
    let mut samplers = 0u32;
    for v in (0..n).map(VarId) {
        let var = *sh.var(v);
        if var.mode != mode::UNIFORM {
            continue;
        }
        /* a sampler takes the next sampler unit, not a parameter
         * (st_nir_assign_uniform_locations :144-150; add_parameter,
         * gl_nir_link_uniforms.c:745-747, adds no opaque type) */
        if matches!(var.ty.base, BaseType::Sampler(_)) {
            sh.var_mut(v).driver_location = samplers;
            samplers += var.ty.array.max(1);
            continue;
        }
        /* gl_DepthRange, a built-in structure of state slots the state
         * tracker leaves a structure under PackedDriverUniformStorage
         * (from_ir/struct_uniforms.rs `DEPTH_RANGE`): its parameter is
         * added after the uniforms by `_mesa_add_sized_state_reference`
         * unpadded, the size of STATE_DEPTH_RANGE's value, four
         * (st_glsl_to_nir.cpp:249-270, prog_statevars.c:474-478) */
        if super::lower_wpos_ytransform::is_state_var(&var) && var.ty.holds_struct() {
            sh.var_mut(v).driver_location = dword;
            dword += 4;
            continue;
        }
        /* a state variable (gl_FbWposYTransform) is a parameter
         * `_mesa_add_state_reference` added after the uniforms' (it is made
         * later, at the end of the variable list), padded and aligned to a
         * vec4 (prog_parameter.c:280-283, 474-478); its driver_location is
         * that ValueOffset (st_glsl_to_nir.cpp:120-129) */
        if super::lower_wpos_ytransform::is_state_var(&var) {
            dword = dword.next_multiple_of(4);
            sh.var_mut(v).driver_location = dword;
            dword += type_size_dwords(var.ty).next_multiple_of(4);
            continue;
        }
        sh.var_mut(v).driver_location = dword;
        dword += io_offset::size_of(sh, PASS, var.ty, type_size_dwords)?;
    }
    let progress = each_instr(sh, &mut |sh, i| {
        if intrinsic_op(sh, i) != Some(NirIntrinsic::LoadDeref) {
            return Ok(false);
        }
        let Some(dr) = deref_of(sh, sh.src_def(sh.instr_src(i, 0))) else { return Ok(false) };
        if dr.modes != mode::UNIFORM {
            return Ok(false);
        }
        let deref = sh.src_def(sh.instr_src(i, 0));
        if io_offset::known_out_of_bounds(sh, deref) {
            return refuse(PASS, "a uniform read known to be out of bounds");
        }
        let var = *sh.var(dr.var);
        let d = sh.instr(i).def;
        let (comps, bits) = (sh.def(d).comps, sh.def(d).bits);
        /* lower_load (nir_lower_io.c:494-559): a 16-bit load (a mediump
         * float uniform that lower_precision made float16, as panfrost sets
         * fp16_const_buffers: lower_precision.cpp:1022-1035, pan_screen.c:
         * 588) takes the last branch like a 32-bit one, at its own bit
         * size; a boolean is a 32-bit load narrowed by a b2b1 (:543-549) */
        let (bits, boolean) = match bits {
            16 | 32 => (bits, false),
            1 => (32, true),
            _ => return refuse(PASS, "a 64-bit uniform load"),
        };
        let base = var.driver_location as i32;
        let range = io_offset::size_of(sh, PASS, var.ty, type_size_dwords)? as i32;
        let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
        /* nir_lower_io: get_io_offset */
        let uniform_offset = io_offset::io_offset(&mut b, PASS, deref, type_size_dwords)?;
        /* nir_lower_uniforms_to_ubo, multiplier 4 */
        let ubo_idx = b.imm(32, 0)?;
        let two = b.imm(32, 2)?;
        let mut offset = b.alu(NirOp::Ishl, &[uniform_offset.into(), two.into()])?;
        if base != 0 {
            let c = b.imm(32, (base * 4) as u64)?;
            offset = b.alu(NirOp::Iadd, &[offset.into(), c.into()])?;
        }
        /* the alignment: Mesa's own sum for a constant offset source
         * (the offset itself, not times 4), else the multiplier */
        let (align_mul, align_offset) = match io_offset::as_const(b.sh, uniform_offset) {
            Some(c) => (NIR_ALIGN_MUL_MAX, (c as i32 + base * 4) % NIR_ALIGN_MUL_MAX),
            None => (4.max(bits as i32 / 8), 0),
        };
        let load = b.intrinsic(
            NirIntrinsic::LoadUbo,
            comps,
            bits,
            &[ubo_idx, offset],
            &[
                Ix::Set(NirIndex::Access, 0),
                Ix::Set(NirIndex::AlignMul, align_mul),
                Ix::Set(NirIndex::AlignOffset, align_offset),
                Ix::Set(NirIndex::RangeBase, base * 4),
                Ix::Set(NirIndex::Range, range * 4),
            ],
        )?;
        let value = if boolean { b.alu(NirOp::B2b1, &[load.into()])? } else { load };
        sh.def_rewrite_uses(d, value);
        sh.instr_remove(i);
        Ok(true)
    })?;
    Ok((progress, progress))
}

// ---- nir_recompute_io_bases ----

/// The IO intrinsics `nir_get_io_intrinsic` (nir_recompute_io_bases.c:
/// 30-60) finds here, with their mode.
fn io_mode(sh: &Shader, i: InstrId) -> Option<u32> {
    match intrinsic_op(sh, i)? {
        NirIntrinsic::LoadInput | NirIntrinsic::LoadInterpolatedInput => Some(mode::SHADER_IN),
        NirIntrinsic::StoreOutput => Some(mode::SHADER_OUT),
        _ => None,
    }
}

/// `nir_shader::num_inputs` and `num_outputs`, which
/// `nir_recompute_io_bases` and `nir_unlower_io_to_vars` set (and report
/// as progress when they change).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct IoCounts {
    pub num_inputs: u32,
    pub num_outputs: u32,
}

/// `nir_recompute_io_bases` (nir_recompute_io_bases.c:67-218): each IO
/// intrinsic of `modes` gets as its base the number of used locations of
/// its kind below its own, and `counts` the number of locations used.
/// Refused: dual-source outputs and the fragment shader's per-primitive
/// inputs.
pub fn recompute_io_bases(sh: &mut Shader, modes: u32, counts: &mut IoCounts) -> R<bool> {
    const PASS: &str = "nir_recompute_io_bases";
    let (mut inputs, mut outputs) = (0u128, 0u128);
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            let Some(m) = io_mode(sh, i) else { continue };
            if m & modes == 0 {
                continue;
            }
            let sem = sh.io_semantics(i).unwrap_or_default();
            if sem.dual_source_blend_index {
                return refuse(PASS, "a dual-source output");
            }
            if sh.stage == Stage::Fragment && m == mode::SHADER_IN && matches!(sem.location, 21..=23) {
                return refuse(PASS, "a per-primitive fragment input");
            }
            /* mediump IO takes half the slots (:94-95) */
            let num_slots = if sem.medium_precision {
                (sem.num_slots as u32 + sem.high_16bits as u32).div_ceil(2)
            } else {
                sem.num_slots as u32
            };
            for s in 0..num_slots {
                let bit = 1u128 << (sem.location as u32 + s);
                if m == mode::SHADER_IN {
                    inputs |= bit;
                } else {
                    outputs |= bit;
                }
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    let below = |set: u128, loc: u8| (set & ((1u128 << loc) - 1)).count_ones() as i32;
    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            if let Some(m) = io_mode(sh, i).filter(|m| m & modes != 0) {
                let loc = sh.io_semantics(i).unwrap_or_default().location;
                let new_base = below(if m == mode::SHADER_IN { inputs } else { outputs }, loc);
                if idx(sh, i, NirIndex::Base) != new_base {
                    sh.set_index(i, NirIndex::Base, new_base);
                    progress = true;
                }
            }
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }
    if modes & mode::SHADER_IN != 0 && counts.num_inputs != inputs.count_ones() {
        counts.num_inputs = inputs.count_ones();
        progress = true;
    }
    if modes & mode::SHADER_OUT != 0 && counts.num_outputs != outputs.count_ones() {
        counts.num_outputs = outputs.count_ones();
        progress = true;
    }
    Ok(progress)
}

// ---- nir_lower_io_to_scalar ----

/// `nir_lower_io_to_scalar(shader, modes, NULL, NULL)`
/// (nir_lower_io_to_scalar.c:285-342) for `store_output`
/// (`lower_store_output_to_scalar`, :128-205) and the fragment shader's
/// `load_interpolated_input` and `load_input` (a flat varying)
/// (`lower_load_input_to_scalar`, :43-79): one
/// intrinsic per component, after its `nir_channel` of the value; a load's
/// channels gathered in a `vec` that replaces it. A store keeps the base,
/// not the range; a channel that writes nowhere (not a sysval output, not
/// a varying: no slot of this class) is refused rather than dropped.
pub fn lower_io_to_scalar(sh: &mut Shader, modes: u32) -> R<bool> {
    const PASS: &str = "nir_lower_io_to_scalar";
    super::nir_builder::intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Kind::Intrinsic { op, num_components, name, .. } = sh.instr(i).kind else { return Ok(false) };
        if num_components == 1 {
            return Ok(false);
        }
        match op {
            NirIntrinsic::StoreOutput if modes & mode::SHADER_OUT != 0 => {
                let sem = sh.io_semantics(i).unwrap_or_default();
                if sem.gs_streams != 0 || sem.no_varying || sem.no_sysval_output {
                    return refuse(PASS, "an output store with streams or no-varying flags");
                }
                let value = sh.src_def(sh.instr_src(i, 0));
                let offset = sh.src_def(sh.instr_src(i, 1));
                let (mask, base, newc, src_type) = (
                    idx(sh, i, NirIndex::WriteMask),
                    idx(sh, i, NirIndex::Base),
                    idx(sh, i, NirIndex::Component),
                    idx(sh, i, NirIndex::SrcType),
                );
                for c in 0..num_components as i32 {
                    if mask & (1 << c) == 0 {
                        continue;
                    }
                    if newc + c > 3 {
                        return refuse(PASS, "an output store past its slot's fourth component");
                    }
                    let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
                    let ch = super::nir_builder::channel(&mut b, value, c as u8)?;
                    b.intrinsic(
                        NirIntrinsic::StoreOutput,
                        1,
                        0,
                        &[ch, offset],
                        &[
                            Ix::Set(NirIndex::Base, base),
                            Ix::Set(NirIndex::WriteMask, 1),
                            Ix::Set(NirIndex::Component, (newc + c) % 4),
                            Ix::Set(NirIndex::SrcType, src_type),
                            Ix::Io(sem),
                        ],
                    )?;
                    let ni = sh.instr_prev(i);
                    sh.set_intrinsic_name(ni, name);
                }
                sh.instr_remove(i);
                Ok(true)
            }
            NirIntrinsic::LoadInterpolatedInput | NirIntrinsic::LoadInput if modes & mode::SHADER_IN != 0 => {
                let d = sh.instr(i).def;
                let bits = sh.def(d).bits;
                if bits != 32 {
                    return refuse(PASS, "an input load of other than 32 bits");
                }
                /* offset and vertex (if needed): the barycentrics and the
                 * offset of load_interpolated_input, the offset of
                 * load_input (:62-64) */
                let n = sh.instr_num_srcs(i) as usize;
                let mut srcs = [DefId::NONE; 2];
                for (s, d) in srcs.iter_mut().enumerate().take(n) {
                    *d = sh.src_def(sh.instr_src(i, s as u32));
                }
                let sem = sh.io_semantics(i).unwrap_or_default();
                let (base, newc, dest_type) =
                    (idx(sh, i, NirIndex::Base), idx(sh, i, NirIndex::Component), idx(sh, i, NirIndex::DestType));
                let mut loads = [DefId::NONE; 4];
                for c in 0..num_components as i32 {
                    if newc + c > 3 {
                        return refuse(PASS, "an input load past its slot's fourth component");
                    }
                    let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
                    loads[c as usize] = b.intrinsic(
                        op,
                        1,
                        bits,
                        &srcs[..n],
                        &[
                            Ix::Set(NirIndex::Base, base),
                            Ix::Set(NirIndex::Component, (newc + c) % 4),
                            Ix::Set(NirIndex::DestType, dest_type),
                            Ix::Io(sem),
                        ],
                    )?;
                    let ni = sh.def_instr(loads[c as usize]);
                    sh.set_intrinsic_name(ni, name);
                }
                let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
                let v = vec(&mut b, &loads[..num_components as usize])?;
                /* nir_def_replace */
                sh.def_rewrite_uses(d, v);
                sh.instr_remove(i);
                Ok(true)
            }
            _ => Ok(false),
        }
    })
}

// ---- nir_opt_vectorize_io ----

/// `nir_index_instrs`: every instruction numbered in program order.
fn index_instrs<'a>(sh: &Shader<'_, 'a>) -> R<InstrNumbers<'a>> {
    let mut num = InstrNumbers::new(sh)?;
    let mut n = 0;
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            num.set(i, n);
            n += 1;
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(num)
}

/// `compare_is_not_vectorizable` (nir_opt_vectorize_io.c:33-117) for the
/// 32-bit scalar IO of this class.
fn not_vectorizable(sh: &Shader, a: InstrId, b: InstrId) -> core::cmp::Ordering {
    use core::cmp::Ordering::Equal;
    let (oa, ob) = (intrinsic_op(sh, a).unwrap(), intrinsic_op(sh, b).unwrap());
    if oa != ob {
        return (oa as u32).cmp(&(ob as u32));
    }
    let off = |i: InstrId| {
        let n = if matches!(oa, NirIntrinsic::LoadInterpolatedInput | NirIntrinsic::StoreOutput) { 1 } else { 0 };
        sh.def(sh.src_def(sh.instr_src(i, n))).index
    };
    if off(a) != off(b) {
        return off(a).cmp(&off(b));
    }
    if oa == NirIntrinsic::LoadInterpolatedInput {
        let (ba, bb) = (sh.def(sh.src_def(sh.instr_src(a, 0))).index, sh.def(sh.src_def(sh.instr_src(b, 0))).index);
        if ba != bb {
            return ba.cmp(&bb);
        }
    }
    let (sa, sb) = (sh.io_semantics(a).unwrap_or_default(), sh.io_semantics(b).unwrap_or_default());
    if sa.location != sb.location {
        return sa.location.cmp(&sb.location);
    }
    if sa.medium_precision != sb.medium_precision {
        return sa.medium_precision.cmp(&sb.medium_precision);
    }
    if sa.per_view != sb.per_view {
        return sa.per_view.cmp(&sb.per_view);
    }
    if sa.interp_explicit_strict != sb.interp_explicit_strict {
        return sa.interp_explicit_strict.cmp(&sb.interp_explicit_strict);
    }
    let ty = |i: InstrId| {
        if oa == NirIntrinsic::StoreOutput {
            idx(sh, i, NirIndex::SrcType)
        } else {
            idx(sh, i, NirIndex::DestType)
        }
    };
    if ty(a) != ty(b) {
        return ty(a).cmp(&ty(b));
    }
    Equal
}

/// The most IO intrinsics one block batches here.
const MAX_BATCH: usize = 256;

/// `nir_opt_vectorize_io(shader, modes, false)` (nir_opt_vectorize_io.c:
/// 545-671) for scalar 32-bit `store_output` and `load_interpolated_input`
/// in one block each: the IO of a block sorted into groups
/// (`compare_intr`, :119-131), each group's consecutive channels joined:
/// stores into the last one with a `vec` before it (`vectorize_store`,
/// :215-374), loads into one before the first with `mov`s of its channels
/// (`vectorize_load`, :151-213). A store to a channel stored before in the
/// group removes the earlier one. Refused: 16-bit IO (the merge steps of
/// :386-420), output loads.
pub fn opt_vectorize_io(sh: &mut Shader, modes: u32) -> R<bool> {
    const PASS: &str = "nir_opt_vectorize_io";
    let num = index_instrs(sh)?;
    let mut progress = false;
    let mut blk = sh.start_block();
    while !blk.is_none() {
        let next_block = sh.block_cf_tree_next(blk);
        let mut batch = [InstrId::NONE; MAX_BATCH];
        let mut n = 0;
        for i in sh.block_instrs(blk) {
            let Some(op) = intrinsic_op(sh, i) else { continue };
            let wanted = match op {
                NirIntrinsic::LoadInput | NirIntrinsic::LoadInterpolatedInput => modes & mode::SHADER_IN != 0,
                NirIntrinsic::StoreOutput => modes & mode::SHADER_OUT != 0,
                _ => false,
            };
            if !wanted {
                continue;
            }
            let value = if op == NirIntrinsic::StoreOutput { sh.src_def(sh.instr_src(i, 0)) } else { sh.instr(i).def };
            if sh.def(value).comps != 1 || sh.def(value).bits != 32 {
                return refuse(PASS, "IO other than scalar 32-bit");
            }
            if n == MAX_BATCH {
                return refuse(PASS, "more than 256 IO intrinsics in a block");
            }
            batch[n] = i;
            n += 1;
        }
        progress |= vectorize_batch(sh, &num, &mut batch[..n])?;
        blk = next_block;
    }
    num.release(sh.arena);
    sh.progress(progress, metadata::BLOCK_INDEX | metadata::DOMINANCE);
    Ok(progress)
}

/// `vectorize_batch` (:422-487).
fn vectorize_batch(sh: &mut Shader, num: &InstrNumbers, io: &mut [InstrId]) -> R<bool> {
    if io.len() <= 1 {
        return Ok(false);
    }
    /* the instruction index breaks every tie: a total order, which any
     * sort gives alike */
    io.sort_unstable_by(|&a, &b| not_vectorizable(sh, a, b).then(num.get(a).cmp(&num.get(b))));
    let mut chan = [InstrId::NONE; 4];
    let mut mask = 0u32;
    let mut prev = InstrId::NONE;
    let mut progress = false;
    for &i in io.iter() {
        if !prev.is_none() && not_vectorizable(sh, prev, i) != core::cmp::Ordering::Equal {
            if mask.count_ones() > 1 {
                progress |= vectorize_slot(sh, num, &chan, mask)?;
            }
            chan = [InstrId::NONE; 4];
            mask = 0;
        }
        let c = idx(sh, i, NirIndex::Component) as usize;
        let is_store = intrinsic_op(sh, i) == Some(NirIntrinsic::StoreOutput);
        if is_store && !chan[c].is_none() {
            sh.instr_remove(chan[c]);
        }
        chan[c] = i;
        prev = i;
        mask |= 1 << c;
    }
    if !prev.is_none() && mask.count_ones() > 1 {
        progress |= vectorize_slot(sh, num, &chan, mask)?;
    }
    Ok(progress)
}

/// `vectorize_slot` (:376-420), the `vectorize_the_rest` step (32-bit
/// channels, no holes allowed).
fn vectorize_slot(sh: &mut Shader, num: &InstrNumbers, chan: &[InstrId; 4], mut mask: u32) -> R<bool> {
    let mut progress = false;
    let is_load = intrinsic_op(sh, chan[mask.trailing_zeros() as usize]) != Some(NirIntrinsic::StoreOutput);
    while mask != 0 {
        /* u_bit_scan_consecutive_range */
        let start = mask.trailing_zeros();
        let count = (mask >> start).trailing_ones();
        mask &= !(((1u32 << count) - 1) << start);
        if count == 1 {
            continue;
        }
        if is_load {
            vectorize_load(sh, num, chan, start as usize, count as usize)?;
        } else {
            vectorize_store(sh, num, chan, start as usize, count as usize)?;
        }
        progress = true;
    }
    Ok(progress)
}

/// `vectorize_store` (:215-374): the last store of the range takes the
/// whole range, its value a `vec` of the stored channels made before it.
fn vectorize_store(sh: &mut Shader, num: &InstrNumbers, chan: &[InstrId; 4], start: usize, count: usize) -> R<()> {
    let range = start..start + count;
    let last = range.clone().map(|k| chan[k]).max_by_key(|&i| num.get(i)).unwrap();
    let mut sem = sh.io_semantics(last).unwrap_or_default();
    sem.gs_streams = 0;
    for k in range.clone() {
        let s = sh.io_semantics(chan[k]).unwrap_or_default();
        if !s.no_sysval_output {
            sem.no_sysval_output = false;
        }
        if !s.no_varying {
            sem.no_varying = false;
        }
        if !s.no_signed_zero {
            sem.no_signed_zero = false;
        }
    }
    sh.set_io_semantics(last, sem);
    sh.set_index(last, NirIndex::Component, (start & 3) as i32);
    sh.set_index(last, NirIndex::WriteMask, (1 << count) - 1);
    if let Kind::Intrinsic { ref mut num_components, .. } = sh.instr_mut(last).kind {
        *num_components = count as u8;
    }
    let mut values = [DefId::NONE; 4];
    for (n, k) in range.clone().enumerate() {
        values[n] = sh.src_def(sh.instr_src(chan[k], 0));
    }
    let mut b = Builder::at(sh, Cursor::BeforeInstr(last));
    let v = vec(&mut b, &values[..count])?;
    let s = sh.instr_src(last, 0);
    sh.src_rewrite(s, v);
    for k in range {
        if chan[k] != last {
            sh.instr_remove(chan[k]);
        }
    }
    Ok(())
}

/// `vectorize_load` (:151-213): one load before the first of the range,
/// each old load replaced by a `mov` of its channel.
fn vectorize_load(sh: &mut Shader, num: &InstrNumbers, chan: &[InstrId; 4], start: usize, count: usize) -> R<()> {
    let range = start..start + count;
    let first = range.clone().map(|k| chan[k]).min_by_key(|&i| num.get(i)).unwrap();
    let Kind::Intrinsic { op, .. } = sh.instr(first).kind else { unreachable!() };
    let bits = sh.def(sh.instr(first).def).bits;
    let mut sem = sh.io_semantics(first).unwrap_or_default();
    for k in range.clone() {
        if !sh.io_semantics(chan[k]).unwrap_or_default().no_signed_zero {
            sem.no_signed_zero = false;
        }
    }
    let nsrcs = sh.instr_num_srcs(first);
    let mut srcs = [DefId::NONE; 2];
    for s in 0..nsrcs {
        srcs[s as usize] = sh.src_def(sh.instr_src(first, s));
    }
    let mut ixs = [Ix::Set(NirIndex::Base, idx(sh, first, NirIndex::Base)); 5];
    let mut nix = 1;
    if op == NirIntrinsic::LoadInput {
        ixs[nix] = Ix::Set(NirIndex::Range, idx(sh, first, NirIndex::Range));
        nix += 1;
    }
    ixs[nix] = Ix::Set(NirIndex::Component, (start & 3) as i32);
    ixs[nix + 1] = Ix::Set(NirIndex::DestType, idx(sh, first, NirIndex::DestType));
    ixs[nix + 2] = Ix::Io(sem);
    nix += 3;
    let mut b = Builder::at(sh, Cursor::BeforeInstr(first));
    /* nir_intrinsic_instr_create: the new load has no name (:160-161) */
    let def = b.intrinsic(op, count as u8, bits, &srcs[..nsrcs as usize], &ixs[..nix])?;
    let ni = sh.def_instr(def);
    for (n, k) in range.enumerate() {
        if chan[k].is_none() {
            continue;
        }
        let old = sh.instr(chan[k]).def;
        let mut b = Builder::at(sh, Cursor::BeforeInstr(first));
        b.cursor = Cursor::AfterInstr(sh_last_inserted(b.sh, ni, n));
        let c = super::nir_builder::channel(&mut b, def, n as u8)?;
        sh.def_rewrite_uses(old, c);
        sh.instr_remove(chan[k]);
    }
    Ok(())
}

/// Where `vectorize_load`'s builder is after `n` channels: it stays after
/// the last instruction it inserted (the new load, then each `mov`).
fn sh_last_inserted(sh: &Shader, load: InstrId, n: usize) -> InstrId {
    let mut i = load;
    for _ in 0..n {
        i = sh.instr_next(i);
    }
    i
}

// ---- nir_unlower_io_to_vars ----

/// `gl_varying_slot_name_for_stage` (shader_enums.c) of
/// `VARYING_SLOT_VAR0` to `VARYING_SLOT_VAR31`.
const VARYING_SLOT_NAMES: [&str; 32] = [
    "VARYING_SLOT_VAR0",
    "VARYING_SLOT_VAR1",
    "VARYING_SLOT_VAR2",
    "VARYING_SLOT_VAR3",
    "VARYING_SLOT_VAR4",
    "VARYING_SLOT_VAR5",
    "VARYING_SLOT_VAR6",
    "VARYING_SLOT_VAR7",
    "VARYING_SLOT_VAR8",
    "VARYING_SLOT_VAR9",
    "VARYING_SLOT_VAR10",
    "VARYING_SLOT_VAR11",
    "VARYING_SLOT_VAR12",
    "VARYING_SLOT_VAR13",
    "VARYING_SLOT_VAR14",
    "VARYING_SLOT_VAR15",
    "VARYING_SLOT_VAR16",
    "VARYING_SLOT_VAR17",
    "VARYING_SLOT_VAR18",
    "VARYING_SLOT_VAR19",
    "VARYING_SLOT_VAR20",
    "VARYING_SLOT_VAR21",
    "VARYING_SLOT_VAR22",
    "VARYING_SLOT_VAR23",
    "VARYING_SLOT_VAR24",
    "VARYING_SLOT_VAR25",
    "VARYING_SLOT_VAR26",
    "VARYING_SLOT_VAR27",
    "VARYING_SLOT_VAR28",
    "VARYING_SLOT_VAR29",
    "VARYING_SLOT_VAR30",
    "VARYING_SLOT_VAR31",
];

/// `nir_unlower_io_to_vars(nir, false)` (nir_unlower_io_to_vars.c:
/// 684-788) for a vertex or fragment shader without IO variables: the
/// output bases (and a fragment shader's input bases) are recomputed,
/// a variable is made for each IO location the instructions name
/// (`create_vars`, :218-534: a vertex input is a vec4, a varying as wide
/// as its highest component used, named as the intrinsic), and each IO
/// intrinsic becomes a deref of it after it and a `load_deref` or
/// `store_deref` (`unlower_io_to_vars`, :536-682). A fragment input
/// loaded at a run-time offset makes an array variable of its slots,
/// as wide as the widest of them, and its load reads the element at
/// `0 + offset`. Refused: compact or per-vertex IO, an output at a
/// run-time offset, an array's slot that a direct access named first
/// (Mesa makes the variable again as an array) or that another array
/// covers, and a store that does not start at component 0.
///
/// One step is not Mesa 26.2.1's: a fragment input is mediump when every
/// load of its slots is. `create_vars` takes the precision of the access it
/// meets first (nir_unlower_io_to_vars.c:385-386), and `nir_opt_varyings`
/// has put a highp varying into a mediump one's slot before: read second,
/// the highp one is loaded at 16 bits on arch 7 (`nir_lower_mediump_io`),
/// without the range and the precision GLSL ES gives it (issue #36833). A
/// vertex output keeps Mesa's precision: it is stored at 32 bits either way.
/// Mesa's b2c14af89276 gives the two varyings slots of their own; this step
/// goes when the pinned Mesa has it.
pub fn unlower_io_to_vars(sh: &mut Shader, counts: &mut IoCounts) -> R<bool> {
    const PASS: &str = "nir_unlower_io_to_vars";
    for v in (0..sh.num_vars()).map(VarId) {
        if sh.var(v).mode & (mode::SHADER_IN | mode::SHADER_OUT) != 0 {
            return refuse(PASS, "IO variables left before the pass");
        }
    }
    let modes = mode::SHADER_OUT | if sh.stage != Stage::Vertex { mode::SHADER_IN } else { 0 };
    let progress = recompute_io_bases(sh, modes, counts)?;

    /* gather_component_masks (:165-216) */
    let mut masks = [0u8; 256];
    /* the slots with a fragment input's load that is not of medium precision */
    let mut highp = [false; 256];
    let mut any = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            let Some(m) = io_mode(sh, i) else { continue };
            any = true;
            let sem = sh.io_semantics(i).unwrap_or_default();
            if let Some(off) = src_as_const(sh, sh.instr_src(i, offset_src(sh, i, m))) {
                if off != 0 {
                    return refuse(PASS, "an IO access at a slot offset");
                }
                if sem.num_slots != 1 {
                    return refuse(PASS, "IO of more than one slot");
                }
            } else if m == mode::SHADER_OUT || sh.stage != Stage::Fragment {
                return refuse(PASS, "an indirect IO access other than a fragment input's");
            } else if sem.num_slots < 2 || sem.location as usize + sem.num_slots as usize > 128 {
                /* parse_intrinsic's assumption (:128-130) */
                return refuse(PASS, "an indirect IO access of one slot");
            }
            let comp = idx(sh, i, NirIndex::Component) as u32;
            let mask = if m == mode::SHADER_OUT {
                idx(sh, i, NirIndex::WriteMask) as u32
            } else {
                sh.def_components_read(sh.instr(i).def)
            } << comp;
            let k = sem.location as usize + if m == mode::SHADER_OUT { 128 } else { 0 };
            masks[k] |= mask as u8;
            if m == mode::SHADER_IN && !sem.medium_precision {
                highp[k..k + sem.num_slots as usize].fill(true);
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    if !any {
        return Ok(progress);
    }

    /* create_vars (:218-534), the variables of the locations in the order
     * the instructions name them */
    let mut vars = [VarId::NONE; 256];
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            if let Some(m) = io_mode(sh, i) {
                let sem = sh.io_semantics(i).unwrap_or_default();
                let k = sem.location as usize + if m == mode::SHADER_OUT { 128 } else { 0 };
                let indirect = src_as_const(sh, sh.instr_src(i, offset_src(sh, i, m))).is_none();
                if indirect {
                    /* an array's slots are its own from the first access
                     * on (:229-243, :396-437 make the variable again or
                     * merge two) */
                    let n = sem.num_slots as usize;
                    let own = |v: VarId| {
                        !v.is_none() && sh.var(v).location == sem.location as i32 && sh.var(v).ty.array == n as u32
                    };
                    if vars[k..k + n].iter().any(|&v| !v.is_none()) && !vars[k..k + n].iter().all(|&v| own(v)) {
                        return refuse(PASS, "an indirectly indexed input whose slots another variable has");
                    }
                }
                if vars[k].is_none() {
                    let Kind::Intrinsic { name, .. } = sh.instr(i).kind else { unreachable!() };
                    /* an intrinsic with no name (one nir_opt_vectorize_io
                     * made) names its variable after its slot (:366-375) */
                    let var_name = if !name.is_none() {
                        sh.var(name).name
                    } else if let Some(&n) = VARYING_SLOT_NAMES
                        .get((sem.location as usize).wrapping_sub(VARYING_SLOT_VAR0 as usize))
                        .filter(|_| m == mode::SHADER_IN && sh.stage == Stage::Fragment)
                    {
                        n
                    } else {
                        return refuse(PASS, "an IO intrinsic with no variable name");
                    };
                    let ty_bits = if m == mode::SHADER_OUT {
                        idx(sh, i, NirIndex::SrcType)
                    } else {
                        idx(sh, i, NirIndex::DestType)
                    };
                    let base = match AluType(ty_bits as u8).base() {
                        AluType::FLOAT => BaseType::Float,
                        AluType::INT => BaseType::Int,
                        AluType::UINT => BaseType::Uint,
                        _ => return refuse(PASS, "IO of a type other than float, int or uint"),
                    };
                    /* the widest of the slots (:333-341) */
                    let slots = if indirect { sem.num_slots as usize } else { 1 };
                    let comps = if sh.stage == Stage::Vertex && m == mode::SHADER_IN {
                        4
                    } else {
                        masks[k..k + slots].iter().map(|m| 8 - m.leading_zeros() as u8).max().unwrap_or(0)
                    };
                    /* the interpolation (:493-531): the barycentric's mode,
                     * flat for a fragment shader's load_input, else none; and
                     * whether it is at the centroid (nir_opt_varyings puts
                     * no centroid input into a slot read elsewhere, so
                     * interp_deref_at_centroid is not needed; one is
                     * refused below) */
                    let (interpolation, centroid) = match intrinsic_op(sh, i) {
                        Some(NirIntrinsic::LoadInterpolatedInput) => {
                            let baryc = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
                            let centroid = intrinsic_op(sh, baryc) == Some(NirIntrinsic::LoadBarycentricCentroid);
                            (idx(sh, baryc, NirIndex::InterpMode) as u8, centroid)
                        }
                        Some(NirIntrinsic::LoadInput) if sh.stage == Stage::Fragment => (INTERP_MODE_FLAT, false),
                        _ => (0, false),
                    };
                    let v = sh.var_create(Var {
                        mode: m,
                        interpolation,
                        centroid,
                        ty: Type { array: if indirect { slots as u32 } else { 0 }, ..Type::vec(base, comps) },
                        /* not Mesa's for a fragment input (the function's
                         * comment) */
                        precision: if sem.medium_precision && !highp[k..k + slots].contains(&true) { 2 } else { 1 },
                        location: sem.location as i32,
                        location_frac: 0,
                        driver_location: idx(sh, i, NirIndex::Base) as u32,
                        name: var_name,
                    })?;
                    vars[k..k + slots].fill(v);
                }
            }
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }

    /* unlower_io_to_vars (:536-682) */
    super::nir_builder::intrinsics_pass::<PassError>(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Some(m) = io_mode(sh, i) else { return Ok(false) };
        let sem = sh.io_semantics(i).unwrap_or_default();
        let var = vars[sem.location as usize + if m == mode::SHADER_OUT { 128 } else { 0 }];
        let comp = idx(sh, i, NirIndex::Component) as u32;
        let var_comps = sh.var(var).ty.vec;
        if intrinsic_op(sh, i) == Some(NirIntrinsic::LoadInterpolatedInput) {
            let baryc = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
            if (intrinsic_op(sh, baryc) == Some(NirIntrinsic::LoadBarycentricCentroid)) != sh.var(var).centroid {
                return refuse(PASS, "a slot read both at the pixel centre and at the centroid");
            }
        }
        let (var_location, array) = (sh.var(var).location, sh.var(var).ty.array);
        let offset = sh.src_def(sh.instr_src(i, offset_src(sh, i, m)));
        let indirect = src_as_const(sh, sh.instr_src(i, offset_src(sh, i, m))).is_none();
        let mut b = Builder::at(sh, Cursor::AfterInstr(i));
        let mut deref = b.deref_var(var)?;
        if array > 1 {
            /* the element (:608-614): the slot's distance from the
             * variable's first, plus the run-time offset */
            let mut index = b.imm(32, (sem.location as i32 - var_location) as u32 as u64)?;
            if indirect {
                index = b.alu(NirOp::Iadd, &[index.into(), offset.into()])?;
            }
            let di = b.sh.def_instr(deref);
            let elem = super::deref::build_array(&mut b, di, index)?;
            deref = b.sh.instr(elem).def;
        }
        if m == mode::SHADER_OUT {
            let value = b.sh.src_def(b.sh.instr_src(i, 0));
            let mask = idx(b.sh, i, NirIndex::WriteMask) << comp;
            let value = shift_channels(&mut b, value, comp as u8, var_comps)?;
            b.intrinsic(
                NirIntrinsic::StoreDeref,
                var_comps,
                0,
                &[deref, value],
                &[Ix::Set(NirIndex::WriteMask, mask), Ix::Set(NirIndex::Access, 0)],
            )?;
        } else {
            let d = b.sh.instr(i).def;
            let n = b.sh.def(d).comps as u32;
            let mut load =
                b.intrinsic(NirIntrinsic::LoadDeref, var_comps, 32, &[deref], &[Ix::Set(NirIndex::Access, 0)])?;
            /* nir_pad_vec4 (nir_builder.h:1622-1638, 1668-1672): the
             * channels, then one undef (made at the impl's top) for each
             * channel past them; then nir_channels */
            if var_comps != 4 {
                let undef = b.undef(1, 32)?;
                let mut srcs = [AluSrc::from(undef); 4];
                for (c, s) in srcs.iter_mut().enumerate().take(var_comps as usize) {
                    *s = AluSrc::swz(load, &[c as u8]);
                }
                load = b.alu(NirOp::Vec4, &srcs)?;
            }
            let v = channels(&mut b, load, ((1 << n) - 1) << comp)?;
            sh.def_rewrite_uses(d, v);
        }
        sh.instr_remove(i);
        Ok(true)
    })?;
    /* the IO variables' slots (:744-752): an array's elements, else one */
    counts.num_inputs = 0;
    counts.num_outputs = 0;
    for v in (0..sh.num_vars()).map(VarId) {
        let slots = sh.var(v).ty.array.max(1);
        match sh.var(v).mode {
            mode::SHADER_IN => counts.num_inputs += slots,
            mode::SHADER_OUT => counts.num_outputs += slots,
            _ => {}
        }
    }
    Ok(true)
}

/// The offset source of the IO intrinsic `i` of mode `m`
/// (`nir_get_io_offset_src`).
fn offset_src(sh: &Shader, i: InstrId, m: u32) -> u32 {
    if m == mode::SHADER_OUT || intrinsic_op(sh, i) == Some(NirIntrinsic::LoadInterpolatedInput) {
        1
    } else {
        0
    }
}

// ---- the link's facts of the other stage ----

/// What the link of a vertex shader with a fragment shader knows of
/// each from the other's `ssa` print, for `nir_link_varying_precision`
/// and the final places; `nir_opt_varyings` takes the other shader
/// itself (`super::opt_varyings`).
#[derive(Clone, Copy, Debug, Default)]
pub struct VaryingLink<'l> {
    /// The precision of each fragment shader input, by varying location
    /// at the temporary places (`GLSL_PRECISION_*`: 1 highp, 2 mediump, 3
    /// lowp), for the vertex shader's `nir_link_varying_precision`.
    /// `None`: not known, and a vertex shader with a varying is refused.
    pub fs_precision: Option<&'l [(u8, u8)]>,
    /// The precision of each vertex output with a location, at the
    /// temporary places: (location, first component, `GLSL_PRECISION_*`),
    /// for the fragment shader's. `None`: not known, and a fragment
    /// shader with a varying input is refused.
    pub vs_precision: Option<&'l [(u8, u8, u8)]>,
    /// Each varying's temporary and final place
    /// ([`super::link_varyings::Placement::places`]), for
    /// [`super::link_varyings::assign_final_varying_locations`]. `None`: not
    /// known, and every varying is refused.
    pub places: Option<&'l [Place]>,
}

/// `nir_link_varying_precision(vs, fs)` (nir_linking_helpers.c:1284-1332):
/// each vertex output with a location that the fragment shader reads at
/// the same location takes the lower of the two precisions
/// (`nir_link_precision` with `fs`: the larger value; none gives way).
/// Returns `None` when the fragment shader's precisions are not known and
/// an output has a varying location.
pub fn link_varying_precision(sh: &mut Shader, link: &VaryingLink) -> Option<()> {
    for v in (0..sh.num_vars()).map(VarId) {
        let var = *sh.var(v);
        if var.mode != mode::SHADER_OUT || var.location < 0 {
            continue;
        }
        let consumer = match link.fs_precision {
            Some(p) => p.iter().find(|x| x.0 as i32 == var.location).map(|x| x.1),
            None if var.location >= VARYING_SLOT_VAR0 as i32 => return None,
            None => None,
        };
        let Some(c) = consumer else { continue };
        sh.var_mut(v).precision = link_precision(var.precision, c);
    }
    Some(())
}

/// `nir_link_precision` (nir_linking_helpers.c:1270-1282) with a fragment
/// shader: the larger value, none gives way.
fn link_precision(producer: u8, consumer: u8) -> u8 {
    if producer == 0 {
        consumer
    } else if consumer == 0 {
        producer
    } else {
        producer.max(consumer)
    }
}

/// `nir_link_varying_precision(vs, fs)` (nir_linking_helpers.c:1284-1332)
/// on the fragment shader: each input with a vertex output at the same
/// location and component (`find_consumer_variable`) takes the lower of
/// the two precisions, as the output does. Returns `None` when the
/// vertex shader's precisions are not known and an input has a varying
/// location.
pub fn link_varying_precision_fs(sh: &mut Shader, link: &VaryingLink) -> Option<()> {
    for v in (0..sh.num_vars()).map(VarId) {
        let var = *sh.var(v);
        if var.mode != mode::SHADER_IN || var.location < 0 {
            continue;
        }
        let producer = match link.vs_precision {
            Some(p) => p.iter().find(|x| x.0 as i32 == var.location && x.1 == var.location_frac).map(|x| x.2),
            None if var.location >= VARYING_SLOT_VAR0 as i32 => return None,
            None => None,
        };
        let Some(p) = producer else { continue };
        sh.var_mut(v).precision = link_precision(p, var.precision);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    use super::super::{mode, Shader, Stage};
    use super::*;

    /// A sampler uniform takes no dword: the vector after it is read at
    /// dword 0 (`range_base=0`). tex_comp (fragment), Mesa's print before
    /// the state tracker's `nir_lower_io` and after its
    /// `nir_lower_uniforms_to_ubo`.
    #[test]
    fn a_sampler_uniform_takes_no_dword() {
        check(Stage::Fragment, SAMPLER_BEFORE, Some(SAMPLER_AFTER), &mut |sh| lower_uniforms(sh).map(|p| p.0));
    }

    const SAMPLER_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D s (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp vec2 u (1, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &s (uniform lowp sampler2D)
    32     %1 = load_const (0x00000000)
    32x2   %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %3 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32     %4 = mov %3.x
    32     %5 = mov %3.y
    32x2   %6 = vec2 %4, %5
    32     %7 = deref_var &u (uniform highp vec2)
    32x2   %8 = @load_deref (%7) (access=none)
    32x2   %9 = fmul %6, %8
    16x4  %10 = (float16)tex %0 (texture_deref), %0 (sampler_deref), %9 (coord), 2D
    32x4  %11 = f2f32 %10
                @store_output (%11, %1 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
    const SAMPLER_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &s (uniform lowp sampler2D)
    32     %1 = load_const (0x00000000)
    32x2   %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %3 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32     %4 = mov %3.x
    32     %5 = mov %3.y
    32x2   %6 = vec2 %4, %5
    32     %7 = deref_var &u (uniform highp vec2)
    32     %8 = load_const (0x00000000)
    32     %9 = load_const (0x00000000 = 0.000000)
    32    %10 = load_const (0x00000002)
    32    %11 = ishl %8 (0x0), %10 (0x2)
    32x2  %12 = @load_ubo (%9 (0x0), %11) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    32x2  %13 = fmul %6, %12
    16x4  %14 = (float16)tex %0 (texture_deref), %0 (sampler_deref), %13 (coord), 2D
    32x4  %15 = f2f32 %14
                @store_output (%15, %1 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";

    /// A uniform of a structure type is refused before any change: its
    /// dwords are not known (the fields are only those the print names).
    /// deqp_boolpix_lk_uniform_struct's fragment shader, cut to `val.b`.
    #[test]
    fn a_structure_uniform_is_refused() {
        const TEXT: &str = r"decl_var uniform INTERP_MODE_NONE none Struct val (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump float16_t ref_out0 (~0, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &val (uniform Struct)
    32    %1 = deref_struct &%0->b (uniform float)  // &val.b
    32    %2 = @load_deref (%1) (access=none)
               // succs: b1
    block b1:
}
";
        assert_eq!(
            super::super::parse::run(Stage::Fragment, TEXT, &mut |sh| lower_uniforms(sh).map(|p| p.0)),
            Err(PassError::Refused {
                pass: "nir_lower_io",
                shape: "a uniform of a structure type (its layout is not known)"
            })
        );
    }

    /// A fragment input's load gets its offset first and its barycentric
    /// after (`get_io_offset`, then `emit_load`). cmp_fne (fragment),
    /// Mesa's prints around the link's `nir_lower_io`.
    #[test]
    fn a_fragment_input_load_takes_its_offset_first() {
        check(
            Stage::Fragment,
            r"decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none mediump vec4 out@gl_FragColor-temp
    block b0:   // preds:
    32x3   %0 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &v (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    1      %3 = fneu %2.x, %2.y // preserve:inf,nan
    32     %4 = b2f32 %3
    32     %5 = deref_var &out@gl_FragColor-temp (function_temp mediump vec4)
    32x4   %6 = vec4 %4, %0 (0x0, 0x0, 0x3f800000).x, %0 (0x0, 0x0, 0x3f800000).y, %0 (0x0, 0x0, 0x3f800000).z
                @store_deref (%5, %6) (wrmask=xyzw, access=none)
    32     %7 = deref_var &out@gl_FragColor-temp (function_temp mediump vec4)
    32     %8 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4   %9 = @load_deref (%7) (access=none)
                @store_deref (%8, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
            Some(
                r"decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none mediump vec4 out@gl_FragColor-temp
    block b0:   // preds:
    32x3   %0 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &v (shader_in highp vec4)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x4   %4 = @load_interpolated_input (%3, %2 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    1      %5 = fneu %4.x, %4.y // preserve:inf,nan
    32     %6 = b2f32 %5
    32     %7 = deref_var &out@gl_FragColor-temp (function_temp mediump vec4)
    32x4   %8 = vec4 %6, %0 (0x0, 0x0, 0x3f800000).x, %0 (0x0, 0x0, 0x3f800000).y, %0 (0x0, 0x0, 0x3f800000).z
                @store_deref (%7, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &out@gl_FragColor-temp (function_temp mediump vec4)
    32    %10 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %11 = @load_deref (%9) (access=none)
    32    %12 = load_const (0x00000000)
                @store_output (%11, %12 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
",
            ),
            &mut |sh| lower_io(sh, TypeSize::Vec4),
        );
    }

    /// The temporaries of `nir_lower_io_vars_to_temporaries` become
    /// function temporaries, their derefs too. gm2_fsop_6 (vertex), Mesa's prints around its
    /// `nir_lower_global_vars_to_local` in the link.
    #[test]
    fn the_output_temporaries_become_locals() {
        check(
            Stage::Vertex,
            THE_OUTPUT_TEMPORARIES_BECOME_LOCALS_BEFORE,
            Some(THE_OUTPUT_TEMPORARIES_BECOME_LOCALS_AFTER),
            &mut lower_global_vars_to_local,
        );
    }

    const THE_OUTPUT_TEMPORARIES_BECOME_LOCALS_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec2 position (VERT_ATTRIB_GENERIC0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 uvIn (VERT_ATTRIB_GENERIC1.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 uv (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
decl_var  INTERP_MODE_NONE none highp vec2 out@uv-temp
impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
    32     %1 = deref_var &out@uv-temp (shader_temp highp vec2)
    32     %2 = deref_var &uvIn (shader_in highp vec2)
    32x2   %3 = @load_deref (%2) (access=none)
                @store_deref (%1, %3) (wrmask=xy, access=none)
    32     %4 = deref_var &position (shader_in highp vec2)
    32x2   %5 = @load_deref (%4) (access=none)
    32     %6 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32x4   %7 = vec4 %5.x, %5.y, %0 (0x3f800000, 0x3f800000).x, %0 (0x3f800000, 0x3f800000).y
                @store_deref (%6, %7) (wrmask=xyzw, access=none)
    32     %8 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32     %9 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %10 = @load_deref (%8) (access=none)
                @store_deref (%9, %10) (wrmask=xyzw, access=none)
    32    %11 = deref_var &out@uv-temp (shader_temp highp vec2)
    32    %12 = deref_var &uv (shader_out highp vec2)
    32x2  %13 = @load_deref (%11) (access=none)
                @store_deref (%12, %13) (wrmask=xy, access=none)
                // succs: b1
    block b1:
}
";

    const THE_OUTPUT_TEMPORARIES_BECOME_LOCALS_AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec2 position (VERT_ATTRIB_GENERIC0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 uvIn (VERT_ATTRIB_GENERIC1.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 uv (VARYING_SLOT_VAR0.xy, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
    decl_var  INTERP_MODE_NONE none highp vec2 out@uv-temp
    block b0:   // preds:
    32x2   %0 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
    32     %1 = deref_var &out@uv-temp (function_temp highp vec2)
    32     %2 = deref_var &uvIn (shader_in highp vec2)
    32x2   %3 = @load_deref (%2) (access=none)
                @store_deref (%1, %3) (wrmask=xy, access=none)
    32     %4 = deref_var &position (shader_in highp vec2)
    32x2   %5 = @load_deref (%4) (access=none)
    32     %6 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32x4   %7 = vec4 %5.x, %5.y, %0 (0x3f800000, 0x3f800000).x, %0 (0x3f800000, 0x3f800000).y
                @store_deref (%6, %7) (wrmask=xyzw, access=none)
    32     %8 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32     %9 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %10 = @load_deref (%8) (access=none)
                @store_deref (%9, %10) (wrmask=xyzw, access=none)
    32    %11 = deref_var &out@uv-temp (function_temp highp vec2)
    32    %12 = deref_var &uv (shader_out highp vec2)
    32x2  %13 = @load_deref (%11) (access=none)
                @store_deref (%12, %13) (wrmask=xy, access=none)
                // succs: b1
    block b1:
}
";

    /// Each load of an input and store to an output becomes `load_input` or
    /// `store_output` after its offset 0, named after the variable. gm2_fsop_6 (vertex), Mesa's prints around its
    /// `nir_lower_io` in the link.
    #[test]
    fn io_derefs_become_io_intrinsics() {
        check(
            Stage::Vertex,
            IO_DEREFS_BECOME_IO_INTRINSICS_BEFORE,
            Some(IO_DEREFS_BECOME_IO_INTRINSICS_AFTER),
            &mut |sh: &mut Shader| lower_io(sh, TypeSize::Vec4),
        );
    }

    const IO_DEREFS_BECOME_IO_INTRINSICS_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec2 position (VERT_ATTRIB_GENERIC0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 uvIn (VERT_ATTRIB_GENERIC1.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 uv (VARYING_SLOT_VAR0.xy, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
    decl_var  INTERP_MODE_NONE none highp vec2 out@uv-temp
    block b0:   // preds:
    32x2   %0 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
    32     %1 = deref_var &out@uv-temp (function_temp highp vec2)
    32     %2 = deref_var &uvIn (shader_in highp vec2)
    32x2   %3 = @load_deref (%2) (access=none)
                @store_deref (%1, %3) (wrmask=xy, access=none)
    32     %4 = deref_var &position (shader_in highp vec2)
    32x2   %5 = @load_deref (%4) (access=none)
    32     %6 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32x4   %7 = vec4 %5.x, %5.y, %0 (0x3f800000, 0x3f800000).x, %0 (0x3f800000, 0x3f800000).y
                @store_deref (%6, %7) (wrmask=xyzw, access=none)
    32     %8 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32     %9 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %10 = @load_deref (%8) (access=none)
                @store_deref (%9, %10) (wrmask=xyzw, access=none)
    32    %11 = deref_var &out@uv-temp (function_temp highp vec2)
    32    %12 = deref_var &uv (shader_out highp vec2)
    32x2  %13 = @load_deref (%11) (access=none)
                @store_deref (%12, %13) (wrmask=xy, access=none)
                // succs: b1
    block b1:
}
";

    const IO_DEREFS_BECOME_IO_INTRINSICS_AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec2 position (VERT_ATTRIB_GENERIC0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 uvIn (VERT_ATTRIB_GENERIC1.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 uv (VARYING_SLOT_VAR0.xy, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
    decl_var  INTERP_MODE_NONE none highp vec2 out@uv-temp
    block b0:   // preds:
    32x2   %0 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
    32     %1 = deref_var &out@uv-temp (function_temp highp vec2)
    32     %2 = deref_var &uvIn (shader_in highp vec2)
    32     %3 = load_const (0x00000000)
    32x2   %4 = @load_input (%3 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // uvIn
                @store_deref (%1, %4) (wrmask=xy, access=none)
    32     %5 = deref_var &position (shader_in highp vec2)
    32     %6 = load_const (0x00000000)
    32x2   %7 = @load_input (%6 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // position
    32     %8 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32x4   %9 = vec4 %7.x, %7.y, %0 (0x3f800000, 0x3f800000).x, %0 (0x3f800000, 0x3f800000).y
                @store_deref (%8, %9) (wrmask=xyzw, access=none)
    32    %10 = deref_var &out@gl_Position-temp (function_temp highp vec4)
    32    %11 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %12 = @load_deref (%10) (access=none)
    32    %13 = load_const (0x00000000)
                @store_output (%12, %13 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %14 = deref_var &out@uv-temp (function_temp highp vec2)
    32    %15 = deref_var &uv (shader_out highp vec2)
    32x2  %16 = @load_deref (%14) (access=none)
    32    %17 = load_const (0x00000000)
                @store_output (%16, %17 (0x0)) (base=0, range=1, wrmask=xy, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // uv
                // succs: b1
    block b1:
}
";

    /// The bases are the used locations below each one; the counts of
    /// inputs and outputs change too. gm2_fsop_6 (vertex), Mesa's prints around its
    /// `nir_recompute_io_bases` in the link.
    #[test]
    fn bases_follow_the_locations() {
        check(
            Stage::Vertex,
            BASES_FOLLOW_THE_LOCATIONS_BEFORE,
            Some(BASES_FOLLOW_THE_LOCATIONS_AFTER),
            &mut |sh: &mut Shader| recompute_io_bases(sh, mode::SHADER_IN | mode::SHADER_OUT, &mut IoCounts::default()),
        );
    }

    const BASES_FOLLOW_THE_LOCATIONS_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec2 position (VERT_ATTRIB_GENERIC0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 uvIn (VERT_ATTRIB_GENERIC1.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 uv (VARYING_SLOT_VAR0.xy, 0, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
    32     %1 = load_const (0x00000000)
    32x2   %2 = @load_input (%1 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // uvIn
    32     %3 = load_const (0x00000000)
    32x2   %4 = @load_input (%3 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // position
    32x4   %5 = vec4 %4.x, %4.y, %0 (0x3f800000, 0x3f800000).x, %0 (0x3f800000, 0x3f800000).y
    32x4   %6 = mov %5
    32     %7 = load_const (0x00000000)
                @store_output (%6, %7 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32x2   %8 = mov %2
    32     %9 = load_const (0x00000000)
                @store_output (%8, %9 (0x0)) (base=0, range=1, wrmask=xy, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // uv
                // succs: b1
    block b1:
}
";

    const BASES_FOLLOW_THE_LOCATIONS_AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec2 position (VERT_ATTRIB_GENERIC0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 uvIn (VERT_ATTRIB_GENERIC1.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 uv (VARYING_SLOT_VAR0.xy, 0, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
    32     %1 = load_const (0x00000000)
    32x2   %2 = @load_input (%1 (0x0)) (base=1, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // uvIn
    32     %3 = load_const (0x00000000)
    32x2   %4 = @load_input (%3 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // position
    32x4   %5 = vec4 %4.x, %4.y, %0 (0x3f800000, 0x3f800000).x, %0 (0x3f800000, 0x3f800000).y
    32x4   %6 = mov %5
    32     %7 = load_const (0x00000000)
                @store_output (%6, %7 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32x2   %8 = mov %2
    32     %9 = load_const (0x00000000)
                @store_output (%8, %9 (0x0)) (base=1, range=1, wrmask=xy, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // uv
                // succs: b1
    block b1:
}
";

    /// Each output store becomes one per component after its channel. gm2_fsop_6 (vertex), Mesa's prints around its
    /// `nir_lower_io_to_scalar` in the link.
    #[test]
    fn output_stores_become_scalar() {
        check(
            Stage::Vertex,
            OUTPUT_STORES_BECOME_SCALAR_BEFORE,
            Some(OUTPUT_STORES_BECOME_SCALAR_AFTER),
            &mut |sh: &mut Shader| lower_io_to_scalar(sh, mode::SHADER_OUT),
        );
    }

    const OUTPUT_STORES_BECOME_SCALAR_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec2 position (VERT_ATTRIB_GENERIC0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 uvIn (VERT_ATTRIB_GENERIC1.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 uv (VARYING_SLOT_VAR0.xy, 0, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
    32     %1 = load_const (0x00000000)
    32x2   %2 = @load_input (%1 (0x0)) (base=1, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // uvIn
    32     %3 = load_const (0x00000000)
    32x2   %4 = @load_input (%3 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // position
    32x4   %5 = vec4 %4.x, %4.y, %0 (0x3f800000, 0x3f800000).x, %0 (0x3f800000, 0x3f800000).y
    32x4   %6 = mov %5
    32     %7 = load_const (0x00000000)
                @store_output (%6, %7 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32x2   %8 = mov %2
    32     %9 = load_const (0x00000000)
                @store_output (%8, %9 (0x0)) (base=1, range=1, wrmask=xy, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // uv
                // succs: b1
    block b1:
}
";

    const OUTPUT_STORES_BECOME_SCALAR_AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec2 position (VERT_ATTRIB_GENERIC0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 uvIn (VERT_ATTRIB_GENERIC1.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 uv (VARYING_SLOT_VAR0.xy, 0, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
    32     %1 = load_const (0x00000000)
    32x2   %2 = @load_input (%1 (0x0)) (base=1, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // uvIn
    32     %3 = load_const (0x00000000)
    32x2   %4 = @load_input (%3 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // position
    32x4   %5 = vec4 %4.x, %4.y, %0 (0x3f800000, 0x3f800000).x, %0 (0x3f800000, 0x3f800000).y
    32x4   %6 = mov %5
    32     %7 = load_const (0x00000000)
    32     %8 = mov %6.x
                @store_output (%8, %7 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32     %9 = mov %6.y
                @store_output (%9, %7 (0x0)) (base=0, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %10 = mov %6.z
                @store_output (%10, %7 (0x0)) (base=0, range=0, wrmask=x, component=2, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %11 = mov %6.w
                @store_output (%11, %7 (0x0)) (base=0, range=0, wrmask=x, component=3, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32x2  %12 = mov %2
    32    %13 = load_const (0x00000000)
    32    %14 = mov %12.x
                @store_output (%14, %13 (0x0)) (base=1, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // uv
    32    %15 = mov %12.y
                @store_output (%15, %13 (0x0)) (base=1, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // uv
                // succs: b1
    block b1:
}
";

    /// `nir_opt_varyings` (no print of its own: its marks show in the next
    /// print) and `nir_opt_vectorize_io`: the stores are marked
    /// `no_signed_zero` and each slot's are joined into its last store. gm2_fsop_6 (vertex), Mesa's prints around its
    /// `nir_opt_vectorize_io` in the link.
    #[test]
    fn the_link_marks_and_vectorize_joins_the_stores() {
        check(
            Stage::Vertex,
            THE_LINK_MARKS_AND_VECTORIZE_JOINS_THE_STORES_BEFORE,
            Some(THE_LINK_MARKS_AND_VECTORIZE_JOINS_THE_STORES_AFTER),
            &mut |sh: &mut Shader| {
                extern crate std;
                let mut buf = std::vec![0u8; 1 << 20];
                let arena = crate::shaderc::online::arena::Arena::new(&mut buf);
                let mut fs = super::super::parse::shader(&arena, Stage::Fragment, READS_UV);
                super::super::opt_varyings::opt_varyings(sh, &mut fs, &mut |_| Ok(()))?;
                opt_vectorize_io(sh, mode::SHADER_OUT)
            },
        );
    }

    /// A fragment shader at `nir_opt_varyings` that loads both components
    /// of the vertex shader's `uv` (written after cmp_fne's print).
    const READS_UV: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec2 uv (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32x2  %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %2 = @load_interpolated_input (%1, %0 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // uv
    32    %3 = @load_interpolated_input (%1, %0 (0x0)) (base=0, component=1, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // uv
    32x4  %4 = vec4 %2, %3, %2, %3
               @store_output (%4, %0 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
               // succs: b1
    block b1:
}
";

    const THE_LINK_MARKS_AND_VECTORIZE_JOINS_THE_STORES_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec2 position (VERT_ATTRIB_GENERIC0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 uvIn (VERT_ATTRIB_GENERIC1.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 uv (VARYING_SLOT_VAR0.xy, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32x2  %1 = @load_input (%0 (0x0)) (base=1, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // uvIn
    32x2  %2 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // position
    32    %3 = mov %2.x
               @store_output (%3, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %4 = mov %2.y
               @store_output (%4, %0 (0x0)) (base=0, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %5 = load_const (0x3f800000 = 1.000000)
               @store_output (%5 (1.000000), %0 (0x0)) (base=0, range=0, wrmask=x, component=2, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
               @store_output (%5 (1.000000), %0 (0x0)) (base=0, range=0, wrmask=x, component=3, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %6 = mov %1.x
               @store_output (%6, %0 (0x0)) (base=1, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // uv
    32    %7 = mov %1.y
               @store_output (%7, %0 (0x0)) (base=1, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // uv
               // succs: b1
    block b1:
}
";

    const THE_LINK_MARKS_AND_VECTORIZE_JOINS_THE_STORES_AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec2 position (VERT_ATTRIB_GENERIC0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 uvIn (VERT_ATTRIB_GENERIC1.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 uv (VARYING_SLOT_VAR0.xy, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x2   %1 = @load_input (%0 (0x0)) (base=1, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // uvIn
    32x2   %2 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // position
    32     %3 = mov %2.x
    32     %4 = mov %2.y
    32     %5 = load_const (0x3f800000 = 1.000000)
    32x4   %6 = vec4 %3, %4, %5 (0x3f800000), %5 (0x3f800000)
                @store_output (%6, %0 (0x0)) (base=0, range=0, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1 no_signed_zero, xfb())  // gl_Position
    32     %7 = mov %1.x
    32     %8 = mov %1.y
    32x2   %9 = vec2 %7, %8
                @store_output (%9, %0 (0x0)) (base=1, range=0, wrmask=xy, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 no_signed_zero, xfb())  // uv
                // succs: b1
    block b1:
}
";

    /// The IO intrinsics become derefs of new variables and loads and
    /// stores of them. gm2_fsop_6 (vertex), Mesa's prints around its
    /// `nir_unlower_io_to_vars` in the link.
    #[test]
    fn io_intrinsics_become_variables_again() {
        check(
            Stage::Vertex,
            IO_INTRINSICS_BECOME_VARIABLES_AGAIN_BEFORE,
            Some(IO_INTRINSICS_BECOME_VARIABLES_AGAIN_AFTER),
            &mut |sh: &mut Shader| unlower_io_to_vars(sh, &mut IoCounts { num_inputs: 2, num_outputs: 2 }),
        );
    }

    /// A fragment input whose slot holds a mediump and a highp varying is
    /// highp, whichever is loaded first, and mediump when both are. The NIR
    /// is Mesa's ahead of its pass, of `o_c = vec4(v_v, v_w)` with a mediump
    /// `vec2 v_v` and a highp `vec2 v_w`; Mesa 26.2.1 makes a mediump
    /// variable of it (create_vars, nir_unlower_io_to_vars.c:385-386).
    #[test]
    fn an_input_is_mediump_when_every_load_of_its_slot_is() {
        for (before, want) in [(SLOT_MEDIUMP_FIRST, 1), (SLOT_HIGHP_FIRST, 1), (SLOT_MEDIUMP, 2)] {
            let mut buf = std::vec![0u8; 1 << 20];
            let arena = crate::shaderc::online::arena::Arena::new(&mut buf);
            let mut sh = super::super::parse::shader(&arena, Stage::Fragment, before);
            assert_eq!(unlower_io_to_vars(&mut sh, &mut IoCounts { num_inputs: 1, num_outputs: 1 }), Ok(true));
            let inputs: std::vec::Vec<_> =
                (0..sh.num_vars()).map(|v| *sh.var(VarId(v))).filter(|v| v.mode == mode::SHADER_IN).collect();
            assert_eq!(inputs.len(), 1, "one variable of the slot");
            assert_eq!((inputs[0].ty.vec, inputs[0].precision), (4, want), "{before}");
        }
    }

    const SLOT_MEDIUMP_FIRST: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %2 = @load_interpolated_input (%1, %0 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)
    32     %3 = mov %2.x
    32     %4 = mov %2.y
    32x2   %5 = @load_interpolated_input (%1, %0 (0x0)) (base=0, component=2, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32     %6 = mov %5.x
    32     %7 = mov %5.y
    32x4   %8 = vec4 %3, %4, %6, %7
                @store_output (%8, %0 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1, xfb())  // o_c
                // succs: b1
    block b1:
}
";

    const SLOT_HIGHP_FIRST: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %2 = @load_interpolated_input (%1, %0 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32     %3 = mov %2.x
    32     %4 = mov %2.y
    32x2   %5 = @load_interpolated_input (%1, %0 (0x0)) (base=0, component=2, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)
    32     %6 = mov %5.x
    32     %7 = mov %5.y
    32x4   %8 = vec4 %3, %4, %6, %7
                @store_output (%8, %0 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1, xfb())  // o_c
                // succs: b1
    block b1:
}
";

    const SLOT_MEDIUMP: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %2 = @load_interpolated_input (%1, %0 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)
    32     %3 = mov %2.x
    32     %4 = mov %2.y
    32x2   %5 = @load_interpolated_input (%1, %0 (0x0)) (base=0, component=2, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)
    32     %6 = mov %5.x
    32     %7 = mov %5.y
    32x4   %8 = vec4 %3, %4, %6, %7
                @store_output (%8, %0 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1, xfb())  // o_c
                // succs: b1
    block b1:
}
";

    const IO_INTRINSICS_BECOME_VARIABLES_AGAIN_BEFORE: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x2   %1 = @load_input (%0 (0x0)) (base=1, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // uvIn
    32x2   %2 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // position
    32     %3 = mov %2.x
    32     %4 = mov %2.y
    32     %5 = load_const (0x3f800000 = 1.000000)
    32x4   %6 = vec4 %3, %4, %5 (0x3f800000), %5 (0x3f800000)
                @store_output (%6, %0 (0x0)) (base=0, range=0, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1 no_signed_zero, xfb())  // gl_Position
    32     %7 = mov %1.x
    32     %8 = mov %1.y
    32x2   %9 = vec2 %7, %8
                @store_output (%9, %0 (0x0)) (base=1, range=0, wrmask=xy, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 no_signed_zero, xfb())  // uv
                // succs: b1
    block b1:
}
";

    const IO_INTRINSICS_BECOME_VARIABLES_AGAIN_AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 uvIn (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 uv (VARYING_SLOT_VAR0.xy, 1, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = deref_var &uvIn (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32x2   %3 = mov %2.xy
    32     %4 = deref_var &position (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32x2   %6 = mov %5.xy
    32     %7 = mov %6.x
    32     %8 = mov %6.y
    32     %9 = load_const (0x3f800000 = 1.000000)
    32x4  %10 = vec4 %7, %8, %9 (0x3f800000), %9 (0x3f800000)
    32    %11 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%11, %10) (wrmask=xyzw, access=none)
    32    %12 = mov %3.x
    32    %13 = mov %3.y
    32x2  %14 = vec2 %12, %13
    32    %15 = deref_var &uv (shader_out highp vec2)
                @store_deref (%15, %14) (wrmask=xy, access=none)
                // succs: b1
    block b1:
}
";
}
