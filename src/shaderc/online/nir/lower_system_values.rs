// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014, 2018 Intel Corporation
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// SPDX-FileCopyrightText: 2021 Google
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_system_values.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c (nir_intrinsic_from_system_value,
//    nir_function_impl_lower_instructions)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.c (nir_build_frag_coord,
//    nir_load_system_value)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_deref.c (nir_remove_dead_derefs)
// Upstream-Copyright: Copyright (C) 2014 Intel Corporation (nir_lower_system_values.c, nir.c)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom and Copyright (C) 2021 Google
//    (nir_builder.c)
// Upstream-Copyright: Copyright (C) 2018 Intel Corporation (nir_deref.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_system_values`: a `load_deref` of a system value variable
//! (`gl_VertexID`, `gl_InstanceID`, `gl_FragCoord`, `gl_FrontFacing`, ...)
//! becomes the intrinsic that loads it (`load_vertex_id`, ...), and the
//! system value variables go.
//!
//! The GLSL link runs it once per stage in `st_link_glsl_to_nir`
//! (st_glsl_to_nir.cpp:559), after `st_nir_lower_wpos_ytransform`; until
//! then the passes see the `load_deref`s ([`intrinsic_from_system_value`]
//! answers `nir_intrinsic_can_reorder` for them). On panfrost the options
//! the pass reads (bifrost_compile.h:80-161) are all off but
//! `lower_device_index_to_zero`: `vertex_id_zero_based`,
//! `lower_base_vertex`, `lower_helper_invocation`,
//! `lower_layer_fs_input_to_sysval`, `instance_id_includes_base_index` and
//! `frag_coord_form` are not set.
//!
//! The walk is `nir_shader_lower_instructions` (nir.c:2309-2380): the
//! replacement goes after the `load_deref`, its uses move to it in their
//! order, the `load_deref` goes with the deref it leaves unused
//! ([`Shader::instr_free_and_dce`]), and the walk goes on with the new
//! instruction (which lowers to nothing).
//!
//! Of the intrinsics the switch names (:68-346) the generated table holds
//! `load_vertex_id` (left as it is: `vertex_id_zero_based` is off),
//! `load_input` (left: `lower_layer_fs_input_to_sysval` is off) and
//! `load_deref`. gl_PointCoord's `load_point_coord` and gl_FrontFacing's
//! `load_front_face` are the default case, `nir_load_system_value`.
//! Refused by name, before the shader changes: a system
//! value whose load intrinsic is not in the table (the special cases of
//! the switch, :197-309, are all such values but `gl_FragCoord`), an
//! array element of a system value, a matrix or array system value.

use super::nir_builder::trim_vector;
use super::{metadata, mode, Builder, Cursor, DerefType, InstrId, Kind, NirIntrinsic, PassError, Shader, VarId};

const PASS: &str = "nir_lower_system_values";

/// `gl_system_value` (shader_enums.h:613-977): the values whose load
/// intrinsic the generated table holds.
pub const SYSTEM_VALUE_VERTEX_ID: i32 = 9;
pub const SYSTEM_VALUE_INSTANCE_ID: i32 = 10;
pub const SYSTEM_VALUE_FRAG_COORD: i32 = 19;
pub const SYSTEM_VALUE_PIXEL_COORD: i32 = 20;
pub const SYSTEM_VALUE_FRAG_COORD_XY: i32 = 21;
pub const SYSTEM_VALUE_POINT_COORD: i32 = 25;
pub const SYSTEM_VALUE_FRONT_FACE: i32 = 27;
pub const SYSTEM_VALUE_SAMPLE_ID: i32 = 29;
pub const SYSTEM_VALUE_SAMPLE_POS: i32 = 30;

/// `nir_intrinsic_from_system_value` (nir.c:2412-2600) for the values
/// whose intrinsic is in the generated table; `None` for every other
/// value (Mesa's intrinsic is outside the table, or Mesa has none,
/// `nir_num_intrinsics`).
pub fn intrinsic_from_system_value(location: i32) -> Option<NirIntrinsic> {
    match location {
        SYSTEM_VALUE_VERTEX_ID => Some(NirIntrinsic::LoadVertexId),
        SYSTEM_VALUE_INSTANCE_ID => Some(NirIntrinsic::LoadInstanceId),
        SYSTEM_VALUE_FRAG_COORD => Some(NirIntrinsic::LoadFragCoord),
        SYSTEM_VALUE_PIXEL_COORD => Some(NirIntrinsic::LoadPixelCoord),
        SYSTEM_VALUE_POINT_COORD => Some(NirIntrinsic::LoadPointCoord),
        SYSTEM_VALUE_FRONT_FACE => Some(NirIntrinsic::LoadFrontFace),
        SYSTEM_VALUE_SAMPLE_ID => Some(NirIntrinsic::LoadSampleId),
        _ => None,
    }
}

/// The system value variable a `load_deref` reads, or `None` when it
/// reads another mode.
fn system_value_load(sh: &Shader, i: InstrId) -> Option<InstrId> {
    let Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } = sh.instr(i).kind else { return None };
    let d = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
    match sh.instr(d).kind {
        Kind::Deref(dr) if dr.modes == mode::SYSTEM_VALUE => Some(d),
        _ => None,
    }
}

