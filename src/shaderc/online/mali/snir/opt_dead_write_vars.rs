// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_dead_write_vars.c
// Upstream-Copyright: Copyright (C) 2009, 2014, 2016, 2018 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_dead_write_vars`: a store that another store overwrites before
//! anything reads it is removed. The pass is local to each block
//! (`remove_dead_write_vars_local`, :127-286), so every shape of control
//! flow is taken as Mesa takes it.
//!
//! An ES 2 shader has no calls, barriers, vertex emits, atomics, ray
//! tracing or shared memory, so of the intrinsics Mesa's walk names only
//! `load_deref`, `store_deref` and `copy_deref` occur; the end-of-program
//! rule for shared memory (:268-283) has nothing to remove. A volatile
//! access does not occur either (the translation sets no access).

use super::super::MaliError;
use super::deref::{self, cmp};
use super::{metadata, mode, BlockId, InstrId, Kind, NirIndex, NirIntrinsic, PassError, Shader};
use crate::shaderc::online::arena::AVec;

const PASS: &str = "nir_opt_dead_write_vars";

type R<T> = Result<T, PassError>;

/// `struct write_entry` (:48-53).
#[derive(Clone, Copy)]
struct WriteEntry {
    intrin: InstrId,
    mask: u32,
    dst: InstrId,
}

/// `nir_var_read_only_modes` (nir_defines.h:103-105) of an ES 2 shader.
pub const READ_ONLY_MODES: u32 = mode::SHADER_IN | mode::UNIFORM | mode::SYSTEM_VALUE | mode::MEM_UBO;

/// `util_dynarray_foreach_reverse` with `*entry = util_dynarray_pop()`:
/// the entry at `k` takes the last one's place.
fn swap_pop(w: &mut AVec<'_, WriteEntry>, k: usize) {
    let last = w.pop().expect("an entry");
    if k < w.len() {
        w[k] = last;
    }
}

/// `clear_unused_for_read` (:65-72).
fn clear_unused_for_read(sh: &Shader, w: &mut AVec<'_, WriteEntry>, src: InstrId) -> R<()> {
    let mut k = w.len();
    while k > 0 {
        k -= 1;
        if deref::compare(sh, PASS, src, w[k].dst)? & cmp::MAY_ALIAS != 0 {
            swap_pop(w, k);
        }
    }
    Ok(())
}

/// `update_unused_writes` (:74-107).
fn update_unused_writes<'a>(
    sh: &mut Shader<'_, 'a>,
    w: &mut AVec<'a, WriteEntry>,
    intrin: InstrId,
    dst: InstrId,
    mask: u32,
) -> R<bool> {
    let mut progress = false;
    let mut k = w.len();
    while k > 0 {
        k -= 1;
        if deref::compare(sh, PASS, dst, w[k].dst)? & cmp::A_CONTAINS_B != 0 {
            w[k].mask &= !mask;
            if w[k].mask == 0 {
                sh.instr_remove(w[k].intrin);
                swap_pop(w, k);
                progress = true;
            }
        }
    }
    w.push(sh.arena, WriteEntry { intrin, mask, dst }).map_err(|_| MaliError::OutOfScratch)?;
    Ok(progress)
}

fn remove_dead_write_vars_local<'a>(sh: &mut Shader<'_, 'a>, block: BlockId, w: &mut AVec<'a, WriteEntry>) -> R<bool> {
    let mut progress = false;
    while w.pop().is_some() {}
    let mut i = sh.block_first_instr(block);
    while !i.is_none() {
        let next = sh.instr_next(i);
        if let Kind::Intrinsic { op, .. } = sh.instr(i).kind {
            match op {
                NirIntrinsic::LoadDeref => {
                    let src = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 0)))?;
                    if !deref::mode_must_be(sh, src, READ_ONLY_MODES) {
                        clear_unused_for_read(sh, w, src)?;
                    }
                }
                NirIntrinsic::StoreDeref => {
                    let dst = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 0)))?;
                    let mask = sh.index(i, NirIndex::WriteMask).unwrap_or(0) as u32;
                    progress |= update_unused_writes(sh, w, i, dst, mask)?;
                }
                NirIntrinsic::CopyDeref => {
                    let dst = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 0)))?;
                    let src = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 1)))?;
                    /* Self-copy is removed. */
                    if deref::compare(sh, PASS, src, dst)? & cmp::EQUAL != 0 {
                        sh.instr_remove(i);
                        progress = true;
                    } else {
                        clear_unused_for_read(sh, w, src)?;
                        let mask = (1u32 << deref::vector_elements(deref::deref(sh, dst).ty)) - 1;
                        progress |= update_unused_writes(sh, w, i, dst, mask)?;
                    }
                }
                _ => {}
            }
        }
        i = next;
    }
    Ok(progress)
}

/// `nir_opt_dead_write_vars` (:288-322) on `main`.
pub fn opt_dead_write_vars(sh: &mut Shader) -> R<bool> {
    let mut w: AVec<WriteEntry> = AVec::new();
    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        progress |= remove_dead_write_vars_local(sh, b, &mut w)?;
        b = sh.block_cf_tree_next(b);
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    use super::super::Stage;
    use super::opt_dead_write_vars;

    /// `gl_FragColor = d; gl_FragColor = vec4(b);`: the first store goes.
    /// deqp_fmaloc_tc_2d_scalar (fragment), the 1st nir_opt_dead_write_vars
    /// of the link, cut to the two stores (its second value is a texture
    /// look-up there).
    #[test]
    fn an_overwritten_store_goes() {
        const BEFORE: &str = concat!(
            "decl_var uniform INTERP_MODE_NONE none highp vec4 d (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp float b (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)
",
            "
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &d (uniform highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
               @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32    %3 = deref_var &b (shader_in highp float)
    32    %4 = @load_deref (%3) (access=none)
    32x4  %5 = vec4 %4, %4, %4, %4
    32    %6 = deref_var &gl_FragColor (shader_out mediump vec4)
               @store_deref (%6, %5) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
"
        );
        const AFTER: &str = "
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &d (uniform highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &b (shader_in highp float)
    32    %4 = @load_deref (%3) (access=none)
    32x4  %5 = vec4 %4, %4, %4, %4
    32    %6 = deref_var &gl_FragColor (shader_out mediump vec4)
               @store_deref (%6, %5) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
        check(Stage::Fragment, BEFORE, Some(AFTER), &mut opt_dead_write_vars);
    }

    /// A store that writes only part of the earlier one's components leaves
    /// it; so does a load between the two.
    #[test]
    fn a_partial_overwrite_or_a_load_keeps_the_store() {
        const PARTIAL: &str = concat!(
            "decl_var uniform INTERP_MODE_NONE none highp vec4 d (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)
",
            "
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &d (uniform highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
               @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32x4  %3 = @load_deref (%0) (access=none)
               @store_deref (%0, %3) (wrmask=xy, access=none)
               @store_deref (%0, %2) (wrmask=zw, access=none)
               // succs: b1
    block b1:
}
"
        );
        check(Stage::Fragment, PARTIAL, None, &mut opt_dead_write_vars);
    }
}
