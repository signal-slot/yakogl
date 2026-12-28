// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2014 Connor Abbott
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_cse.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_instr_set.c
// Upstream-Copyright: Copyright (C) 2014 Intel Corporation (nir_opt_copy_propagate.c,
//    nir_opt_dce.c, nir_opt_cse.c, nir_opt_constant_folding.c, nir.c)
// Upstream-Copyright: Copyright (C) 2014 Connor Abbott (nir_instr_set.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_cse`: an instruction equal to one met before takes its uses
//! and goes.
//!
//! Panfrost runs it next to every `nir_opt_dce` of the loops
//! (bifrost_nir.c:232, :343, :370) and in the IDVS variant loop
//! (bifrost_compile.c:4397); the GLSL linker in `gl_nir_opts`
//! (docs/notes/mali-shader-nir.md 5.1 L3, 5.4, 5.5).
//!
//! Which instructions are equal is `nir_instrs_equal` (nir_instr_set.c),
//! ported whole for the kinds the core has. Mesa keeps the instructions in
//! a hash set (`_mesa_set_search_or_add`); the set never holds two equal
//! instructions, so which one an instruction meets does not depend on the
//! hash. The hash here is ours (Mesa's hashes the defs' addresses): a
//! function of the same fields, combined the same way (a product for the
//! two sources of a commutative operation, for phi and texture sources),
//! so that equal instructions hash alike. As in Mesa, an entry keeps the
//! hash it had when it was added and a probe compares that first.
//!
//! A match must dominate the instruction (`nir_block_dominates`, from
//! [`Shader::calc_dominance`]); one that does not takes the instruction's
//! place in the set.
//!
//! Refused by name, before the shader changes: a cast or `ptr_as_array`
//! deref (the core has none of their fields), and what
//! `nir_intrinsic_can_reorder` refuses.

use super::super::MaliError;
use super::opcodes::op_is;
use super::opt_sink::intrinsic_can_reorder;
use super::{metadata, DerefType, InstrId, Kind, NirIndex, PassError, Shader};

const PASS: &str = "nir_opt_cse";

type R<T> = Result<T, PassError>;

/// `instr_can_rewrite` (nir_instr_set.c:38-87).
/// A number for a type's base type, to hash (Mesa hashes the `glsl_type`
/// pointer; only equal types must hash equal).
fn base_type_key(b: super::BaseType) -> u64 {
    use super::BaseType;
    match b {
        BaseType::Float => 0,
        BaseType::Float16 => 1,
        BaseType::Int => 2,
        BaseType::Uint => 3,
        BaseType::Bool => 4,
        BaseType::Sampler(s) => {
            5 | (s.dim as u64) << 8 | (s.array as u64) << 16 | (s.shadow as u64) << 17 | (s.sampled as u64) << 18
        }
        BaseType::Int16 => 7,
        BaseType::Uint16 => 8,
        BaseType::Struct(s) => 6 | u64::from(s.0) << 8,
    }
}

fn instr_can_rewrite(sh: &Shader, i: InstrId) -> R<bool> {
    match sh.instr(i).kind {
        Kind::Alu { .. } | Kind::Deref(_) | Kind::Tex(_) | Kind::LoadConst { .. } | Kind::Phi => Ok(true),
        Kind::Intrinsic { op, .. } => match op.name() {
            /* Derivatives, and a terminate or demote that another with the
             * same source dominates (:47-66). */
            "ddx" | "ddx_fine" | "ddx_coarse" | "ddy" | "ddy_fine" | "ddy_coarse" | "terminate" | "terminate_if"
            | "demote" | "demote_if" => Ok(true),
            _ => intrinsic_can_reorder(sh, i),
        },
        Kind::Jump { .. } | Kind::Undef => Ok(false),
    }
}

/// The hash: FNV-1a over 64-bit words.
#[derive(Clone, Copy)]
struct Hash(u64);

impl Hash {
    const START: Hash = Hash(0xcbf2_9ce4_8422_2325);