/// The refusals of `lower_system_value_instr`'s `load_deref` case
/// (:156-342), checked on every instruction before the first change.
fn check(sh: &Shader, i: InstrId) -> Result<(), PassError> {
    let refused = |shape| Err(PassError::Refused { pass: PASS, shape });
    let Some(d) = system_value_load(sh, i) else { return Ok(()) };
    let Kind::Deref(dr) = sh.instr(d).kind else { return Ok(()) };
    if dr.deref_type != DerefType::Var {
        /* gl_SampleMask's element, the tessellation levels (:161-193) */
        return refused("an array element of a system value");
    }
    let var = sh.var(dr.var);
    if var.ty.array != 0 || var.ty.cols > 1 {
        /* the matrix and array forms (:311-337) */
        return refused("a matrix or array system value");
    }
    if intrinsic_from_system_value(var.location).is_none() {
        return refused("a system value whose load intrinsic is not in the generated table");
    }
    Ok(())
}

/// `lower_system_value_instr` (:68-346) on a `load_deref` of a system
/// value variable: the new def, after `i`.
fn lower_load(sh: &mut Shader, i: InstrId, d: InstrId) -> Result<super::DefId, PassError> {
    let Kind::Deref(dr) = sh.instr(d).kind else { unreachable!("a deref") };
    let location = sh.var(dr.var).location;
    let old = sh.instr(i).def;
    let (comps, bits) = (sh.def(old).comps, sh.def(old).bits);
    let mut b = Builder::at(sh, Cursor::AfterInstr(i));
    if location == SYSTEM_VALUE_FRAG_COORD {
        /* nir_build_frag_coord(b, 4) (nir_builder.c:779-816) with
         * frag_coord_form 0: load_frag_coord, all four lanes */
        let fc = b.intrinsic(NirIntrinsic::LoadFragCoord, 0, 32, &[], &[])?;
        return Ok(trim_vector(&mut b, fc, 4)?);
    }
    let Some(op) = intrinsic_from_system_value(location) else { unreachable!("refused by check") };
    /* nir_load_system_value(b, op, 0, comps, bits) (nir_builder.c:
     * 473-487): no index of these has a slot, and num_components is set
     * only for an intrinsic of no fixed size (a load_instance_id has 0,
     * as nir_load_instance_id builds it, so that nir_opt_cse joins the
     * two) */
    let n = if op.info().dest_components == 0 { comps } else { 0 };
    Ok(b.intrinsic(op, n, bits, &[], &[])?)
}

