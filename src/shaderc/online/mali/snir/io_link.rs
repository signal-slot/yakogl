// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014, 2015 Intel Corporation
// SPDX-FileCopyrightText: 2015 Red Hat
// SPDX-FileCopyrightText: 2016 Broadcom
// SPDX-FileCopyrightText: 2017, 2021, 2023, 2024 Advanced Micro Devices, Inc.
// SPDX-FileCopyrightText: 2020 Google, Inc.
// Derived from Mesa 26.2.1 src/compiler/nir/nir_lower_io.c,
// nir_lower_global_vars_to_local.c, nir_lower_uniforms_to_ubo.c,
// nir_recompute_io_bases.c, nir_lower_io_to_scalar.c,
// nir_opt_vectorize_io.c, nir_unlower_io_to_vars.c, nir_opt_varyings.c,
// nir_linking_helpers.c and src/mesa/state_tracker/st_glsl_to_nir.cpp
// (MIT; holders from those files' headers). The upstream part stays under
// its licence (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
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
//! `nir_opt_varyings` itself (6,283 lines) is not ported: [`opt_varyings`]
//! applies what it does to a vertex shader whose link moves nothing (the
//! caller's [`VaryingLink`] facts), and refuses every other case.

use super::super::MaliError;
use super::io_offset;
use super::link_varyings::Place;
use super::nir_builder::{channels, src_as_const, vec};
use super::{
    fp, metadata, mode, AluSrc, AluType, BaseType, Builder, Cursor, DefId, Deref, DerefType, InstrId, IoSemantics, Ix,
    Kind, NirIndex, NirIntrinsic, NirOp, PassError, Shader, Stage, Type, Var, VarId,
};

type R<T> = Result<T, PassError>;

/// `NIR_ALIGN_MUL_MAX` (nir.h).
const NIR_ALIGN_MUL_MAX: i32 = 0x4000_0000;

/// `VARYING_SLOT_VAR0` (shader_enums.h).
pub const VARYING_SLOT_VAR0: u8 = 32;
/// `VARYING_SLOT_POS`, `VARYING_SLOT_PSIZ`.
const VARYING_SLOT_POS: u8 = 0;
const VARYING_SLOT_PSIZ: u8 = 12;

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
        BaseType::Float16 => (ty.vec as u32).div_ceil(2) * ty.cols as u32,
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

/// `nir_fixup_deref_modes` for the variable derefs.
fn fixup_deref_modes(sh: &mut Shader) {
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
    /* insert_sorted keeps the list order among equal keys: a stable sort */
    order.sort_by_key(|&v| key(sh, v));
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
/// boolean value (:494-560, :657-700).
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
            let new = if b.sh.stage == Stage::Fragment && dr.modes == mode::SHADER_IN {
                /* the offset is built first (get_io_offset, :891), then
                 * in emit_load (:351-395) nir_load_barycentric(..,
                 * get_interp_mode): NONE is SMOOTH; simplify_offset_src
                 * after it (:474) */
                let bary = b.intrinsic(
                    NirIntrinsic::LoadBarycentricPixel,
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

/// `INTERP_MODE_SMOOTH` (shader_enums.h).
const INTERP_MODE_SMOOTH: i32 = 1;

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
/// A sampler uniform takes no dword: its `driver_location` is its first
/// sampler unit (`glsl_count_attribute_slots`: one per element), and no
/// `load_deref` reads it (its derefs are a texture instruction's, which
/// `gl_nir_lower_samplers` lowers).
///
/// Refused: a read known to be out of bounds (`nir_lower_io` makes it a
/// zero), a read of a vector component through a deref.
pub fn lower_uniforms(sh: &mut Shader) -> R<(bool, bool)> {
    const PASS: &str = "nir_lower_io";
    let n = sh.num_vars();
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
        sh.var_mut(v).driver_location = dword;
        dword += type_size_dwords(var.ty);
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
        if bits != 32 {
            return refuse(PASS, "a uniform load of other than 32 bits");
        }
        let base = var.driver_location as i32;
        let range = type_size_dwords(var.ty) as i32;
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
        sh.def_rewrite_uses(d, load);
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
/// `load_interpolated_input` (`lower_load_input_to_scalar`, :43-79): one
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
            NirIntrinsic::LoadInterpolatedInput if modes & mode::SHADER_IN != 0 => {
                let d = sh.instr(i).def;
                let bits = sh.def(d).bits;
                if bits != 32 {
                    return refuse(PASS, "an input load of other than 32 bits");
                }
                let bary = sh.src_def(sh.instr_src(i, 0));
                let offset = sh.src_def(sh.instr_src(i, 1));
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
                        NirIntrinsic::LoadInterpolatedInput,
                        1,
                        bits,
                        &[bary, offset],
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
            NirIntrinsic::LoadInput if modes & mode::SHADER_IN != 0 => {
                refuse(PASS, "a vector load_input in a scalarised mode")
            }
            _ => Ok(false),
        }
    })
}

// ---- nir_opt_vectorize_io ----

/// `nir_index_instrs`: every instruction numbered in program order.
fn index_instrs(sh: &mut Shader) {
    let mut n = 0;
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            sh.instr_mut(i).index = n;
            n += 1;
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }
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
    index_instrs(sh);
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
        progress |= vectorize_batch(sh, &mut batch[..n])?;
        blk = next_block;
    }
    sh.progress(progress, metadata::BLOCK_INDEX | metadata::DOMINANCE);
    Ok(progress)
}