    fn add(self, v: u64) -> Hash {
        Hash((self.0 ^ v).wrapping_mul(0x0000_0100_0000_01b3))
    }
}

/// `normalized_intrinsic_const_indices` (:237-264): `fp_math_ctrl`
/// cleared, or else the `no_signed_zero` bit of the IO semantics (the low
/// bit of their second slot, `IoSemantics::pack`), since a match takes
/// those from both instructions.
fn normalized_indices(sh: &Shader, i: InstrId) -> [i32; super::MAX_CONST_INDEX] {
    let mut const_index = [0; super::MAX_CONST_INDEX];
    let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return const_index };
    let own = sh.const_indices(i);
    const_index[..own.len()].copy_from_slice(own);
    if let Some(slot) = op.slot(NirIndex::FpMathCtrl) {
        const_index[slot] = 0;
    } else if let Some(slot) = op.slot(NirIndex::IoSemantics) {
        const_index[slot + 1] &= !1;
    }
    const_index
}

/// `hash_alu_src` (:98-106).
fn hash_alu_src(sh: &Shader, h: Hash, alu: InstrId, n: u32) -> Hash {
    let s = sh.instr_src(alu, n);
    let mut h = h;
    for c in 0..sh.ssa_alu_instr_src_components(alu, n) as usize {
        h = h.add(sh.src(s).swizzle[c] as u64);
    }
    h.add(sh.src_def(s).0 as u64)
}

/// `hash_instr` (:352-382).
fn hash_instr(sh: &Shader, i: InstrId) -> u64 {
    let ins = sh.instr(i);
    let h = Hash::START;
    let h = match ins.kind {
        Kind::Alu { op, nsw, nuw, .. } => {
            /* fp_math_ctrl is not hashed (:111). */
            let d = sh.def(ins.def);
            let h = h.add(nsw as u64 | (nuw as u64) << 1).add(d.comps as u64).add(d.bits as u64).add(op as u64);
            let info = op.info();
            if info.algebraic_properties & op_is::_2SRC_COMMUTATIVE != 0 {
                let h0 = hash_alu_src(sh, h, i, 0);
                let h1 = hash_alu_src(sh, h, i, 1);
                let mut h = Hash(h0.0.wrapping_mul(h1.0));
                for n in 2..info.num_inputs as u32 {
                    h = hash_alu_src(sh, h, i, n);
                }
                h
            } else {
                (0..info.num_inputs as u32).fold(h, |h, n| hash_alu_src(sh, h, i, n))
            }
        }
        Kind::Deref(dr) => {
            let ty = dr.ty;
            let kind = match dr.deref_type {
                DerefType::Var => 0,
                DerefType::Array => 1,
                DerefType::ArrayWildcard => 2,
                DerefType::PtrAsArray => 3,
                DerefType::Struct(index) => 0x100 | index as u64,
                DerefType::Cast => 4,
            };
            let h = h
                .add(kind)
                .add(dr.modes as u64)
                .add(base_type_key(ty.base))
                .add(ty.vec as u64)
                .add(ty.cols as u64)
                .add(ty.array as u64)
                .add(ty.unsized_array as u64);
            if dr.deref_type == DerefType::Var {
                h.add(dr.var.0 as u64)
            } else {
                sh.instr_srcs(i).fold(h, |h, s| h.add(sh.src_def(s).0 as u64))
            }
        }
        Kind::LoadConst { .. } => {
            let d = sh.def(ins.def);
            sh.const_values(i).iter().fold(h.add(d.comps as u64).add(d.bits as u64), |h, &v| h.add(v))
        }
        Kind::Phi => {
            let mut p = h.add(ins.block.0 as u64).0;
            for s in sh.instr_srcs(i) {
                p = p.wrapping_mul(Hash::START.add(sh.src_def(s).0 as u64).add(sh.src(s).pred.0 as u64).0);
            }
            Hash(p)
        }
        Kind::Intrinsic { op, .. } => {
            let mut h = h.add(op as u64);
            if op.info().has_dest {
                let d = sh.def(ins.def);
                h = h.add(d.comps as u64).add(d.bits as u64);
            }
            for v in normalized_indices(sh, i) {
                h = h.add(v as u32 as u64);
            }
            sh.instr_srcs(i).fold(h, |h, s| h.add(sh.src_def(s).0 as u64))
        }
        Kind::Tex(n) => {
            let t = sh.tex(n);
            let mut h = h
                .add(t.op as u64)
                .add(sh.instr_num_srcs(i) as u64)
                .add(t.dim as u64)
                .add(t.coord_components as u64)
                .add(t.texture_index as u64)
                .add(t.sampler_index as u64)
                .add(t.backend_flags as u64);
            for o in t.tg4_offsets {
                h = h.add(o[0] as u8 as u64).add(o[1] as u8 as u64);
            }
            let mut p = h.0;
            for s in sh.instr_srcs(i) {
                p = p.wrapping_mul(Hash::START.add(sh.src_def(s).0 as u64).0);
            }
            Hash(p)
        }
        Kind::Jump { .. } | Kind::Undef => h,
    };
    h.0
}

