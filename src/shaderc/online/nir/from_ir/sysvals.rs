// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment shader's system values: gl_FragCoord, gl_FrontFacing and
//! gl_PointCoord, read as Mesa's GLSL front end declares them on panfrost.
//!
//! The screen's caps make all three system values on arch 6 and later
//! (`fs_position_is_sysval`, `fs_face_is_integer_sysval`,
//! `fs_point_is_sysval`, pan_screen.c:820-822, read by st_extensions.c
//! :476-481 into `GLSLFragCoordIsSysVal`, `GLSLFrontFacingIsSysVal` and
//! `GLSLPointCoordIsSysVal`), so builtin_variables.cpp:1337-1357 declares
//! each with `add_system_value`: an `ir_var_system_value` variable at
//! `SYSTEM_VALUE_FRAG_COORD` (a vec4, mediump in GLSL ES 1.00),
//! `SYSTEM_VALUE_FRONT_FACE` (a bool, no precision, flat) and
//! `SYSTEM_VALUE_POINT_COORD` (a vec2, mediump). glsl_to_nir makes each a
//! `nir_var_system_value` variable read with `load_deref`, as any other
//! variable ([`Tx::load`]); the passes after the `ssa` point lower them
//! (`st_nir_lower_wpos_ytransform` the y flip and the half pixel of
//! gl_FragCoord, `nir_lower_system_values` the loads to `load_frag_coord`,
//! `load_front_face` and `load_point_coord`, then
//! `nir_lower_frag_coord_to_pixel_coord` and `pan_nir_lower_var_special_pan`
//! in the back end: the pipeline, pipeline/vs.rs and fs.rs).
//!
//! A mediump system value is read as a mediump input is
//! (precision.rs `lowerable_rvalue`): `lower_precision` lowers a tree that
//! reads it, its `load_deref` stays 32-bit and `f2fmp` converts it
//! (lower_precision.cpp:723-735).
//!
//! The front end has no GLSL version on the module; the precision word is
//! GLSL ES 1.00's, the language of the programs the path takes. A read of
//! gl_FragCoord the front end's table classes highp (GLSL ES 3.00,
//! builtin_variables.cpp:1333-1335) is refused by name rather than given
//! the wrong word.

use super::*;
use crate::shaderc::online::ir::GlslPrecision;

/// `gl_system_value`'s values of the three (shader_enums.h).
use super::super::lower_system_values::{SYSTEM_VALUE_FRAG_COORD, SYSTEM_VALUE_FRONT_FACE, SYSTEM_VALUE_POINT_COORD};

/// `INTERP_MODE_FLAT` (`glsl_interp_mode`, shader_enums.h).
const INTERP_MODE_FLAT: u8 = 2;

/// The system value of the input `slot`: its location, its name, its lanes,
/// whether it is the bool, and whether GLSL ES 1.00 declares it mediump.
fn sysval(slot: IoSlot) -> Option<(i32, &'static str, u8, bool, bool)> {
    Some(match slot {
        IoSlot::FragCoord => (SYSTEM_VALUE_FRAG_COORD, "gl_FragCoord", 4, false, true),
        IoSlot::FrontFacing => (SYSTEM_VALUE_FRONT_FACE, "gl_FrontFacing", 1, true, false),
        IoSlot::PointCoord => (SYSTEM_VALUE_POINT_COORD, "gl_PointCoord", 2, false, true),
        _ => return None,
    })
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// Whether `slot` is a system value declared mediump (gl_PointCoord,
    /// and GLSL ES 1.00's gl_FragCoord): a read of it is a lowerable rvalue
    /// (precision.rs).
    pub(super) fn is_mediump_sysval(&self, slot: IoSlot) -> bool {
        sysval(slot).is_some_and(|s| s.4) && !(slot == IoSlot::FragCoord && self.highp_frag_coord())
    }

    /// A read of a system value input: `deref_var` of its variable (made at
    /// the first read; glsl_to_nir makes one per `ir_variable`, and the
    /// shader's variables are searched for it) and `load_deref` of it
    /// whole. `None` for any other read.
    pub(super) fn sysval_load(&mut self, op: Op) -> Result<Option<Val>, PassError> {
        let Op::LoadInput { slot, .. } = op else { return Ok(None) };
        let Some((location, name, comps, is_bool, medium)) = sysval(slot) else { return Ok(None) };
        let found = (0..self.b.sh.num_vars()).map(VarId).find(|&v| {
            let d = self.b.sh.var(v);
            d.mode == mode::SYSTEM_VALUE && d.location == location
        });
        let var = match found {
            Some(v) => v,
            None => self.b.sh.var_create(Var {
                mode: mode::SYSTEM_VALUE,
                ty: Type {
                    base: if is_bool { BaseType::Bool } else { BaseType::Float },
                    vec: comps,
                    cols: 1,
                    unsized_array: false,
                    array: 0,
                },
                precision: match medium {
                    true if slot == IoSlot::FragCoord && self.highp_frag_coord() => GlslPrecision::High as u8,
                    true => GlslPrecision::Medium as u8,
                    false => GlslPrecision::None as u8,
                },
                location,
                location_frac: 0,
                interpolation: if is_bool { INTERP_MODE_FLAT } else { 0 },
                centroid: false,
                driver_location: 0,
                name,
            })?,
        };
        let deref = self.b.deref_var(var)?;
        let def = self.load_deref(deref, comps)?;
        Ok(Some(Val { def, swz: [0, 1, 2, 3] }))
    }

    /// Whether the front end's table classes a read of gl_FragCoord highp,
    /// which only GLSL ES 3.00 declares it (builtin_variables.cpp:1332-1334;
    /// precision.rs `builtin_var`).
    fn highp_frag_coord(&self) -> bool {
        let m = self.m;
        m.instrs.iter().enumerate().any(|(i, op)| {
            matches!(op, Op::LoadInput { slot: IoSlot::FragCoord, .. }) && m.prec_of(ValueId(i as u32)) == Prec::High
        })
    }
}
