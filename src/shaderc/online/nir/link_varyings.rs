// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2011, 2012 Intel Corporation
// SPDX-FileCopyrightText: 2021, 2022 Valve Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_link_varyings.c (the pairing and the temporary
//    places of assign_initial_varying_locations with varying_matches_assign_temp_locations, the
//    final places of assign_final_varying_locations
//    and how they are set on a stage, remove_unused_shader_inputs_and_outputs)
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_lower_packed_varyings.c
//    (lower_packed_varying_needs_lowering, the end of gl_nir_lower_packed_varyings)
// Upstream-Copyright: Copyright (C) 2011, 2012 Intel Corporation, Copyright (C) 2021, 2022 Valve
//    Corporation
// Upstream-Note: what GLSL IR keeps of a stage (src/compiler/glsl/opt_dead_code.cpp,
//    opt_if_simplification.cpp, lower_jumps.cpp) is our own code that cites them by line
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The places of a program's varyings at the point the translation stands
//! for ([`super::from_ir`], whose module doc has the link's order): the
//! temporary places of `assign_initial_varying_locations`
//! (gl_nir_link_varyings.c:3500-3747, paths under `src/compiler/glsl/` of
//! Mesa 26.2.1), from both stages of the program ([`Placement::of`]).
//!
//! - The vertex shader's outputs are walked in the order of its variables
//!   (the source's declaration order); each is paired with the fragment
//!   input of its name (`get_matching_input`, :3308-3336) and recorded
//!   (`varying_matches_record`, :2727-2817; a built-in, which has a
//!   location already, is skipped). An output no input reads, or an input
//!   no output writes, is not recorded.
//! - `varying_matches_assign_temp_locations` (:2997-3026) gives the n-th
//!   pair `VARYING_SLOT_VAR0 + n` in both stages, component 0, one slot
//!   each; a varying not paired keeps location -1.
//! - Only the varyings each stage still names take part: the others went
//!   before the link (`remove_dead_varyings_pre_linking`,
//!   gl_nir_linker.c:1182-1191, at :4104), with the reads GLSL IR's
//!   compile-time passes dropped ([`named`]).
//!
//! [`Placement::finals`] gives the places `assign_final_varying_locations`
//! makes after the link's first round (sorted and packed), for the passes
//! after the translation, which lower the IO to those places;
//! [`assign_final_varying_locations`] sets them on a stage of the shader
//! NIR at their place in the pipeline (`snir::pipeline`).
//!
//! So the n of a vertex output depends on which earlier ones the fragment
//! shader reads, and a fragment input's n on the vertex shader's order: a
//! stage that uses a varying needs the program's other stage, or is
//! refused ([`alone`]). A stage that uses none has nothing the link
//! places here.
//!
//! A matrix or array varying is one varying of the link: the front end
//! splits it into one declaration per column or element (`name`,
//! `name[1]`, ...), and the link reads its type back from them
//! ([`varying_type`]).
//!
//! Not modelled, refused by name: an ES 3.00 structure, a fragment input the vertex shader does not declare and a
//! varying the two stages declare with other types (both a link error),
//! and a varying whose use the front end's record refuses ([`named`]).

use crate::shaderc::online::arena::{AVec, Arena};
use crate::shaderc::online::ir::{self, IoDecl, IoKind, Module, VaryingUse};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

use super::{mode, MaliError, PassError, Shader, Stage, VarId};

/// The pass name of the refusals.
pub const PASS: &str = "gl_nir_link_varyings";

/// `VARYING_SLOT_VAR0` (shader_enums.h).
pub const VARYING_SLOT_VAR0: i32 = 32;

fn refuse<T>(what: &'static str) -> Result<T, PassError> {
    Err(PassError::Refused { pass: PASS, shape: what })
}

/// One varying both stages use: a `struct match` of the linker.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Match {
    /// Its declaration in the vertex shader's `Module::outputs`.
    pub output: u16,
    /// Its declaration in the fragment shader's `Module::inputs`.
    pub input: u16,
    /// Its location in both stages at the translation's point:
    /// `VARYING_SLOT_VAR0` + its place in the list, component 0 (one slot
    /// each, whatever its type takes).
    pub temp: i32,
    /// Its type ([`varying_type`]).
    pub ty: VaryingType,
}

/// The paired varyings of a program, in the vertex shader's order.
#[derive(Clone, Copy, Debug)]
pub struct Placement<'a> {
    matches: &'a [Match],
}