/// `nir_alu_srcs_equal` (:570-580).
fn alu_srcs_equal(sh: &Shader, a1: InstrId, a2: InstrId, s1: u32, s2: u32) -> bool {
    let (x, y) = (sh.instr_src(a1, s1), sh.instr_src(a2, s2));
    (0..sh.ssa_alu_instr_src_components(a1, s1) as usize).all(|c| sh.src(x).swizzle[c] == sh.src(y).swizzle[c])
        && sh.src_def(x) == sh.src_def(y)
}

/// The texture fields `pack_tex` gathers (:289-300).
fn tex_small_fields_equal(a: &super::Tex, b: &super::Tex) -> bool {
    a.op == b.op
        && a.dim == b.dim
        && a.coord_components == b.coord_components
        && a.is_array == b.is_array
        && a.is_shadow == b.is_shadow
        && a.is_new_style_shadow == b.is_new_style_shadow
        && a.is_sparse == b.is_sparse
        && a.component == b.component
        && a.array_is_lowered_cube == b.array_is_lowered_cube
        && a.is_gather_implicit_lod == b.is_gather_implicit_lod
        && a.skip_helpers == b.skip_helpers
        && a.texture_non_uniform == b.texture_non_uniform
        && a.sampler_non_uniform == b.sampler_non_uniform
        && a.embedded_sampler == b.embedded_sampler
        && a.offset_non_uniform == b.offset_non_uniform
}