/// `vectorize_batch` (:422-487).
fn vectorize_batch(sh: &mut Shader, io: &mut [InstrId]) -> R<bool> {
    if io.len() <= 1 {
        return Ok(false);
    }
    io.sort_by(|&a, &b| not_vectorizable(sh, a, b).then(sh.instr(a).index.cmp(&sh.instr(b).index)));
    let mut chan = [InstrId::NONE; 4];
    let mut mask = 0u32;
    let mut prev = InstrId::NONE;
    let mut progress = false;
    for &i in io.iter() {
        if !prev.is_none() && not_vectorizable(sh, prev, i) != core::cmp::Ordering::Equal {
            if mask.count_ones() > 1 {
                progress |= vectorize_slot(sh, &chan, mask)?;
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
        progress |= vectorize_slot(sh, &chan, mask)?;
    }
    Ok(progress)
}

/// `vectorize_slot` (:376-420), the `vectorize_the_rest` step (32-bit
/// channels, no holes allowed).
fn vectorize_slot(sh: &mut Shader, chan: &[InstrId; 4], mut mask: u32) -> R<bool> {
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
            vectorize_load(sh, chan, start as usize, count as usize)?;
        } else {
            vectorize_store(sh, chan, start as usize, count as usize)?;
        }
        progress = true;
    }
    Ok(progress)
}

/// `vectorize_store` (:215-374): the last store of the range takes the
/// whole range, its value a `vec` of the stored channels made before it.
fn vectorize_store(sh: &mut Shader, chan: &[InstrId; 4], start: usize, count: usize) -> R<()> {
    let range = start..start + count;
    let last = range.clone().map(|k| chan[k]).max_by_key(|&i| sh.instr(i).index).unwrap();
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
fn vectorize_load(sh: &mut Shader, chan: &[InstrId; 4], start: usize, count: usize) -> R<()> {
    let range = start..start + count;
    let first = range.clone().map(|k| chan[k]).min_by_key(|&i| sh.instr(i).index).unwrap();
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
/// `store_deref` (`unlower_io_to_vars`, :536-682). Refused: compact,
/// indirect or arrayed IO, and an access that does not start at
/// component 0.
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
    let mut any = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            let Some(m) = io_mode(sh, i) else { continue };
            any = true;
            let sem = sh.io_semantics(i).unwrap_or_default();
            if let Some(off) = src_as_const(
                sh,
                sh.instr_src(
                    i,
                    if m == mode::SHADER_OUT || intrinsic_op(sh, i) == Some(NirIntrinsic::LoadInterpolatedInput) {
                        1
                    } else {
                        0
                    },
                ),
            ) {
                if off != 0 {
                    return refuse(PASS, "an IO access at a slot offset");
                }
            } else {
                return refuse(PASS, "an indirect IO access");
            }
            if sem.num_slots != 1 {
                return refuse(PASS, "IO of more than one slot");
            }
            let comp = idx(sh, i, NirIndex::Component) as u32;
            let mask = if m == mode::SHADER_OUT {
                idx(sh, i, NirIndex::WriteMask) as u32
            } else {
                sh.def_components_read(sh.instr(i).def)
            } << comp;
            let k = sem.location as usize + if m == mode::SHADER_OUT { 128 } else { 0 };
            masks[k] |= mask as u8;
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
                    let comps = if sh.stage == Stage::Vertex && m == mode::SHADER_IN {
                        4
                    } else {
                        8 - masks[k].leading_zeros() as u8
                    };
                    let v = sh.var_create(Var {
                        mode: m,
                        ty: Type::vec(base, comps),
                        precision: if sem.medium_precision { 2 } else { 1 },
                        location: sem.location as i32,
                        location_frac: 0,
                        driver_location: idx(sh, i, NirIndex::Base) as u32,
                        name: var_name,
                    })?;
                    vars[k] = v;
                }
            }
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }

    /* unlower_io_to_vars (:536-682) */
    super::nir_builder::intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Some(m) = io_mode(sh, i) else { return Ok(false) };
        let sem = sh.io_semantics(i).unwrap_or_default();
        let var = vars[sem.location as usize + if m == mode::SHADER_OUT { 128 } else { 0 }];
        let comp = idx(sh, i, NirIndex::Component) as u32;
        let var_comps = sh.var(var).ty.vec;
        let mut b = Builder::at(sh, Cursor::AfterInstr(i));
        let deref = b.deref_var(var)?;
        if m == mode::SHADER_OUT {
            let value = b.sh.src_def(b.sh.instr_src(i, 0));
            /* nir_shift_channels(value, component, num_components) */
            if comp != 0 || b.sh.def(value).comps != var_comps {
                return refuse(PASS, "an output store into part of its variable");
            }
            let mask = idx(b.sh, i, NirIndex::WriteMask) << comp;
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
    /* the IO variables' slots (:744-752): one each here */
    counts.num_inputs = 0;
    counts.num_outputs = 0;
    for v in (0..sh.num_vars()).map(VarId) {
        match sh.var(v).mode {
            mode::SHADER_IN => counts.num_inputs += 1,
            mode::SHADER_OUT => counts.num_outputs += 1,
            _ => {}
        }
    }
    Ok(true)
}