/// Which of the stage's varyings (the vertex shader's outputs, the
/// fragment shader's inputs; by index, false for any other declaration)
/// Mesa's stage still names when the link starts
/// (`remove_dead_varyings_pre_linking` keeps those only): the front end's
/// record of what GLSL IR's compile-time passes left of each
/// (`Module::varying_use`, `online/varying_use.rs`). A varying the record
/// refuses is refused here with its words, and a module without the
/// record (built without the origin table) is refused as from_ir refuses
/// one without the table.
fn named<'a>(m: &Module<'_>, arena: &Arena<'a>) -> Result<&'a [bool], PassError> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let decls = if m.stage != SHC_STAGE_FRAGMENT { m.outputs } else { m.inputs };
    if m.varying_use.len() != decls.len() {
        return refuse("no origin table (the front end records the varyings' use with it)");
    }
    let out = arena.alloc_filled(decls.len(), false).map_err(oom)?;
    for ((o, d), u) in out.iter_mut().zip(decls).zip(m.varying_use) {
        *o = match (d.kind, *u) {
            (IoKind::Varying, VaryingUse::Used) => true,
            (IoKind::Varying, VaryingUse::Unused) => false,
            (IoKind::Varying, VaryingUse::Refused(w)) => return refuse(w),
            (IoKind::Varying, VaryingUse::Unrecorded) => {
                return refuse("a varying the front end's record of the varyings' use does not hold")
            }
            _ => false,
        };
    }
    Ok(out)
}

/// The base type, the vector's components (a matrix's rows) and the
/// matrix's columns (1 for a scalar or vector) of a varying's GL type
/// enum: a float, int or uint scalar or vector, or a float matrix.
fn gl_shape(gl_type: u16) -> Option<(Base, u8, u8)> {
    Some(match gl_type {
        0x1406 => (Base::Float, 1, 1),
        0x8B50 => (Base::Float, 2, 1),
        0x8B51 => (Base::Float, 3, 1),
        0x8B52 => (Base::Float, 4, 1),
        0x1404 => (Base::Int, 1, 1),
        0x8B53 => (Base::Int, 2, 1),
        0x8B54 => (Base::Int, 3, 1),
        0x8B55 => (Base::Int, 4, 1),
        0x1405 => (Base::Uint, 1, 1),
        0x8DC6 => (Base::Uint, 2, 1),
        0x8DC7 => (Base::Uint, 3, 1),
        0x8DC8 => (Base::Uint, 4, 1),
        /* matCxR: C columns of R rows */
        0x8B5A => (Base::Float, 2, 2),
        0x8B5B => (Base::Float, 3, 3),
        0x8B5C => (Base::Float, 4, 4),
        0x8B65 => (Base::Float, 3, 2),
        0x8B66 => (Base::Float, 4, 2),
        0x8B67 => (Base::Float, 2, 3),
        0x8B68 => (Base::Float, 4, 3),
        0x8B69 => (Base::Float, 2, 4),
        0x8B6A => (Base::Float, 3, 4),
        _ => return None,
    })
}

/// `glsl_get_base_type` of a varying.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Base {
    Float,
    Int,
    Uint,
}

/// A varying's GLSL type as the link reads it ([`varying_type`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VaryingType {
    pub(super) base: Base,
    /// `glsl_get_vector_elements` of `glsl_without_array`: a vector's
    /// components, a matrix's rows.
    pub vec: u8,
    /// `glsl_get_matrix_columns` of `glsl_without_array`: 1 for a scalar
    /// or vector.
    pub cols: u8,
    /// `glsl_get_length` of an array, 0 for no array.
    pub len: u8,
}

impl VaryingType {
    /// `glsl_get_component_slots` (glsl_types.c), which is also
    /// `glsl_get_component_slots_aligned` of a 32-bit type: every
    /// component of every column of every element.
    pub fn component_slots(&self) -> u32 {
        u32::from(self.vec) * u32::from(self.cols) * u32::from(self.len.max(1))
    }

    /// `glsl_type_is_array_or_matrix` (a structure is refused before).
    fn is_array_or_matrix(&self) -> bool {
        self.len != 0 || self.cols > 1
    }

