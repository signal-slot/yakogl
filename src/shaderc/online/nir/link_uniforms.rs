// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_link_uniforms.c (the references of
//    add_var_use_shader and add_var_use_deref, update_array_sizes)
// Upstream-Copyright: Copyright (C) 2018 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The uniform arrays' sizes of `gl_nir_link_uniforms`
//! (gl_nir_link_uniforms.c:1623-1662), which `gl_nir_link_glsl` calls after
//! the varyings and the removal of the unused uniforms
//! (gl_nir_linker.c:4146-4178). First each stage's references are gathered
//! (`add_var_use_shader`, :1638-1649); then each stage's uniform arrays take
//! the size of the last element any stage references (`update_array_sizes`,
//! :1651-1661). The state tracker never sets `DisableUniformArrayResize`
//! but from the driconf option `disable_uniform_array_resize`
//! (st_extensions.c:1549-1550), which is off.
//!
//! A stage's pipeline holds the other stage's shader too (the link's
//! `nir_opt_varyings` takes both): [`add_var_use_shader`] makes each
//! stage's table after its link, and the pipeline's own stage takes the
//! other's in [`update_array_sizes`] (`pipeline::link_uniforms_sizes`).
//!
//! What ES 2 has not is left out, each with Mesa's condition: arrays of
//! arrays, the blocks, the atomic counters, the subroutines, the images,
//! an initializer.

use super::io_offset::as_const;
use super::{lower_samplers, mode, DerefType, InstrId, Kind, NirIntrinsic, PassError, Shader, TexSrcType, VarId};

type R<T> = Result<T, PassError>;

const PASS: &str = "gl_nir_link_uniforms";

/// The most uniform arrays one stage's table holds here.
pub const MAX_UNIFORM_ARRAYS: usize = 32;