/// `nir_instrs_equal` (:588-808).
pub(super) fn instrs_equal(sh: &Shader, i1: InstrId, i2: InstrId) -> bool {
    let (x, y) = (sh.instr(i1), sh.instr(i2));
    match (x.kind, y.kind) {
        (Kind::Alu { op: o1, nsw: s1, nuw: u1, .. }, Kind::Alu { op: o2, nsw: s2, nuw: u2, .. }) => {
            /* fp_math_ctrl is not compared (:604). */
            if o1 != o2 || s1 != s2 || u1 != u2 {
                return false;
            }
            let (d1, d2) = (sh.def(x.def), sh.def(y.def));
            if d1.comps != d2.comps || d1.bits != d2.bits {
                return false;
            }
            let info = o1.info();
            let first = if info.algebraic_properties & op_is::_2SRC_COMMUTATIVE != 0 {
                if (!alu_srcs_equal(sh, i1, i2, 0, 0) || !alu_srcs_equal(sh, i1, i2, 1, 1))
                    && (!alu_srcs_equal(sh, i1, i2, 0, 1) || !alu_srcs_equal(sh, i1, i2, 1, 0))
                {
                    return false;
                }
                2
            } else {
                0
            };
            (first..info.num_inputs as u32).all(|n| alu_srcs_equal(sh, i1, i2, n, n))
        }
        (Kind::Deref(a), Kind::Deref(b)) => {
            if a.deref_type != b.deref_type || a.modes != b.modes || a.ty != b.ty {
                return false;
            }
            if a.deref_type == DerefType::Var {
                return a.var == b.var;
            }
            /* The parent, then an array's index; `arr.in_bounds` is not in
             * the core (false on both, as nir_build_deref_array makes it). */
            sh.instr_srcs(i1).zip(sh.instr_srcs(i2)).all(|(s, t)| sh.src_def(s) == sh.src_def(t))
        }
        (Kind::Tex(n1), Kind::Tex(n2)) => {
            let (a, b) = (sh.tex(n1), sh.tex(n2));
            if !tex_small_fields_equal(a, b) || sh.instr_num_srcs(i1) != sh.instr_num_srcs(i2) {
                return false;
            }
            if !sh
                .instr_srcs(i1)
                .zip(sh.instr_srcs(i2))
                .all(|(s, t)| sh.src(s).tex_src_type == sh.src(t).tex_src_type && sh.src_def(s) == sh.src_def(t))
            {
                return false;
            }
            a.tg4_offsets == b.tg4_offsets
                && a.texture_index == b.texture_index
                && a.sampler_index == b.sampler_index
                && a.backend_flags == b.backend_flags
        }
        (Kind::LoadConst { .. }, Kind::LoadConst { .. }) => {
            let (d1, d2) = (sh.def(x.def), sh.def(y.def));
            /* A 1-bit value is held as 0 or 1, so the values compare as
             * `.b` does. */
            d1.comps == d2.comps && d1.bits == d2.bits && sh.const_values(i1) == sh.const_values(i2)
        }
        (Kind::Phi, Kind::Phi) => {
            if x.block != y.block {
                return false;
            }
            let (d1, d2) = (sh.def(x.def), sh.def(y.def));
            if d1.comps != d2.comps || d1.bits != d2.bits {
                return false;
            }
            sh.instr_srcs(i1).all(|s| match sh.instr_srcs(i2).find(|&t| sh.src(t).pred == sh.src(s).pred) {
                Some(t) => sh.src_def(s) == sh.src_def(t),
                None => true,
            })
        }
        (Kind::Intrinsic { op: o1, num_components: n1, .. }, Kind::Intrinsic { op: o2, num_components: n2, .. }) => {
            if o1 != o2 || n1 != n2 {
                return false;
            }
            if o1.info().has_dest {
                let (d1, d2) = (sh.def(x.def), sh.def(y.def));
                if d1.comps != d2.comps || d1.bits != d2.bits {
                    return false;
                }
            }
            if !sh.instr_srcs(i1).zip(sh.instr_srcs(i2)).all(|(s, t)| sh.src_def(s) == sh.src_def(t)) {
                return false;
            }
            normalized_indices(sh, i1) == normalized_indices(sh, i2)
        }
        _ => false,
    }
}

/// The instruction set: open addressing in the scratch arena, an entry
/// with the hash it was added with.
struct InstrSet<'b> {
    entries: &'b mut [(InstrId, u64)],
}

impl InstrSet<'_> {
    /// `_mesa_set_search_or_add`: the equal instruction already in the set,
    /// or `i` once added.
    fn search_or_add(&mut self, sh: &Shader, i: InstrId) -> (InstrId, usize) {
        let h = hash_instr(sh, i);
        let mask = self.entries.len() - 1;
        let mut k = h as usize & mask;
        loop {
            let (e, eh) = self.entries[k];
            if e.is_none() {
                self.entries[k] = (i, h);
                return (i, k);
            }
            if eh == h && instrs_equal(sh, e, i) {
                return (e, k);
            }
            k = (k + 1) & mask;
        }
    }
}