// ---- nir_opt_varyings, the class's case ----

/// What the program's link does to the vertex shader's varyings, from the
/// fragment shader (the facts the old path takes, `tests/mali_ref`
/// `compile_pair`).
#[derive(Clone, Copy, Debug, Default)]
pub struct VaryingLink<'l> {
    /// For each varying location the fragment shader reads after its own
    /// link optimisations, the components it reads: (location
    /// `VARYING_SLOT_*`, mask), at the final places (both stages have the
    /// same: [`super::link_varyings::Placement::matches`] pairs them;
    /// `pipeline::fragment_reads`). `None`: not known, and every varying
    /// is refused.
    pub reads: Option<&'l [(u8, u8)]>,
    /// The precision of each fragment shader input, by varying location
    /// at the temporary places (`GLSL_PRECISION_*`: 1 highp, 2 mediump, 3
    /// lowp), for `nir_link_varying_precision`. `None`: not known, and
    /// every varying is refused. ES 2 has no `flat`: every input is
    /// interpolated.
    pub fs_precision: Option<&'l [(u8, u8)]>,
    /// Each varying's temporary and final place
    /// ([`super::link_varyings::Placement::places`]), for
    /// [`super::link_varyings::assign_final_varying_locations`]. `None`: not
    /// known, and every varying is refused.
    pub places: Option<&'l [Place]>,
    /// Expressions of the fragment shader the link moves into the vertex
    /// shader (`backward_inter_shader_code_motion`).
    pub moved: usize,
    /// The vertex shader stores a lane the link makes a constant of in the
    /// fragment shader (`propagate_uniform_expressions`).
    pub vs_constants: bool,
    /// The fragment shader's references of its uniform arrays at
    /// `gl_nir_link_uniforms` ([`super::link_uniforms::add_var_use_shader`],
    /// `pipeline::fragment_uniforms`), for `update_array_sizes`. `None`:
    /// not known, and an array the vertex shader does not reference up to
    /// its last element is refused.
    pub uniforms: Option<&'l [(&'l str, u32)]>,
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
        let p = var.precision;
        let min = if p == 0 {
            c
        } else if c == 0 {
            p
        } else {
            p.max(c)
        };
        sh.var_mut(v).precision = min;
    }
    Some(())
}

const VARYINGS: &str = "nir_opt_varyings";