    /// `varying_matches_compute_packing_order` (gl_nir_link_varyings.c:
    /// 2695-2709) as the sort key of [`Placement::finals`]: vec4 0, vec2
    /// 1, scalar 2, vec3 3, by the component slots of `glsl_without_array`
    /// modulo 4 (a mat3's 9 is a scalar's order, a vec3[4] a vec3's).
    fn packing_order(&self) -> u8 {
        [0u8, 2, 1, 3][(u32::from(self.vec) * u32::from(self.cols) % 4) as usize]
    }
}

/// The type of the varying of `decls` (a vertex shader's outputs or a
/// fragment shader's inputs) whose first declaration is `decls[k]`: the
/// front end gives each further element of an array and each further
/// column of a matrix its own declaration `name[j]` and each member of a
/// structure one named `name.member` (lower.rs `declare_io`), so a
/// varying is its first declaration's GL type (an array's element type),
/// an array when it has more declarations than the type has columns. An
/// array of one element has one declaration, like a plain varying: the
/// front end's record of the varyings' use refuses it (varying_use.rs).
///
/// Refused: a structure, a type other than a float, int or uint scalar or
/// vector or a float matrix.
fn varying_type(decls: &[IoDecl<'_>], k: usize) -> Result<VaryingType, PassError> {
    let d = &decls[k];
    if d.name.contains('.') {
        return refuse("a varying of a structure (its place in the link is not modelled)");
    }
    let Some((base, vec, cols)) = gl_shape(d.gl_type) else {
        return refuse("a varying of a type other than a float, int or uint scalar or vector or a float matrix");
    };
    let column = |e: &&IoDecl<'_>| {
        e.name.len() > d.name.len() && e.name.starts_with(d.name) && e.name.as_bytes()[d.name.len()] == b'['
    };
    let span = 1 + decls.iter().filter(column).count();
    let len = span / usize::from(cols);
    if span % usize::from(cols) != 0 || len > usize::from(u8::MAX) {
        return refuse("a varying whose declarations are not whole elements of its type");
    }
    Ok(VaryingType { base, vec, cols, len: if len > 1 { len as u8 } else { 0 } })
}

/// Whether `decls[k]` is one of several declarations of one varying (an
/// element or column after the first, or the first of an array or a
/// matrix, [`varying_type`]).
pub(super) fn several_declarations(decls: &[IoDecl<'_>], k: usize) -> bool {
    let d = &decls[k];
    let column = |e: &IoDecl<'_>| {
        e.name.len() > d.name.len() && e.name.starts_with(d.name) && e.name.as_bytes()[d.name.len()] == b'['
    };
    !first_declaration(d) || decls.iter().any(column)
}

/// Whether `d` is the first declaration of its varying (a further element
/// or column is `name[j]`, [`varying_type`]).
fn first_declaration(d: &IoDecl<'_>) -> bool {
    !d.name.contains('[')
}

