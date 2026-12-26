// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `gl_FragData` at an index chosen at run time (dEQP-GLES2
//! `shaders.fragdata.valid_uniform_index`, `valid_dynamic_index`).
//!
//! GLSL's `gl_FragData` is an array of `gl_MaxDrawBuffers` vec4s at
//! `FRAG_RESULT_DATA0` (Mesa 26.2.1 builtin_variables.cpp:1376-1377), 8 on
//! Panfrost, whatever OpenGL ES 2.0 reports. A store at a run-time index is
//! a store through `deref_array` at the index's value, which glsl_to_nir
//! evaluates first (glsl_to_nir.cpp:2916-2929); the passes from there on
//! (`nir_lower_io_vars_to_temporaries`, `nir_lower_indirect_derefs`) make
//! of it a store of each of the 8 elements, and the program blends all 8
//! render targets.
//!
//! The front end has one draw buffer and stores element 0; its origin table
//! keeps the index (`Origin::FragDataIndex`, lower.rs), a value nothing in
//! the IR reads. Here it is read once, by its store ([`indices`]), and made
//! where the store dereferences the array ([`Tx::frag_data_store`]). A
//! program all of whose stores are at constant indices keeps the one
//! element as its output (vars.rs `Tx::output_var`).
//!
//! Refused by name: an index evaluated for what it does besides
//! (`gl_FragData[i++]`: the IR does not keep its value), and an expression
//! of a form aggregates.rs `index_tree` does not take.

use super::*;

/// Panfrost's `MaxDrawBuffers` (`PIPE_MAX_COLOR_BUFS`): the elements of
/// `gl_FragData`.
pub(super) const ELEMENTS: u32 = 8;

/// The run-time index of the store `v` of `gl_FragData`: `None` for any
/// other instruction, `Some(None)` for an index whose value is not kept.
fn index_of(m: &Module<'_>, v: usize) -> Option<Option<Src>> {
    match m.origin_of(ValueId(v as u32)) {
        Some(Origin::FragDataIndex { arg }) => Some(arg.and_then(|k| m.origin_args.get(k as usize).copied())),
        _ => None,
    }
}

/// Whether a store of the module is at a run-time index, so that its
/// `gl_FragData` is the array.
pub(super) fn is_array(m: &Module<'_>) -> bool {
    (0..m.instrs.len()).any(|v| index_of(m, v).is_some())
}

/// The run-time indices: each value [`Chain::Index`] of its store, read
/// once, with the values of an expression of it; a constant the front end
/// found is made at its use.
pub(super) fn indices(m: &Module<'_>, uses: &mut [u16], chain: &mut [Chain]) -> Result<(), PassError> {
    for i in 0..m.instrs.len() {
        let Some(index) = index_of(m, i) else { continue };
        let x = index.ok_or(shape("a gl_FragData element at an index with a side effect (its value is not kept)"))?.val;
        if int_bool::is_konst(m, x) {
            continue;
        }
        let k = x.0 as usize;
        if uses.get(k) != Some(&0) || chain[k] != Chain::No {
            return Err(shape("a gl_FragData element's run-time index that is read for something else too"));
        }
        let read =
            matches!(m.def(x), Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. }))
                && m.origin_of(x) == Some(Origin::Plain);
        if !read {
            let (tree, n) = aggregates::index_tree(m, uses, chain, x)
                .ok_or(shape("a gl_FragData element's run-time index that is an expression of a form not built"))?;
            for t in &tree[..n] {
                chain[t.0 as usize] = Chain::Index(x.0);
            }
        }
        chain[k] = Chain::Index(i as u32);
        uses[k] = 1;
    }
    Ok(())
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The store `v` of `src` to `var`, the array `gl_FragData`: the
    /// index, `deref_var` and `deref_array` at the statement's start
    /// (glsl_to_nir.cpp:1918-1919 visits the left-hand side first), then
    /// the value.
    pub(super) fn frag_data_store(&mut self, v: ValueId, var: VarId, comps: u8, src: Src) -> Result<(), PassError> {
        let m = self.m;
        let index = index_of(m, v.0 as usize).flatten();
        let start = self.statement_start();
        let (deref, _) = self.at(start, |t| {
            let index = match index.map(|x| (x, m.def(x.val))) {
                None => t.index(0)?,
                Some((x, Some(Op::ConstI32(k)))) => t.index(k[usize::from(x.swizzle[0] & 3)] as u32)?,
                Some((x, _)) => t.dynamic_index(v, x)?,
            };
            let array = t.b.deref_var(var)?;
            let element = t.b.sh.deref_array_create(array, index)?;
            t.b.insert(element)?;
            Ok(t.b.sh.instr(element).def)
        })?;
        let want = self.deref_bits(deref);
        self.store_to(None, deref, want, comps, src, (1 << comps) - 1, false)
    }
}