/// Whether `d` is the same in every vertex: no input, as the vertex
/// divergence analysis (`nir_custom_divergence_analysis`,
/// nir_divergence_analysis.c) finds it for the instructions here.
fn convergent(sh: &Shader, d: DefId, depth: u32) -> R<bool> {
    if depth > 256 {
        return refuse(VARYINGS, "an expression deeper than 256 instructions");
    }
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } | Kind::Undef => Ok(true),
        Kind::Alu { .. } => {
            for s in sh.instr_srcs(i) {
                if !convergent(sh, sh.src_def(s), depth + 1)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        Kind::Intrinsic { op: NirIntrinsic::LoadInput, .. } => Ok(false),
        Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {
            let dr = deref_of(sh, sh.src_def(sh.instr_src(i, 0)));
            match dr {
                Some(dr) if dr.modes == mode::UNIFORM => Ok(true),
                _ => refuse(VARYINGS, "a load_deref other than of a uniform"),
            }
        }
        _ => refuse(VARYINGS, "an instruction the divergence model does not know"),
    }
}

/// `nir_opt_varyings(vs, fs)` (nir_opt_varyings.c:6003-6136) on the vertex
/// shader, for the link this class has: the fragment shader reads every
/// varying interpolated at highp, and the link moves nothing. With the
/// outputs scalar (`nir_lower_io_to_scalar`, nir_opt_varyings_bulk:
/// 6211-6212), what it does to the vertex shader is:
///
/// - `remove_dead_varyings` (in `init_linkage`): a varying component the
///   fragment shader does not read loses its store;
/// - `link_no_signed_zero` (:4814-4836): every output store is marked
///   `no_signed_zero` (an interpolated input sets no signed-zero bit, and
///   no output here is a sign-aware sysval or transform feedback);
/// - `compact_varyings` (:5491-5783, `fs_assign_slots` :5092-5241): the
///   varying components, in the order of their scalar slots, are packed
///   from VAR0.x on, the class's one group (interpolated, 32-bit).
///
/// Returns whether the vertex shader changed (`nir_progress_producer`).
/// Refused by name, the other parts: a varying whose value is the same in
/// every vertex (`propagate_uniform_expressions`, the flat promotion of
/// `tidy_up_convergent_varyings`), two varying stores of the same value
/// (`deduplicate_outputs`), code the link moves
/// (`backward_inter_shader_code_motion`), a constant the link gives the
/// fragment shader, an unknown fragment shader, an output other than
/// the position, the point size and the generic varyings.
pub fn opt_varyings(sh: &mut Shader, link: &VaryingLink) -> R<bool> {
    if sh.stage != Stage::Vertex {
        return refuse(VARYINGS, "nir_opt_varyings on the fragment shader");
    }
    if link.moved != 0 {
        return refuse(VARYINGS, "the link moves a fragment shader expression into the vertex shader");
    }
    if link.vs_constants {
        return refuse(VARYINGS, "the link gives the fragment shader a vertex constant");
    }
    /* the output stores, one per component after nir_lower_io_to_scalar */
    let mut stores = [InstrId::NONE; 128];
    let mut n = 0;
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            match intrinsic_op(sh, i) {
                Some(NirIntrinsic::StoreOutput) => {
                    if ncomps(sh, i) != 1 {
                        return refuse(VARYINGS, "a vector output store");
                    }
                    if n == stores.len() {
                        return refuse(VARYINGS, "more than 128 output stores");
                    }
                    stores[n] = i;
                    n += 1;
                }
                Some(NirIntrinsic::LoadInput) | Some(NirIntrinsic::LoadDeref) | Some(NirIntrinsic::StoreDeref) => {}
                Some(op) => return refuse(VARYINGS, op.name()),
                None => {}
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    let stores = &stores[..n];
    let mut progress = false;
    let generic = |sh: &Shader, i: InstrId| sh.io_semantics(i).unwrap_or_default().location >= VARYING_SLOT_VAR0;
    for &i in stores {
        let loc = sh.io_semantics(i).unwrap_or_default().location;
        /* the position and the point size: can_remove_varying gives
         * options_disable_all with a fragment shader consumer
         * (nir_opt_varyings.c:1324-1327), so no subpass but
         * link_no_signed_zero touches them (is_sz_sysval is false for
         * both, :1148-1160) */
        if loc != VARYING_SLOT_POS && loc != VARYING_SLOT_PSIZ && loc < VARYING_SLOT_VAR0 {
            return refuse(VARYINGS, "an output other than a position, a point size or a varying");
        }
    }
    let has_varying = stores.iter().any(|&i| generic(sh, i));
    let reads = match link.reads {
        Some(r) => r,
        None if has_varying => return refuse(VARYINGS, "the fragment shader's reads are not known"),
        None => &[],
    };
    /* the dead components (remove_dead_varyings) */
    let mut live = [InstrId::NONE; 128];
    let mut nlive = 0;
    for &i in stores {
        if generic(sh, i) {
            let sem = sh.io_semantics(i).unwrap_or_default();
            let c = idx(sh, i, NirIndex::Component);
            let read = reads.iter().any(|&(l, m)| l == sem.location && m & (1 << c) != 0);
            if !read {
                sh.instr_remove(i);
                progress = true;
                continue;
            }
            /* a value the same in every vertex is promoted or moved */
            if convergent(sh, sh.src_def(sh.instr_src(i, 0)), 0)? {
                return refuse(VARYINGS, "a varying that is the same in every vertex");
            }
        }
        live[nlive] = i;
        nlive += 1;
    }
    let live = &live[..nlive];
    for (k, &i) in live.iter().enumerate() {
        if !generic(sh, i) {
            continue;
        }
        let v = sh.src_def(sh.instr_src(i, 0));
        if live[k + 1..].iter().any(|&j| generic(sh, j) && sh.src_def(sh.instr_src(j, 0)) == v) {
            return refuse(VARYINGS, "two varyings store the same value (deduplicate_outputs)");
        }
    }
    /* link_no_signed_zero */
    for &i in live {
        let mut sem = sh.io_semantics(i).unwrap_or_default();
        if !sem.no_signed_zero {
            sem.no_signed_zero = true;
            sh.set_io_semantics(i, sem);
            progress = true;
        }
    }
    /* compact_varyings: the live generic components by scalar slot */
    let mut slots = [(0u16, InstrId::NONE); 128];
    let mut ns = 0;
    for &i in live {
        if generic(sh, i) {
            let sem = sh.io_semantics(i).unwrap_or_default();
            slots[ns] = (sem.location as u16 * 4 + idx(sh, i, NirIndex::Component) as u16, i);
            ns += 1;
        }
    }
    let slots = &mut slots[..ns];
    slots.sort_by_key(|s| s.0);
    if slots.windows(2).any(|w| w[0].0 == w[1].0) {
        return refuse(VARYINGS, "two stores to one varying component");
    }
    for (k, &(_, i)) in slots.iter().enumerate() {
        let (loc, c) = (VARYING_SLOT_VAR0 + (k / 4) as u8, (k % 4) as i32);
        let mut sem = sh.io_semantics(i).unwrap_or_default();
        /* relocate_slot sets the new slot on every store */
        if sem.location != loc || idx(sh, i, NirIndex::Component) != c {
            sem.location = loc;
            sh.set_io_semantics(i, sem);
            sh.set_index(i, NirIndex::Component, c);
            progress = true;
        }
    }
    sh.progress(progress, metadata::CONTROL_FLOW);
    Ok(progress)
}

/// `update_movable_flags` (nir_opt_varyings.c:3806-3990) of the value
/// `d` of a fragment shader, as far as it decides: `None` when it cannot
/// move into the vertex shader (`FLAG_UNMOVABLE`), else whether it is
/// convergent (`FLAG_INTERP_CONVERGENT`) or interpolated. A constant, an
/// undef and a uniform load are convergent, an interpolated input load is
/// interpolated (every input here interpolates alike, so no two sources
/// conflict), and a scalar ALU instruction is movable when each source is
/// and `can_move_alu_across_interp` (:3734-3787) allows it across an
/// interpolated source: not exact, no Inf or NaN kept, `fadd`, `fsub`,
/// `fneg`, `mov`, a product (`fmul`, `ffma`, ...) with a convergent
/// factor, `fdiv` by a convergent value, `flrp` and `bcsel` by their
/// rules. A vector ALU instruction and any other intrinsic do not move.
fn fs_movable(sh: &Shader, d: DefId, depth: u32) -> R<Option<bool>> {
    if depth > 256 {
        return refuse(VARYINGS, "an expression deeper than 256 instructions");
    }
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } | Kind::Undef => Ok(Some(true)),
        Kind::Intrinsic { op: NirIntrinsic::LoadInterpolatedInput, .. } => Ok(Some(false)),
        Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {
            let uniform = deref_of(sh, sh.src_def(sh.instr_src(i, 0))).is_some_and(|dr| dr.modes == mode::UNIFORM);
            Ok(uniform.then_some(true))
        }
        Kind::Alu { op, fp_math_ctrl, .. } => {
            if sh.def(d).comps > 1 {
                return Ok(None);
            }
            let n = op.info().num_inputs as u32;
            let mut conv = [true; 4];
            for k in 0..n {
                match fs_movable(sh, sh.src_def(sh.instr_src(i, k)), depth + 1)? {
                    None => return Ok(None),
                    Some(c) => conv[k as usize] = c,
                }
            }
            if conv[..n as usize].iter().all(|c| *c) {
                return Ok(Some(true));
            }
            if fp_math_ctrl & (fp::EXACT | fp::PRESERVE_INF | fp::PRESERVE_NAN) != 0 {
                return Ok(None);
            }
            let across = match op {
                NirOp::Fadd | NirOp::Fsub | NirOp::Fneg | NirOp::Mov => true,
                NirOp::Fmul
                | NirOp::Fmulz
                | NirOp::Ffma
                | NirOp::FfmaWeak
                | NirOp::Ffmaz
                | NirOp::Fmad
                | NirOp::Fmadz => conv[0] || conv[1],
                NirOp::Fdiv => conv[1],
                NirOp::Flrp => (conv[0] && conv[1]) || conv[2],
                NirOp::Bcsel => conv[0],
                _ => false,
            };
            Ok(across.then_some(false))
        }
        _ => Ok(None),
    }
}