/// Checks the type of each varying of `decls` that `m` names
/// ([`varying_type`]).
fn types_known(decls: &[IoDecl<'_>], named: &[bool]) -> Result<(), PassError> {
    for (k, d) in decls.iter().enumerate() {
        if named[k] && first_declaration(d) {
            varying_type(decls, k)?;
        }
    }
    Ok(())
}

impl<'a> Placement<'a> {
    /// The pairs of the program of vertex shader `vs` and fragment shader
    /// `fs` (both the front end's modules, before the GLSL passes), as
    /// `assign_initial_varying_locations` records them and
    /// `varying_matches_assign_temp_locations` places them.
    pub fn of(vs: &Module<'_>, fs: &Module<'_>, arena: &Arena<'a>) -> Result<Placement<'a>, PassError> {
        if vs.stage != SHC_STAGE_VERTEX || fs.stage != SHC_STAGE_FRAGMENT {
            return refuse("a program of stages other than one vertex and one fragment shader");
        }
        let oom = |_| PassError::Mali(MaliError::OutOfScratch);
        let (outs, ins) = (named(vs, arena)?, named(fs, arena)?);
        types_known(vs.outputs, outs)?;
        types_known(fs.inputs, ins)?;
        /* every fragment input the program uses has its output (else the
         * link fails, gl_nir_cross_validate_outputs_to_inputs) */
        for (i, d) in fs.inputs.iter().enumerate().filter(|(i, d)| ins[*i] && first_declaration(d)) {
            match vs.outputs.iter().position(|o| o.kind == IoKind::Varying && o.name == d.name) {
                None => return refuse("a fragment shader varying the vertex shader does not declare (the link fails)"),
                Some(k) if varying_type(vs.outputs, k)? != varying_type(fs.inputs, i)? => {
                    return refuse("a varying the two stages declare with other types (the link fails)")
                }
                Some(_) => {}
            }
        }
        let mut matches = AVec::new();
        for (k, o) in vs.outputs.iter().enumerate().filter(|(k, o)| outs[*k] && first_declaration(o)) {
            let Some(i) = fs.inputs.iter().enumerate().position(|(i, d)| ins[i] && d.name == o.name) else { continue };
            let temp = VARYING_SLOT_VAR0 + matches.len() as i32;
            let ty = varying_type(vs.outputs, k)?;
            matches.push(arena, Match { output: k as u16, input: i as u16, temp, ty }).map_err(oom)?;
        }
        Ok(Placement { matches: matches.into_slice() })
    }

    /// The pairs, in the vertex shader's order.
    pub fn matches(&self) -> &'a [Match] {
        self.matches
    }

    /// The location at the translation's point of `stage`'s varying
    /// declaration `k` (an index into the vertex shader's `outputs` or the
    /// fragment shader's `inputs`): its pair's, or -1 when not paired.
    pub fn location(&self, stage: u32, k: usize) -> i32 {
        let mine = |m: &&Match| usize::from(if stage == SHC_STAGE_FRAGMENT { m.input } else { m.output }) == k;
        self.matches.iter().find(mine).map_or(-1, |m| m.temp)
    }
}

/// Where `assign_final_varying_locations` puts a pair after the link's
/// first `gl_nir_opts` round ([`Placement::finals`]): the place the
/// stages' IO lowering and everything after it see.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Final {
    /// `VARYING_SLOT_VAR0` + the slot.
    pub location: i32,
    /// The first component in the slot (`location_frac`).
    pub frac: u8,
    /// The components it takes from `frac` on (a vec3 at component 2
    /// reaches into the next slot, a mat3 takes nine), from which
    /// `varying_matches_assign_locations` counts each slot's components
    /// for `gl_nir_lower_packed_varyings` (:2964-2968).
    pub comps: u8,
    /// `gl_nir_lower_packed_varyings` replaces the variable by `packed:`
    /// variables of whole slots (gl_nir_lower_packed_varyings.c:850-990):
    /// the stores and loads of the varying become copies to and from them.
    pub packed: bool,
}

/// `MAX_VARYING` (shader_enums.h:322), in slots.
const MAX_VARYING: u32 = 32;