/// `nir_instr_set_add_or_rewrite` (:828-877) with nir_opt_cse's
/// `dominates` (nir_opt_cse.c:72-76, [`Shader::block_dominates`]):
/// a match that dominates `i` takes `i`'s uses and the union of the flags
/// that do not decide equality; one that does not is replaced in the set
/// by `i`.
fn add_or_rewrite(sh: &mut Shader, set: &mut InstrSet, i: InstrId) -> R<bool> {
    if !instr_can_rewrite(sh, i)? {
        return Ok(false);
    }
    let (found, slot) = set.search_or_add(sh, i);
    if found == i {
        return Ok(false);
    }
    if !sh.block_dominates(sh.instr(found).block, sh.instr(i).block) {
        set.entries[slot].0 = i;
        return Ok(false);
    }
    match (sh.instr(i).kind, sh.instr(found).kind) {
        (Kind::Alu { fp_math_ctrl: f, .. }, Kind::Alu { .. }) => {
            if let Kind::Alu { ref mut fp_math_ctrl, .. } = sh.instr_mut(found).kind {
                *fp_math_ctrl |= f;
            }
        }
        (Kind::Intrinsic { .. }, Kind::Intrinsic { .. }) => {
            if let Some(io) = sh.io_semantics(i) {
                if !io.no_signed_zero {
                    let mut m = sh.io_semantics(found).unwrap_or(io);
                    m.no_signed_zero = false;
                    sh.set_io_semantics(found, m);
                }
            } else if let Some(f) = sh.index(i, NirIndex::FpMathCtrl) {
                let m = sh.index(found, NirIndex::FpMathCtrl).unwrap_or(0);
                sh.set_index(found, NirIndex::FpMathCtrl, m | f);
            }
        }
        _ => {}
    }
    let (def, new_def) = (sh.instr(i).def, sh.instr(found).def);
    if !def.is_none() {
        sh.def_rewrite_uses(def, new_def);
    }
    Ok(true)
}