/// Whether the link's `backward_inter_shader_code_motion`
/// (nir_opt_varyings.c:4497-4800) may move an instruction of the fragment
/// shader `sh` (its IO lowered and scalar, at `nir_opt_varyings`) into the
/// vertex shader: an interpolated input load has a use that is movable
/// ([`fs_movable`]). The pass walks each load's use post-dominators while
/// they are movable (:4711-4727); every post-dominator depends on the
/// load through one of its uses, and an instruction with an unmovable
/// source is unmovable, so with no movable use none moves. The rest of the
/// choice (the farthest such post-dominator, `try_move_postdominator`,
/// :4090-4495, which moves it only when it does not cost a varying more)
/// is not ported, so `true` means "may": the caller refuses.
pub fn may_move_backward(sh: &Shader) -> R<bool> {
    if sh.stage != Stage::Fragment {
        return Ok(false);
    }
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            if intrinsic_op(sh, i) != Some(NirIntrinsic::LoadInterpolatedInput) {
                continue;
            }
            for s in sh.foreach_use(sh.instr(i).def) {
                let super::Parent::Instr(u) = sh.src_parent(s) else { continue };
                if !matches!(sh.instr(u).kind, Kind::Alu { .. }) {
                    continue;
                }
                if fs_movable(sh, sh.instr(u).def, 0)?.is_some() {
                    return Ok(true);
                }
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(false)
}

// ---- the fragment shader's side of the link ----

/// What the link knows of the vertex shader, for the fragment shader's
/// side of `nir_link_varying_precision` and `nir_opt_varyings`.
#[derive(Clone, Copy, Debug, Default)]
pub struct FragmentLink<'l> {
    /// The varying components the vertex shader stores at
    /// `nir_opt_varyings`: (location `VARYING_SLOT_*`, mask), at the final
    /// places. `None`: not known, and a fragment shader that reads a
    /// varying is refused.
    pub writes: Option<&'l [(u8, u8)]>,
    /// The precision of each vertex output with a location, at the
    /// temporary places: (location, first component, `GLSL_PRECISION_*`).
    /// `None`: not known, and a fragment shader with a varying input is
    /// refused.
    pub vs_precision: Option<&'l [(u8, u8, u8)]>,
    /// Each varying's temporary and final place ([`VaryingLink::places`]).
    pub places: Option<&'l [Place]>,
    /// Expressions of the fragment shader the link moves into the vertex
    /// shader, as the vertex shader's analysis finds them
    /// ([`VaryingLink::moved`]).
    pub moved: usize,
    /// The link gives the fragment shader a constant the vertex shader
    /// stores ([`VaryingLink::vs_constants`]).
    pub vs_constants: bool,
    /// The vertex shader's references of its uniform arrays
    /// (`pipeline::VertexLink::uniforms`), as [`VaryingLink::uniforms`].
    pub uniforms: Option<&'l [(&'l str, u32)]>,
}