impl<'a> Placement<'a> {
    /// The final places of the pairs, in the order of [`Placement::matches`],
    /// as `assign_final_varying_locations` (gl_nir_link_varyings.c:
    /// 3769-3915) makes them, `vs` the vertex shader [`Placement::of`]
    /// took (the class is the producer's, :3802-3803, though the two
    /// stages may differ in `centroid`), with the
    /// options Mesa has on panfrost: varying packing on (the state
    /// tracker turns it off only without transform feedback and with at
    /// most 8 texture indirections, src/mesa/state_tracker/
    /// st_extensions.c:1609-1615), no
    /// power-of-two alignment (panfrost does not set
    /// `prefer_pot_aligned_varyings`), and
    /// `ARB_enhanced_layouts` (st_extensions.c:1279-1281), which lets a
    /// varying keep its variable in a shared slot.
    ///
    /// - The pairs, in the temporary order, are sorted by packing class
    ///   (the interpolation, `flat` for an integer, and the centroid bit,
    ///   `varying_matches_compute_packing_class`, :2653-2688), then by
    ///   packing order (vec4, vec2, scalar, vec3 by the component count
    ///   modulo 4, [`VaryingType::packing_order`]), then by that order
    ///   (`varying_matches_match_comparator`, :2494-2505).
    /// - Each takes the next components (all of a matrix's columns,
    ///   `glsl_get_component_slots_aligned`), a new class starting a new
    ///   slot (`varying_matches_assign_locations`, :2828-2992); a vec3 or
    ///   a matrix may cross into the next slot.
    /// - With enhanced layouts (`varying_matches_store_locations`,
    ///   :3032-3123), a varying keeps its variable (it is made explicit)
    ///   unless it is a matrix, a varying of its slot is a matrix or
    ///   crosses a slot boundary, or the slot's varyings are of other base
    ///   types; `gl_nir_lower_packed_varyings` packs every other varying
    ///   whose vectors (a matrix's columns) are not vec4
    ///   (`lower_packed_varying_needs_lowering`,
    ///   gl_nir_lower_packed_varyings.c:212-251).
    ///
    /// Refused: more varyings than `MAX_VARYING` slots hold (a link
    /// error), and an interpolation the front end does not record
    /// (`noperspective`, or `flat` and `centroid` together: it keeps one).
    pub fn finals(&self, vs: &Module<'_>, arena: &Arena<'a>) -> Result<&'a [Final], PassError> {
        let oom = |_| PassError::Mali(MaliError::OutOfScratch);
        let n = self.matches.len();
        /* each pair's base type and components, and its sort key (packing
         * class, packing order, the pair's index) */
        let sorted = arena.alloc_filled(n, (0u8, 0u8, 0usize)).map_err(oom)?;
        for (i, m) in self.matches.iter().enumerate() {
            let d = vs.outputs.get(usize::from(m.output));
            /* INTERP_MODE_NONE 0, FLAT 2 (shader_enums.h:992-994); the
             * centroid bit << 3 */
            let class = match (m.ty.base, d.map(|d| d.interp)) {
                (Base::Int | Base::Uint, _) | (_, Some(ir::INTERP_FLAT)) => 2u8,
                (_, Some(ir::INTERP_SMOOTH)) => 0,
                (_, Some(ir::INTERP_CENTROID)) => 1 << 3,
                _ => return refuse("a varying of an interpolation the front end does not record"),
            };
            sorted[i] = (class, m.ty.packing_order(), i);
        }
        sorted.sort_unstable();
        /* the generic location (in components) of each pair */
        let generic = arena.alloc_filled(n, 0u32).map_err(oom)?;
        let (mut location, mut previous) = (0u32, None);
        for &(class, _, i) in sorted.iter() {
            if previous != Some(class) {
                location = location.next_multiple_of(4);
            }
            previous = Some(class);
            let end = location + self.matches[i].ty.component_slots() - 1;
            if end >= MAX_VARYING * 4 {
                return refuse("more varyings than MAX_VARYING slots hold (the link fails)");
            }
            generic[i] = location;
            location = end + 1;
        }
        /* varying_matches_store_locations: the slots a crossing varying
         * touches, and the base type of each slot's components */
        let slots = MAX_VARYING as usize;
        let pack_loc = arena.alloc_filled(slots, false).map_err(oom)?;
        let loc_type = arena.alloc_filled(slots * 4, None::<Base>).map_err(oom)?;
        for (i, m) in self.matches.iter().enumerate() {
            let (slot, offset) = ((generic[i] / 4) as usize, (generic[i] % 4) as usize);
            let comps = m.ty.component_slots() as usize;
            if m.ty.is_array_or_matrix() {
                /* every slot it touches */
                for p in pack_loc[slot..].iter_mut().take((comps + offset).div_ceil(4)) {
                    *p = true;
                }
            } else if offset + usize::from(m.ty.vec) > 4 {
                pack_loc[slot] = true;
                pack_loc[slot + 1] = true;
            } else {
                loc_type[slot * 4 + offset] = Some(m.ty.base);
            }
        }
        let out = arena.alloc_filled(n, Final { location: 0, frac: 0, comps: 0, packed: false }).map_err(oom)?;
        for (i, (f, m)) in out.iter_mut().zip(self.matches).enumerate() {
            let slot = (generic[i] / 4) as usize;
            let explicit =
                !pack_loc[slot] && loc_type[slot * 4..slot * 4 + 4].iter().flatten().all(|b| *b == m.ty.base);
            *f = Final {
                location: VARYING_SLOT_VAR0 + slot as i32,
                frac: (generic[i] % 4) as u8,
                /* at most MAX_VARYING * 4 = 128 (the check above) */
                comps: m.ty.component_slots() as u8,
                packed: !explicit && m.ty.vec != 4,
            };
        }
        Ok(out)
    }
}

/// A varying's two places in the link, for the passes after the
/// translation ([`Placement::places`], [`assign_final_varying_locations`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place {
    /// Its location at the translation's point, in both stages
    /// ([`Match::temp`], component 0).
    pub temp: i32,
    /// Where `assign_final_varying_locations` puts it.
    pub fin: Final,
}