/// `nir_opt_cse` (nir_opt_cse.c:79-115): true when an instruction went.
pub fn opt_cse(sh: &mut Shader) -> R<bool> {
    sh.calc_dominance();
    let mut n = 0usize;
    let mut block = sh.start_block();
    while !block.is_none() {
        for i in sh.block_instrs(block) {
            if let Kind::Deref(dr) = sh.instr(i).kind {
                if matches!(dr.deref_type, DerefType::Cast | DerefType::PtrAsArray) {
                    return Err(PassError::Refused { pass: PASS, shape: "a cast or ptr_as_array deref" });
                }
            }
            /* intrinsic_can_reorder's refusal, before any change. */
            instr_can_rewrite(sh, i)?;
            n += 1;
        }
        block = sh.block_cf_tree_next(block);
    }
    let cap = (2 * n + 2).next_power_of_two();
    let entries = sh.arena.alloc_filled(cap, (InstrId::NONE, 0u64)).map_err(|_| MaliError::OutOfScratch)?;
    let mut set = InstrSet { entries };
    let mut progress = false;
    let mut block = sh.start_block();
    while !block.is_none() {
        let mut i = sh.block_first_instr(block);
        while !i.is_none() {
            let next = sh.instr_next(i);
            if add_or_rewrite(sh, &mut set, i)? {
                progress = true;
                sh.instr_remove(i);
            }
            i = next;
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}

#[cfg(test)]
mod tests {
    use super::super::parse::{check, run};
    use super::super::{PassError, Stage};
    use super::opt_cse;

    /// `a.x * b.y` and `b.y * a.x` are one `fmul` (the two sources of a
    /// commutative operation match either way), after the derefs and loads
    /// they read are one. Mesa's NIR before and after the 1st nir_opt_cse
    /// of the vertex shader
    /// `attribute vec4 a; attribute vec4 b;
    /// void main() { gl_Position = vec4(a.x * b.y, b.y * a.x, 0.0, 1.0); }`
    /// (drm_shim_ref.sh run, NIR_DEBUG=print_vs, no committed pair).
    #[test]
    fn commuted_sources_are_equal() {
        check(Stage::Vertex, COMMUTED_BEFORE, Some(COMMUTED_AFTER), &mut opt_cse);
    }

    /// Two equal constants (their printed float note differs, their bits
    /// do not) are one; the `load_ubo` reads it twice.
    /// deqp_unitype_fshighp_color (fragment), the 5th nir_opt_cse.
    #[test]
    fn equal_constants_are_one() {
        check(Stage::Fragment, UNITYPE_BEFORE, Some(UNITYPE_AFTER), &mut opt_cse);
    }

    /// A deref, a load and a conversion equal to earlier ones go in a
    /// chain. gm2_fsop_8 (fragment), the 1st nir_opt_cse.
    #[test]
    fn a_chain_of_equal_instructions_goes() {
        check(Stage::Fragment, FSOP_BEFORE, Some(FSOP_AFTER), &mut opt_cse);
    }

    /// No two equal instructions: no progress, as Mesa printed no NIR after
    /// the 1st nir_opt_cse of chain_min_mulone (fragment).
    #[test]
    fn unequal_instructions_stay() {
        check(Stage::Fragment, MULONE_SAME, None, &mut opt_cse);
    }

    /// Across the IDVS `if`: the constant 0 before the `if` takes the uses
    /// of an equal one after it in the same block, and the constant inside
    /// the `if` stays (its block is dominated, the 64-bit one is another
    /// value). deqp_ctrlflow_vs_varying_one_side (vertex), the nir_opt_cse
    /// of `bi_optimize_loop` in `bifrost_postprocess_nir`, cut to the
    /// position's last store.
    #[test]
    fn a_constant_before_the_if_takes_its_equals() {
        check(Stage::Vertex, IF_BEFORE, Some(IF_AFTER), &mut opt_cse);
    }

    /// A `load_deref` of a system value answers `nir_intrinsic_can_reorder`
    /// for its intrinsic (`load_frag_coord` may be reordered), and the two
    /// equal `f2fmp`s of it are one. alu_deriv (fragment), the 1st
    /// nir_opt_cse, cut to gl_FragCoord's two conversions.
    const FRAG_COORD_BEFORE: &str = r"decl_var system INTERP_MODE_NONE none mediump vec4 gl_FragCoord (SYSTEM_VALUE_FRAG_COORD)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragCoord (system mediump vec4)
    32x4  %1 = @load_deref (%0) (access=none)
    16x4  %2 = f2fmp %1
    32    %3 = f2f32 %2.x
    16x4  %4 = f2fmp %1
    32    %5 = f2f32 %4.y
    32    %6 = fadd %3, %5
               // succs: b1
    block b1:
}
";
    const FRAG_COORD_AFTER: &str = r"decl_var system INTERP_MODE_NONE none mediump vec4 gl_FragCoord (SYSTEM_VALUE_FRAG_COORD)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragCoord (system mediump vec4)
    32x4  %1 = @load_deref (%0) (access=none)
    16x4  %2 = f2fmp %1
    32    %3 = f2f32 %2.x
    32    %4 = f2f32 %2.y
    32    %5 = fadd %3, %4
               // succs: b1
    block b1:
}
";

    #[test]
    fn a_system_value_load_deref_answers_for_its_intrinsic() {
        check(Stage::Fragment, FRAG_COORD_BEFORE, Some(FRAG_COORD_AFTER), &mut opt_cse);
    }

    /// gl_DrawID's intrinsic is not in the generated table, so its flags
    /// are not known: refused (a hand-made shader; the refusal comes before
    /// any change).
    #[test]
    fn a_system_value_outside_the_table_is_refused() {
        const SYSVAL: &str = r"decl_var system INTERP_MODE_NONE none int gl_DrawID (SYSTEM_VALUE_DRAW_ID)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_DrawID (system int)
    32    %1 = @load_deref (%0) (access=none)
               // succs: b1
    block b1:
}
";
        assert_eq!(
            run(Stage::Vertex, SYSVAL, &mut opt_cse),
            Err(PassError::Refused {
                pass: "nir_intrinsic_can_reorder",
                shape: "a load_deref of a system value whose load intrinsic is not in the generated table",
            })
        );
    }

    const COMMUTED_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 b (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %1 = deref_var &a (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &b (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = fmul %2.x, %4.y
    32     %6 = deref_var &b (shader_in highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32     %8 = deref_var &a (shader_in highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    32    %10 = fmul %7.y, %9.x
    32    %11 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %12 = vec4 %5, %10, %0 (0x0, 0x3f800000).x, %0 (0x0, 0x3f800000).y
                @store_deref (%11, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
    const COMMUTED_AFTER: &str = r"impl main {
    block b0:  // preds:
    32x2  %0 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32    %1 = deref_var &a (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &b (shader_in highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32    %5 = fmul %2.x, %4.y
    32    %6 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %7 = vec4 %5, %5, %0 (0x0, 0x3f800000).x, %0 (0x0, 0x3f800000).y
               @store_deref (%6, %7) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
    const UNITYPE_BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000 = 0.000000)
    32    %1 = load_const (0x00000000)
    32x4  %2 = @load_ubo (%0 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=16)
    32    %3 = deref_var &gl_FragColor (shader_out mediump vec4)
               @store_deref (%3, %2) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
    const UNITYPE_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32x4  %1 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=16)
    32    %2 = deref_var &gl_FragColor (shader_out mediump vec4)
               @store_deref (%2, %1) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
    const FSOP_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none mediump vec2 uv (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3f800000 = 1.000000)
    32     %1 = deref_var &uv (shader_in mediump vec2)
    32x2   %2 = @load_deref (%1) (access=none)
    16x2   %3 = f2fmp %2
    32     %4 = deref_var &uv (shader_in mediump vec2)
    32x2   %5 = @load_deref (%4) (access=none)
    16x2   %6 = f2fmp %5
    16     %7 = fmul %3.x, %6.y
    16     %8 = f2fmp %0 (1.000000)
    32     %9 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %10 = vec4 %7, %7, %7, %8
    32x4  %11 = f2f32 %10
                @store_deref (%9, %11) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
    const FSOP_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x3f800000 = 1.000000)
    32    %1 = deref_var &uv (shader_in mediump vec2)
    32x2  %2 = @load_deref (%1) (access=none)
    16x2  %3 = f2fmp %2
    16    %4 = fmul %3.x, %3.y
    16    %5 = f2fmp %0 (1.000000)
    32    %6 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %7 = vec4 %4, %4, %4, %5
    32x4  %8 = f2f32 %7
               @store_deref (%6, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
    const MULONE_SAME: &str = r"decl_var uniform INTERP_MODE_NONE none highp float u_x (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x3  %0 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32    %1 = load_const (0x3f800000 = 1.000000)
    32    %2 = deref_var &u_x (uniform highp float)
    32    %3 = @load_deref (%2) (access=none)
    32    %4 = fmul %3, %1 (1.000000)
    32    %5 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %6 = vec4 %4, %0 (0x0, 0x0, 0x3f800000).x, %0 (0x0, 0x0, 0x3f800000).y, %0 (0x0, 0x0, 0x3f800000).z
               @store_deref (%5, %6) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
    const IF_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 dEQP_Position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // dEQP_Position
    32     %2 = @load_shader_output_pan
    32     %3 = load_const (0x00000001)
    32     %4 = iand %2, %3 (0x1)
    32     %5 = load_const (0x00000000)
    1      %6 = ine %4, %5 (0x0)
                // succs: b1 b2
    if %6 {
        block b1:   // preds: b0
        32     %7 = @load_idvs_output_buf_index_pan
        32     %8 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2   %9 = @lea_buf_pan (%8 (0x3d000000), %7)
        64    %10 = pack_64_2x32 %9
        64    %11 = load_const (0x0000000000000000)
        64    %12 = iadd %10, %11 (0x0)
                    @store_global (%1, %12) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";

    const IF_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // dEQP_Position
    32     %2 = @load_shader_output_pan
    32     %3 = load_const (0x00000001)
    32     %4 = iand %2, %3 (0x1)
    1      %5 = ine %4, %0 (0x0)
                // succs: b1 b2
    if %5 {
        block b1:   // preds: b0
        32     %6 = @load_idvs_output_buf_index_pan
        32     %7 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2   %8 = @lea_buf_pan (%7 (0x3d000000), %6)
        64     %9 = pack_64_2x32 %8
        64    %10 = load_const (0x0000000000000000)
        64    %11 = iadd %9, %10 (0x0)
                    @store_global (%1, %11) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
}