/// `nir_deref_instr_remove_if_unused` (nir_deref.c:162-176): `d` and the
/// parents it leaves unused.
fn deref_instr_remove_if_unused(sh: &mut Shader, d: InstrId) -> bool {
    let mut progress = false;
    let mut d = d;
    loop {
        if !sh.def_is_unused(sh.instr(d).def) {
            break;
        }
        let parent = match sh.instr(d).kind {
            Kind::Deref(dr) if dr.deref_type != DerefType::Var && dr.deref_type != DerefType::Cast => {
                Some(sh.def_instr(sh.src_def(sh.instr_src(d, 0))))
            }
            _ => None,
        };
        sh.instr_remove(d);
        progress = true;
        match parent {
            Some(p) if matches!(sh.instr(p).kind, Kind::Deref(_)) => d = p,
            _ => break,
        }
    }
    progress
}

/// `nir_remove_dead_derefs` (nir_deref.c:384-410): every deref nothing
/// uses goes.
fn remove_dead_derefs(sh: &mut Shader) -> bool {
    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        let next_block = sh.block_cf_tree_next(b);
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            let next = sh.instr_next(i);
            if matches!(sh.instr(i).kind, Kind::Deref(_)) {
                progress |= deref_instr_remove_if_unused(sh, i);
            }
            i = next;
        }
        b = next_block;
    }
    sh.progress(progress, metadata::CONTROL_FLOW)
}

/// `nir_lower_system_values` (:363-380): true when a load was lowered.
/// The system value variables go in any case, without progress.
pub fn lower_system_values(sh: &mut Shader) -> Result<bool, PassError> {
    let mut block = sh.start_block();
    while !block.is_none() {
        for i in sh.block_instrs(block) {
            check(sh, i)?;
        }
        block = sh.block_cf_tree_next(block);
    }
    let mut progress = false;
    let mut block = sh.start_block();
    while !block.is_none() {
        let next_block = sh.block_cf_tree_next(block);
        let mut i = sh.block_first_instr(block);
        while !i.is_none() {
            let Some(d) = system_value_load(sh, i) else {
                i = sh.instr_next(i);
                continue;
            };
            let new_def = lower_load(sh, i, d)?;
            let old = sh.instr(i).def;
            sh.def_rewrite_uses(old, new_def);
            /* The walk goes on with the new instruction, which the switch
             * leaves alone. */
            let next = sh.instr_next(i);
            sh.instr_free_and_dce(i);
            progress = true;
            i = next;
        }
        block = next_block;
    }
    let progress = sh.progress(progress, metadata::CONTROL_FLOW);
    if progress {
        remove_dead_derefs(sh);
    }
    for v in (0..sh.num_vars()).map(VarId) {
        if sh.var(v).mode == mode::SYSTEM_VALUE {
            sh.var_remove(v);
        }
    }
    Ok(progress)
}

#[cfg(test)]
mod tests {
    use super::super::parse::{check, run, shader};
    use super::super::{mode, PassError, Stage, VarId};
    use super::lower_system_values;
    use crate::shaderc::online::arena::Arena;

    /// gl_VertexID's load_deref becomes load_vertex_id in its place, the
    /// deref goes. builtin_43 (vertex), Mesa's NIR before and after
    /// nir_lower_system_values in st_link_glsl_to_nir, cut to the first
    /// use.
    const VERTEX_ID_BEFORE: &str = r"decl_var system INTERP_MODE_NONE none highp int gl_VertexID (SYSTEM_VALUE_VERTEX_ID)
decl_function main () (entrypoint)

impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000003)
    32    %1 = deref_var &gl_VertexID (system highp int)
    32    %2 = @load_deref (%1) (access=none)
    32    %3 = iand %2, %0 (0x3)
               // succs: b1
    block b1:
}
";
    const VERTEX_ID_AFTER: &str = r"decl_function main () (entrypoint)

impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000003)
    32    %1 = @load_vertex_id
    32    %2 = iand %1, %0 (0x3)
               // succs: b1
    block b1:
}
";

    #[test]
    fn gl_vertex_id_becomes_load_vertex_id() {
        check(Stage::Vertex, VERTEX_ID_BEFORE, Some(VERTEX_ID_AFTER), &mut lower_system_values);
    }

    /// The system value variable goes with the pass.
    #[test]
    fn the_system_value_variable_goes() {
        let mut buf = std::vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = shader(&arena, Stage::Vertex, VERTEX_ID_BEFORE);
        assert_eq!(sh.var(VarId(0)).mode, mode::SYSTEM_VALUE);
        assert_eq!(lower_system_values(&mut sh), Ok(true));
        assert_eq!(sh.var(VarId(0)).mode, 0);
    }

    /// gl_FrontFacing's 1-bit load_deref becomes a 1-bit load_front_face.
    /// builtin_49 (fragment), Mesa's NIR before and after
    /// nir_lower_system_values in st_link_glsl_to_nir.
    const FRONT_FACE_BEFORE: &str = r"decl_var system INTERP_MODE_FLAT none bool gl_FrontFacing (SYSTEM_VALUE_FRONT_FACE)
decl_function main () (entrypoint)

impl main {
    block b0:  // preds:
    32x4  %0 = load_const (0x00000000, 0x3f800000, 0x00000000, 0x3f800000) = (0.000000, 1.000000, 0.000000, 1.000000)
    32x4  %1 = load_const (0x3f800000, 0x00000000, 0x00000000, 0x3f800000) = (1.000000, 0.000000, 0.000000, 1.000000)
    32    %2 = deref_var &gl_FrontFacing (system bool)
    1     %3 = @load_deref (%2) (access=none)
    32x4  %4 = bcsel %3.xxxx, %0 (0x0, 0x3f800000, 0x0, 0x3f800000), %1 (0x3f800000, 0x0, 0x0, 0x3f800000)
    32    %5 = load_const (0x00000000)
               @store_output (%4, %5 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // fragColor
               // succs: b1
    block b1:
}
";
    const FRONT_FACE_AFTER: &str = r"decl_function main () (entrypoint)

impl main {
    block b0:  // preds:
    32x4  %0 = load_const (0x00000000, 0x3f800000, 0x00000000, 0x3f800000) = (0.000000, 1.000000, 0.000000, 1.000000)
    32x4  %1 = load_const (0x3f800000, 0x00000000, 0x00000000, 0x3f800000) = (1.000000, 0.000000, 0.000000, 1.000000)
    1     %2 = @load_front_face
    32x4  %3 = bcsel %2.xxxx, %0 (0x0, 0x3f800000, 0x0, 0x3f800000), %1 (0x3f800000, 0x0, 0x0, 0x3f800000)
    32    %4 = load_const (0x00000000)
               @store_output (%3, %4 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // fragColor
               // succs: b1
    block b1:
}
";

    #[test]
    fn gl_front_facing_becomes_load_front_face() {
        check(Stage::Fragment, FRONT_FACE_BEFORE, Some(FRONT_FACE_AFTER), &mut lower_system_values);
    }

    /// A shader without a system value is left alone.
    #[test]
    fn no_system_value_no_progress() {
        check(Stage::Vertex, VERTEX_ID_AFTER, None, &mut lower_system_values);
    }

    /// gl_DrawID's load_draw_id is not in the generated table: refused
    /// before any change (a hand-made shader).
    #[test]
    fn a_system_value_outside_the_table_is_refused() {
        const DRAW_ID: &str = r"decl_var system INTERP_MODE_NONE none highp int gl_DrawID (SYSTEM_VALUE_DRAW_ID)
decl_function main () (entrypoint)

impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_DrawID (system highp int)
    32    %1 = @load_deref (%0) (access=none)
               // succs: b1
    block b1:
}
";
        assert_eq!(
            run(Stage::Vertex, DRAW_ID, &mut lower_system_values),
            Err(PassError::Refused {
                pass: "nir_lower_system_values",
                shape: "a system value whose load intrinsic is not in the generated table"
            })
        );
    }
}