impl<'a> Placement<'a> {
    /// Each pair's [`Place`], in the order of [`Placement::matches`]
    /// ([`Placement::finals`] of `vs`).
    pub fn places(&self, vs: &Module<'_>, arena: &Arena<'a>) -> Result<&'a [Place], PassError> {
        let finals = self.finals(vs, arena)?;
        let first = Place { temp: 0, fin: Final { location: 0, frac: 0, comps: 0, packed: false } };
        let out = arena.alloc_filled(finals.len(), first).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        for ((o, m), f) in out.iter_mut().zip(self.matches).zip(finals) {
            *o = Place { temp: m.temp, fin: *f };
        }
        Ok(out)
    }
}

/// `remove_unused_shader_inputs_and_outputs` (gl_nir_link_varyings.c:
/// 3917-3935) on the stage's side of the link (a vertex shader's outputs,
/// a fragment shader's inputs): a varying the link did not pair (location
/// -1, [`Placement::location`]) becomes a shader temporary at location 0,
/// and `fixup_vars_lowered_to_temp` (:3464-3477) makes it a function
/// temporary (`nir_lower_global_vars_to_local`, the caller's `lower`) and
/// fixes the derefs' modes. Its `interpolateAt` part has nothing to do in
/// ES 2. No `NIR_PASS`. Returns whether a varying changed.
pub fn remove_unused_shader_inputs_and_outputs(
    sh: &mut Shader,
    lower: impl FnOnce(&mut Shader) -> Result<bool, PassError>,
) -> Result<bool, PassError> {
    let m = if sh.stage == Stage::Fragment { mode::SHADER_IN } else { mode::SHADER_OUT };
    let mut progress = false;
    for v in (0..sh.num_vars()).map(VarId) {
        if sh.var(v).mode == m && sh.var(v).location == -1 {
            let w = sh.var_mut(v);
            w.location = 0;
            w.mode = mode::SHADER_TEMP;
            progress = true;
        }
    }
    if progress {
        lower(sh)?;
    }
    Ok(progress)
}

/// The final places on one stage of the shader NIR, after the link's
/// first `gl_nir_opts` round, `nir_link_varying_precision` and the
/// removal of the unused varyings: `assign_final_varying_locations`
/// (gl_nir_link_varyings.c:3769-3915, called at :4299-4303) as
/// `varying_matches_store_locations` (:3032-3123) leaves the stage. Each
/// varying of the stage's side of the link (a vertex shader's outputs, a
/// fragment shader's inputs, from `VARYING_SLOT_VAR0` on) is at its
/// temporary place and takes its final location and component from
/// `places` ([`Placement::places`]). The caller then runs
/// `gl_nir_lower_packed_varyings` (gl_nir_lower_packed_varyings.c:
/// 994-1050, [`super::lower_packed_varyings`]) on the varyings it packs
/// ([`Final::packed`]), with its closing `nir_lower_global_vars_to_local`
/// and `nir_fixup_deref_modes` (:1048-1049); no `NIR_PASS`, none of them
/// prints. Returns whether a place changed.
///
/// Refused: a varying with no place (`places` not known, or a location
/// the link does not name).
pub fn assign_final_varying_locations(sh: &mut Shader, places: Option<&[Place]>) -> Result<bool, PassError> {
    let m = if sh.stage == Stage::Fragment { mode::SHADER_IN } else { mode::SHADER_OUT };
    let mut progress = false;
    for v in (0..sh.num_vars()).map(VarId) {
        let var = *sh.var(v);
        if var.mode != m || var.location < VARYING_SLOT_VAR0 {
            continue;
        }
        let Some(places) = places else {
            return refuse("a varying whose final place is not known");
        };
        let Some(p) = places.iter().find(|p| p.temp == var.location && var.location_frac == 0) else {
            return refuse("a varying at a place the link does not name");
        };
        if (var.location, var.location_frac) != (p.fin.location, p.fin.frac) {
            let w = sh.var_mut(v);
            w.location = p.fin.location;
            w.location_frac = p.fin.frac;
            progress = true;
        }
    }
    Ok(progress)
}

/// A stage translated without the program's other stage: its varyings'
/// places depend on that stage, so one that uses a varying is refused. One
/// that uses none has nothing the link places (the attributes, the
/// built-ins and the uniforms have their places before it).
pub fn alone(m: &Module<'_>, arena: &Arena<'_>) -> Result<(), PassError> {
    if named(m, arena)?.iter().any(|n| *n) {
        return refuse("a varying, which the link places by the program's other stage (none given)");
    }
    Ok(())
}