/// One stage's `referenced_uniforms` table as `update_array_sizes` reads
/// it (gl_nir_link_uniforms.c:231-235): for each uniform array a counted
/// deref reaches, its name and `BITSET_LAST_BIT_SIZED` of the elements
/// referenced: one past the last one, 0 when none is referenced by index
/// (the entry is there, its bits are empty).
#[derive(Clone, Copy, Debug)]
pub struct UniformArrays<'n> {
    pub arrays: [(&'n str, u32); MAX_UNIFORM_ARRAYS],
    pub n: usize,
}

impl<'n> UniformArrays<'n> {
    pub const NONE: UniformArrays<'static> = UniformArrays { arrays: [("", 0); MAX_UNIFORM_ARRAYS], n: 0 };

    pub fn as_slice(&self) -> &[(&'n str, u32)] {
        &self.arrays[..self.n]
    }
}

/// The derefs `add_var_use_shader` (:600-660) passes to `add_var_use_deref`
/// from instruction `i`: the deref of a `load_deref` or `store_deref`, the
/// `sampler_deref` then the `texture_deref` of a texture instruction
/// (:640-652). The atomic counter and image intrinsics of its list do not
/// exist in ES 2. A `copy_deref` is not in the list: it references
/// nothing.
fn counted_derefs(sh: &Shader, i: InstrId) -> [Option<InstrId>; 2] {
    let deref = |s| Some(sh.def_instr(sh.src_def(s)));
    match sh.instr(i).kind {
        Kind::Intrinsic { op: NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref, .. } => {
            [deref(sh.instr_src(i, 0)), None]
        }
        Kind::Tex(_) => [TexSrcType::SamplerDeref, TexSrcType::TextureDeref]
            .map(|t| sh.instr_srcs(i).find(|&s| sh.src(s).tex_src_type == t).and_then(deref)),
        _ => [None, None],
    }
}

/// `add_var_use_deref` (:490-597) on the chain that ends at `deref`, for a
/// uniform array: (the variable, its `deref_var`, one past the element
/// marked, 0 for none), or `None` when the chain does not start at a
/// uniform array's variable (no entry with bits).
fn array_use(sh: &Shader, deref: InstrId) -> R<Option<(VarId, InstrId, u32)>> {
    /* nir_deref_path_init: the chain from its root outwards; `under` is
     * path[1], the deref right under the root. A root other than a
     * variable's deref (a cast) is left (:497-503). */
    let mut at = deref;
    let mut under = None;
    loop {
        let Kind::Deref(dr) = sh.instr(at).kind else { return Ok(None) };
        match dr.deref_type {
            DerefType::Var => break,
            DerefType::Cast => return Ok(None),
            _ => {}
        }
        under = Some(at);
        at = sh.def_instr(sh.src_def(sh.instr_src(at, 0)));
    }
    let Kind::Deref(vd) = sh.instr(at).kind else { unreachable!("the loop ends at a deref_var") };
    /* :497-505: the variables of the uniform modes only; an image, a UBO or
     * an SSBO does not exist in ES 2 */
    let var = sh.var(vd.var);
    if vd.modes != mode::UNIFORM || var.mode != mode::UNIFORM {
        return Ok(None);
    }
    /* :566-591: an entry with bits only for an array */
    if var.ty.array == 0 {
        return Ok(None);
    }
    /* :511-563 with mark_array_elements_referenced (:110-149): one array
     * level here (ES 2 has no array of arrays), so `num_derefs` is 1 when
     * the deref right under the variable is an element's, else 0 (a load
     * of the whole array, or `count != array_depth`: nothing marked) */
    let Some(u) = under else { return Ok(Some((vd.var, at, 0))) };
    let Kind::Deref(ud) = sh.instr(u).kind else { unreachable!("the chain is derefs") };
    match ud.deref_type {
        DerefType::Array => {}
        /* not an element (:513-561; a member, :556-559, ends the walk):
         * nothing counted. A deref of an element of an array of
         * structures has the element first, the member after it. */
        _ => return Ok(Some((vd.var, at, 0))),
    }
    let size = var.ty.array;
    /* a constant index marks its element; any other index, or a constant
     * one past the end (`dr[0].index < dr[0].size` fails), marks them all
     * (:130-139) */
    let end = match as_const(sh, sh.src_def(sh.instr_src(u, 1))) {
        Some(c) if c < u64::from(size) => c as u32 + 1,
        _ => size,
    };
    Ok(Some((vd.var, at, end)))
}

/// The use of a sampler split out of an array of structures (from_ir/tex.rs
/// `member_of`): Mesa's variable is the structure array until
/// `gl_nir_lower_samplers_as_deref`, so the use is of its element, the one
/// the split variable's element is in: (the structure's name, one past the
/// element). None for any other deref, and for a sampler of a structure
/// that is no array.
fn split_use<'n>(sh: &Shader<'_, 'n>, deref: InstrId) -> Option<(&'n str, u32)> {
    let Kind::Deref(d) = sh.instr(deref).kind else { return None };
    let (at, element) = match d.deref_type {
        DerefType::Var => (deref, None),
        DerefType::Array => {
            (sh.def_instr(sh.src_def(sh.instr_src(deref, 0))), Some(sh.src_def(sh.instr_src(deref, 1))))
        }
        _ => return None,
    };
    let Kind::Deref(vd) = sh.instr(at).kind else { return None };
    if vd.deref_type != DerefType::Var {
        return None;
    }
    let name = sh.var(vd.var).name;
    let holder = sh.var(lower_samplers::holder_of(sh, lower_samplers::split_root(name)?)?);
    let size = holder.ty.array;
    if size == 0 {
        return None;
    }
    /* the split variable's elements in each of the structure's */
    let inner = (sh.var(vd.var).ty.array.max(1) / size).max(1);
    let end = match element.map(|e| as_const(sh, e)) {
        None => 1,
        Some(Some(c)) if c / u64::from(inner) < u64::from(size) => (c / u64::from(inner)) as u32 + 1,
        Some(_) => size,
    };
    Some((holder.name, end))
}

/// `add_var_use_shader` (:600-660) on one stage: its table, for the other
/// stage's [`update_array_sizes`] and its own.
pub fn add_var_use_shader<'n>(sh: &Shader<'_, 'n>) -> R<UniformArrays<'n>> {
    let mut t = UniformArrays { arrays: [("", 0); MAX_UNIFORM_ARRAYS], n: 0 };
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            for d in counted_derefs(sh, i).into_iter().flatten() {
                let Some((name, end)) = split_use(sh, d).or(array_use(sh, d)?.map(|(v, _, end)| (sh.var(v).name, end)))
                else {
                    continue;
                };
                match t.arrays[..t.n].iter_mut().find(|a| a.0 == name) {
                    Some(a) => a.1 = a.1.max(end),
                    None if t.n < MAX_UNIFORM_ARRAYS => {
                        t.arrays[t.n] = (name, end);
                        t.n += 1;
                    }
                    None => return refuse("more than 32 uniform arrays"),
                }
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(t)
}

/// `update_array_sizes` (:197-268) on each uniform variable of the stage
/// (`nir_foreach_gl_uniform_variable`, :1653-1660), with the stage's own
/// table `own` and the other stage's `other` (`None`: not known). A 1D
/// uniform array that no stage references up to its last element takes the
/// size of the last one referenced, and the `deref_var`s the stage's table
/// recorded of it take the new type (:259-266). The size is what
/// `st_nir_assign_uniform_locations` and `nir_lower_io` read next (each
/// uniform's dword and a load's range, `io_link::lower_uniforms`).
///
/// Not resized, as in Mesa: an array of arrays (:203-205: the type here
/// holds one level, ES 2 has none; a structure's member is no variable), an
/// array in a block, of atomic
/// counters, of subroutines, or with an initializer (:216-219: ES 2 has no
/// block, atomic counter or subroutine, and no initializer on a uniform;
/// `nir_lower_const_arrays_to_uniforms`, gl_nir_linker.c:4141-4144, which
/// makes uniforms with one, is not modelled before this point).
///
/// An array no stage references by element takes no element: Mesa makes
/// its type an unsized array (`glsl_array_type` of length 0, :258-259),
/// which the passes after it refuse.
///
/// Refused: the other stage's table not known while this stage does not
/// reference an array up to its end (the other stage may, then Mesa keeps
/// the size, or not).
pub fn update_array_sizes(sh: &mut Shader, own: &UniformArrays, other: Option<&[(&str, u32)]>) -> R<bool> {
    let mut progress = false;
    for v in (0..sh.num_vars()).map(VarId) {
        let var = *sh.var(v);
        if var.mode != mode::UNIFORM || var.ty.array == 0 {
            continue;
        }
        /* a sampler split out of a structure (from_ir/tex.rs): Mesa's
         * variable here is the structure, which is no 1D array of the
         * member (:203-206), or the array of structures, resized here
         * by its own uses and its samplers' ([`split_use`]), the split
         * variable with it below */
        if var.name.starts_with(lower_samplers::SPLIT_PREFIX) {
            continue;
        }
        let size = var.ty.array;
        /* :222-240: the largest of the stages' last bits; a stage that
         * reaches the size keeps it */
        let mine = own.as_slice().iter().find(|a| a.0 == var.name).map_or(0, |a| a.1);
        if mine == size {
            continue;
        }
        let Some(other) = other else {
            return refuse("a uniform array not referenced up to its last element, the other stage's references not known (update_array_sizes)");
        };
        let theirs = other.iter().find(|a| a.0 == var.name).map_or(0, |a| a.1);
        let max = mine.max(theirs);
        if max == size {
            continue;
        }
        /* :242-266; `num_state_slots` is a built-in's, and no built-in
         * uniform of ES 2 is an array; a size of 0 is an unsized array */
        let ty = &mut sh.var_mut(v).ty;
        ty.array = max;
        ty.unsized_array = max == 0;
        progress = true;
    }
    /* a sampler split out of an array of structures (from_ir/tex.rs
     * `member_of`): Mesa splits it after the link, an array over the length
     * its structure array has now (gl_nir_lower_samplers_as_deref.c
     * `remove_struct_derefs_prep`, :94-101, reads the resized `deref_var`)
     * and the arrays inside it, which keep theirs */
    for v in (0..sh.num_vars()).map(VarId) {
        let var = *sh.var(v);
        if var.mode != mode::UNIFORM || var.ty.array == 0 {
            continue;
        }
        let Some(holder) = lower_samplers::split_root(var.name).and_then(|root| lower_samplers::holder_of(sh, root))
        else {
            continue;
        };
        if sh.var(holder).ty.array == 0 {
            continue;
        }
        let Some((_, len)) = lower_samplers::split_member(sh, holder, var.name) else {
            return refuse("a split sampler variable of no sampler member of its structure");
        };
        if len != var.ty.array {
            sh.var_mut(v).ty.array = len;
            progress = true;
        }
    }
    if progress {
        /* the deref_list of each variable (:259-266): the `deref_var`s its
         * counted references start at take its type, resized or not */
        let mut b = sh.start_block();
        while !b.is_none() {
            let mut i = sh.block_first_instr(b);
            while !i.is_none() {
                for d in counted_derefs(sh, i).into_iter().flatten() {
                    let Some((v, at, _)) = array_use(sh, d)? else { continue };
                    let ty = sh.var(v).ty;
                    if let Kind::Deref(dr) = &mut sh.instr_mut(at).kind {
                        dr.ty = ty;
                    }
                }
                i = sh.instr_next(i);
            }
            b = sh.block_cf_tree_next(b);
        }
    }
    Ok(progress)
}

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::string::String;
    use std::vec;

    use super::super::{parse, Stage};
    use super::*;
    use crate::shaderc::online::arena::Arena;

    /// fvgtest_inner's `frag[index]` of a `vec4 frag[14]` (its fragment
    /// `ssa` print, the index's def `%2` given).
    fn text(index: &str) -> &'static str {
        let t = std::format!(
            "decl_var uniform INTERP_MODE_NONE none highp vec4[14] frag (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {{
    block b0:  // preds:
    32    %0 = deref_var &a_pos (shader_in highp vec4)
    32x4  %1 = @load_deref (%0) (access=none)
{index}    32    %3 = deref_var &frag (uniform highp vec4[14])
    32    %4 = deref_array &(*%3)[%2] (uniform highp vec4)  // &frag[%2]
    32x4  %5 = @load_deref (%4) (access=none)
    32    %6 = deref_var &gl_Position (shader_out highp vec4)
               @store_deref (%6, %5) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}}
"
        );
        std::boxed::Box::leak(t.into_boxed_str())
    }

    const SIX: &str = "    32    %2 = load_const (0x00000006 = 0.000000)\n";

    /// A stage's table, by owned names.
    type Table = std::vec::Vec<(String, u32)>;

    /// The table of `text(index)` and, after `update_array_sizes` with the
    /// other stage's `other`, the array's size and its `deref_var`'s print
    /// line, or the refusal.
    fn link(index: &str, other: Option<&[(&str, u32)]>) -> (Table, R<(u32, String)>) {
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Vertex, text(index));
        let own = add_var_use_shader(&sh).expect("the table");
        let table = own.as_slice().iter().map(|a| (String::from(a.0), a.1)).collect();
        let r = update_array_sizes(&mut sh, &own, other).map(|_| {
            let printed = parse::printed(&mut sh);
            let line = printed.lines().find(|l| l.contains("deref_var &frag")).unwrap_or("").trim();
            (sh.var(VarId(0)).ty.array, String::from(line))
        });
        (table, r)
    }

    /// fvgtest_inner: the fragment shader reads `frag[6]` and the vertex
    /// shader has no `frag`, so Mesa's link shrinks it to 7 (its print at
    /// selection has `vec4[7] frag` and a UBO range of 112 bytes); the
    /// `deref_var` takes the new type (gl_nir_link_uniforms.c:259-266).
    #[test]
    fn an_array_shrinks_to_its_last_element_read() {
        let (table, r) = link(SIX, Some(&[]));
        assert_eq!(table, [(String::from("frag"), 7)]);
        let (size, line) = r.expect("resized");
        assert_eq!(size, 7);
        assert!(line.ends_with("deref_var &frag (uniform highp vec4[7])"), "{line}");
    }

    /// The other stage's last element counts (:229-235): read to the end
    /// there, the size stays; read further than here, the array takes it.
    #[test]
    fn the_other_stage_reads_count() {
        assert_eq!(link(SIX, Some(&[("frag", 14)])).1.map(|r| r.0), Ok(14));
        assert_eq!(link(SIX, Some(&[("frag", 10)])).1.map(|r| r.0), Ok(10));
        assert_eq!(link(SIX, Some(&[("other", 14)])).1.map(|r| r.0), Ok(7));
    }

    /// An index known only at run time marks every element, as does a
    /// constant one past the end (:130-139): the size stays, whatever the
    /// other stage reads, even when it is not known.
    #[test]
    fn a_run_time_index_keeps_the_size() {
        for index in ["    32    %2 = f2i32 %1.x\n", "    32    %2 = load_const (0x0000000e = 0.000000)\n"] {
            let (table, r) = link(index, None);
            assert_eq!(table, [(String::from("frag"), 14)]);
            assert_eq!(r.map(|r| r.0), Ok(14));
        }
        assert_eq!(link("    32    %2 = load_const (0x0000000d = 0.000000)\n", None).1.map(|r| r.0), Ok(14));
    }

    /// An array of structures shrinks as any array: the element index
    /// right under the variable counts, the member after it ends the walk
    /// (gl_nir_link_uniforms.c:513-561). deqp_uniarray_struct's
    /// `structType[3]` read at `[1].m`.
    #[test]
    fn an_array_of_structures_shrinks_to_its_last_element_read() {
        const TEXT: &str = "decl_var uniform INTERP_MODE_NONE none structType[3] u (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000001 = 0.000000)
    32    %1 = deref_var &u (uniform structType[3])
    32    %2 = deref_array &(*%1)[1] (uniform structType)  // &u[1]
    32    %3 = deref_struct &%2->m (uniform vec4)  // &u[1].m
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = deref_var &gl_Position (shader_out highp vec4)
               @store_deref (%5, %4) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Vertex, TEXT);
        let own = add_var_use_shader(&sh).expect("the table");
        assert_eq!(own.as_slice(), [("u", 2)]);
        assert_eq!(update_array_sizes(&mut sh, &own, Some(&[])), Ok(true));
        assert_eq!(sh.var(VarId(0)).ty.array, 2);
        let printed = parse::printed(&mut sh);
        assert!(printed.contains("%1 = deref_var &u (uniform structType[2])"), "{printed}");
    }

    /// An array no stage references by element takes no element: an
    /// unsized array (:258-259), which `nir_lower_io` of the uniforms
    /// then refuses by name.
    #[test]
    fn an_array_no_stage_reads_by_element_becomes_unsized() {
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Vertex, text(SIX));
        assert_eq!(update_array_sizes(&mut sh, &UniformArrays::NONE, Some(&[])), Ok(true));
        let ty = sh.var(VarId(0)).ty;
        assert!(ty.is_unsized_array() && ty.array == 0);
        assert_eq!(
            super::super::io_link::lower_uniforms(&mut sh),
            Err(PassError::Refused { pass: "nir_lower_io", shape: "a uniform of an unsized array type" })
        );
    }

    /// Short of its end here and the other stage's references not known:
    /// refused by name.
    #[test]
    fn an_unknown_other_stage_is_refused() {
        assert_eq!(
            link(SIX, None).1,
            Err(PassError::Refused {
                pass: PASS,
                shape: "a uniform array not referenced up to its last element, the other stage's references not known (update_array_sizes)"
            })
        );
    }
}