/// `nir_link_varying_precision(vs, fs)` (nir_linking_helpers.c:1284-1332)
/// on the fragment shader: each input with a vertex output at the same
/// location and component (`find_consumer_variable`) takes the lower of
/// the two precisions (`nir_link_precision` with `fs`: the larger value;
/// none gives way), as the output does. Returns `None` when the vertex
/// shader's precisions are not known and an input has a varying location.
pub fn link_varying_precision_fs(sh: &mut Shader, link: &FragmentLink) -> Option<()> {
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
        let c = var.precision;
        let min = if p == 0 {
            c
        } else if c == 0 {
            p
        } else {
            p.max(c)
        };
        sh.var_mut(v).precision = min;
    }
    Some(())
}

/// `nir_opt_varyings(vs, fs)` (nir_opt_varyings.c:6003-6136) on the
/// fragment shader, for the case [`opt_varyings`] takes on the vertex
/// shader: every input component the fragment shader loads is stored by
/// the vertex shader, which the link does not change, and no expression
/// moves. With the inputs scalar (`nir_lower_io_to_scalar`), what it does
/// to the fragment shader is `compact_varyings` (:5491-5783,
/// `fs_assign_slots` :5092-5241, `relocate_slot` :4847-5000): the
/// components it loads, in the order of their scalar slots, are packed
/// from VAR0.x on (the vertex shader's stores move to the same places),
/// which reports no progress for an interpolated input.
///
/// Returns whether the fragment shader changed (`nir_progress_consumer`).
/// Refused by name: an expression the link may move
/// (`backward_inter_shader_code_motion`, [`may_move_backward`]), a
/// constant the link gives (`propagate_uniform_expressions`), an input
/// the vertex shader does not store (`remove_dead_varyings` makes it an
/// undef), a flat or built-in input, unknown vertex stores.
pub fn opt_varyings_fs(sh: &mut Shader, link: &FragmentLink) -> R<bool> {
    if sh.stage != Stage::Fragment {
        return refuse(VARYINGS, "the fragment side on a vertex shader");
    }
    if link.moved != 0 || may_move_backward(sh)? {
        return refuse(VARYINGS, "the link moves a fragment shader expression into the vertex shader");
    }
    if link.vs_constants {
        return refuse(VARYINGS, "the link gives the fragment shader a vertex constant");
    }
    /* the input loads, one per component after nir_lower_io_to_scalar */
    let mut loads = [InstrId::NONE; 128];
    let mut n = 0;
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            match intrinsic_op(sh, i) {
                Some(NirIntrinsic::LoadInterpolatedInput) => {
                    if ncomps(sh, i) != 1 {
                        return refuse(VARYINGS, "a vector input load");
                    }
                    if n == loads.len() {
                        return refuse(VARYINGS, "more than 128 input loads");
                    }
                    loads[n] = i;
                    n += 1;
                }
                Some(NirIntrinsic::LoadInput) => return refuse(VARYINGS, "a flat input (load_input)"),
                Some(
                    NirIntrinsic::StoreOutput
                    | NirIntrinsic::LoadBarycentricPixel
                    | NirIntrinsic::LoadDeref
                    | NirIntrinsic::StoreDeref,
                ) => {}
                Some(op) => return refuse(VARYINGS, op.name()),
                None => {}
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    let loads = &loads[..n];
    let mut slots = [(0u16, InstrId::NONE); 128];
    for (k, &i) in loads.iter().enumerate() {
        let sem = sh.io_semantics(i).unwrap_or_default();
        if sem.location < VARYING_SLOT_VAR0 {
            return refuse(VARYINGS, "an input other than a varying");
        }
        let c = idx(sh, i, NirIndex::Component);
        let Some(writes) = link.writes else {
            return refuse(VARYINGS, "the vertex shader's stores are not known");
        };
        if !writes.iter().any(|&(l, m)| l == sem.location && m & (1 << c) != 0) {
            return refuse(VARYINGS, "an input the vertex shader does not store (an undef)");
        }
        slots[k] = (sem.location as u16 * 4 + c as u16, i);
    }
    /* compact_varyings: the scalar slots in order, each to the next place */
    let slots = &mut slots[..n];
    slots.sort_by_key(|s| s.0);
    let mut place = 0usize;
    for k in 0..slots.len() {
        if k > 0 && slots[k].0 != slots[k - 1].0 {
            place += 1;
        }
        let i = slots[k].1;
        let (loc, c) = (VARYING_SLOT_VAR0 + (place / 4) as u8, (place % 4) as i32);
        let mut sem = sh.io_semantics(i).unwrap_or_default();
        sem.location = loc;
        sem.num_slots = 1;
        sh.set_io_semantics(i, sem);
        sh.set_index(i, NirIndex::Component, c);
    }
    Ok(false)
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

    fn may_move(text: &'static str) -> bool {
        extern crate std;
        let mut buf = std::vec![0u8; 1 << 20];
        let arena = crate::shaderc::online::arena::Arena::new(&mut buf);
        let sh = super::super::parse::shader(&arena, Stage::Fragment, text);
        may_move_backward(&sh).unwrap()
    }

    /// deqp_fclane_op_pair_x's fragment shader at `nir_opt_varyings` (its
    /// print after the `nir_opt_cse` of the gl_nir_opts that follows
    /// `nir_lower_io_to_scalar`): the product of the load by a constant
    /// can move into the vertex shader, and Mesa moves it (the next print,
    /// after `nir_opt_dce`, has `fexp2` of a load at component x).
    #[test]
    fn a_product_by_a_constant_may_move() {
        assert!(may_move(
            r"decl_var shader_in INTERP_MODE_NONE none highp vec4 v_in0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    32     %1 = load_const (0x00000000)
    32x2   %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %3 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=2, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v_in0
    32     %4 = load_const (0x3fb8aa3b = 1.442695)
    32     %5 = fmul %3, %4 (1.442695)
    32     %6 = fexp2 %5
    16x4   %7 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    16     %8 = f2fmp %6
    16x4   %9 = vec4 %8, %7 (0x0, 0x0, 0x0, 0x3c00).y, %7 (0x0, 0x0, 0x0, 0x3c00).z, %7 (0x0, 0x0, 0x0, 0x3c00).w
    16x4  %10 = fmul %9, %0 (0.500000).xxxx
    32x4  %11 = f2f32 %10
                @store_output (%11, %1 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
"
        ));
    }

    /// cmp_fne's fragment shader at `nir_opt_varyings`: the loads' one use
    /// is a comparison that preserves Inf and NaN, which cannot move, and
    /// Mesa moves nothing (no print follows until `nir_opt_vectorize_io`).
    #[test]
    fn a_comparison_does_not_move() {
        assert!(!may_move(
            r"decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x3  %0 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32    %1 = load_const (0x00000000)
    32x2  %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %3 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    32    %4 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=1, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    1     %5 = fneu %3, %4 // preserve:inf,nan
    32    %6 = b2f32 %5
    32x4  %7 = vec4 %6, %0 (0x0, 0x0, 0x3f800000).x, %0 (0x0, 0x0, 0x3f800000).y, %0 (0x0, 0x0, 0x3f800000).z
               @store_output (%7, %1 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
               // succs: b1
    block b1:
}
"
        ));
    }

    /// s4_ffma's fragment shader (`v.x * v.y + v.z`) at `nir_opt_varyings`,
    /// written after cmp_fne's print: the `fadd` may cross an
    /// interpolation, but its other source, the product of two loads, may
    /// not, so neither moves. Mesa moves nothing: the pair's vertex
    /// variants at selection are Mesa's with no expression moved.
    #[test]
    fn a_sum_of_an_unmovable_product_does_not_move() {
        assert!(!may_move(
            r"decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x3  %0 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32    %1 = load_const (0x00000000)
    32x2  %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %3 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    32    %4 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=1, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    32    %5 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=2, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // v
    32    %6 = fmul %3, %4
    32    %7 = fadd %6, %5
    32x4  %8 = vec4 %7, %0 (0x0, 0x0, 0x3f800000).x, %0 (0x0, 0x0, 0x3f800000).y, %0 (0x0, 0x0, 0x3f800000).z
               @store_output (%8, %1 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
               // succs: b1
    block b1:
}
"
        ));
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
                let link = VaryingLink {
                    reads: Some(&[(32, 3)]),
                    fs_precision: Some(&[(32, 1)]),
                    places: None,
                    moved: 0,
                    vs_constants: false,
                    uniforms: None,
                };
                opt_varyings(sh, &link)?;
                opt_vectorize_io(sh, mode::SHADER_OUT)
            },
        );
    }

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
