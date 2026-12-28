// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A uniform array's element read at a run-time index (`u[i]`, the IR's
//! [`Op::LoadUniformIdx`]), as glsl_to_nir makes it: the index's rvalue
//! evaluated first, then `deref_var` of the array, `deref_array` of the
//! element by the index and `load_deref` of the element
//! (`nir_visitor::visit(ir_dereference_array *)`, glsl_to_nir.cpp
//! :2916-2929; `nir_build_deref_array` takes the 32-bit index as it is).
//!
//! The rest is Mesa's passes on that form, already ported: `nir_lower_io`
//! of the uniform makes the offset `index * stride` in dwords, then bytes
//! (io_offset.rs [`super::super::io_offset::io_offset`], io_link.rs
//! `lower_uniforms`), and `nir_lower_uniforms_to_ubo` a `load_ubo` of block
//! 0 at that run-time offset, which the selection takes as
//! `bi_emit_load_ubo` does (select.rs): one `LD_PKA` of the element's words
//! from the block in memory.
//!
//! The IR clamps the index to the array (ir.rs `LoadUniformIdx`); Mesa
//! does not (GLSL ES 1.00 leaves an index out of range undefined, and the
//! UBO's descriptor bounds the load). The translation follows Mesa: the
//! clamp is not made.
//!
//! In the class: an array of float, int or bool scalars or vectors, a
//! variable of its own or a structure uniform's member (`s.a[i]`: the
//! chain to the member, then the `deref_array` by the index,
//! struct_uniforms.rs `Tx::member_deref`), not a built-in's. An int's
//! element is its dwords as a float's; a bool's `load_deref` is 1-bit,
//! which `nir_lower_io` makes a 32-bit load narrowed by `b2b1`
//! (nir_lower_io.c:543-549, io_link.rs `lower_uniforms`), and the front
//! end's `I2b` of the block's word is that load's (int_bool.rs
//! `bool_uniform`; tests/mali_snir_uniidx_types.rs).
//!
//! A matrix array is not a `LoadUniformIdx`: the front end reads each
//! column as a select among every element's, which aggregates.rs
//! (`uniform_select`, `Tx::uniform_column_read`) takes as the one
//! `deref_array(deref_array(var, index), col)` Mesa reads, and matrix.rs
//! takes as a matrix product's column (tests/mali_snir_uniidx_mat.rs).

/* the scope this code had in the one file: the parent's imports and items */
use super::vars::{uniform_at, uniform_type};
use super::*;

/// The vector `vec` of a matrix product that is such an element (`m * u[i]`):
/// a dereference, which lower_mat_op_to_vec reads again for each term,
/// its index with it (`get_element`'s clone, lower_mat_op_to_vec.cpp
/// :104-122). An index that is a variable is read there too; the value of
/// an expression, the same at each term, is made once.
pub(super) fn reread(m: &Module<'_>, uses: &[u16], chain: &mut [Chain], vec: ValueId) {
    let Some(&Op::LoadUniformIdx { index, .. }) = m.def(vec) else { return };
    chain[vec.0 as usize] = Chain::Inner;
    let i = index.val.0 as usize;
    let variable = matches!(
        m.def(index.val),
        Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. })
    );
    if variable && uses[i] == 1 && chain[i] == Chain::No {
        chain[i] = Chain::Inner;
    }
}

impl Tx<'_, '_, '_, '_> {
    /// The read `op` when it is a [`Op::LoadUniformIdx`]: the element of
    /// the array's variable at the index's value; `None` for any other.
    pub(super) fn uniform_index_load(&mut self, op: Op) -> Result<Option<Val>, PassError> {
        let Op::LoadUniformIdx { base_dw, index, comps, .. } = op else { return Ok(None) };
        let m = self.m;
        let (u, at) = uniform_at(m, base_dw).ok_or(shape("a uniform of a type other than float, int or bool"))?;
        let d = m.uniforms[u];
        let (_, rows, cols, base) =
            uniform_type(d.gl_type).ok_or(shape("a uniform of a type other than float, int or bool"))?;
        /* a structure uniform's member array (`s.a[i]`,
         * struct_uniforms.rs) */
        let member = d.inner <= 1 && d.name.contains('.') && !d.name.starts_with("gl_");
        if !member && (d.inner > 1 || d.name.contains('.') || d.name.starts_with("gl_")) {
            return Err(shape("a struct or built-in uniform read at a run-time index"));
        }
        if cols > 1 {
            return Err(shape("a matrix uniform array read at a run-time index"));
        }
        if d.array_len <= 1 || at.elem != 0 || at.lane != 0 || at.col != 0 || comps != rows {
            return Err(shape("a uniform read at a run-time index other than a whole element of an array"));
        }
        /* the index first (glsl_to_nir.cpp:2916-2929), one lane of it */
        let index = Src { val: index.val, swizzle: [index.swizzle[0]; 4] };
        let s = if self.chain[index.val.0 as usize] == Chain::Inner {
            /* read again for each term of a product ([`reread`]) */
            let v = self.load(*m.def(index.val).ok_or(shape("a run-time index"))?)?;
            AluSrc::swz(v.def, &[v.swz[usize::from(index.swizzle[0] & 3)]])
        } else {
            self.src(index, 1)?
        };
        let i = if self.b.sh.def(s.def).comps == 1 { s.def } else { self.swizzle(s, 1)? };
        let deref = if member {
            self.member_deref(u, Some(super::struct_uniforms::ElemIndex::Def(i)), None)?
        } else {
            let var = self.uniform_var(u, rows, cols, base)?;
            let parent = self.b.deref_var(var)?;
            let e = self.b.sh.deref_array_create(parent, i)?;
            self.b.insert(e)?;
            self.b.sh.instr(e).def
        };
        let def = self.load_deref(deref, rows)?;
        let mut swz = [0u8; 4];
        for (k, l) in swz.iter_mut().enumerate() {
            *l = (k as u8).min(rows - 1);
        }
        Ok(Some(Val { def, swz }))
    }
}
