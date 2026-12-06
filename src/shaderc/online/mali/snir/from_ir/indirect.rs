// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Indirect access (#25321): what the run-time index of aggregates.rs
//! meets inside control flow, and the helpers it shares.

use super::{shape, InstrId, PassError, Tx, Val};
use crate::shaderc::online::ir::{Module, Node, Op, ValueId};

/// The list of statements that holds the instruction `v`: `main`'s body
/// or the list of an `if`'s arm or of a loop's body, at any depth. A
/// write at a run-time index (aggregates.rs `write`) is one statement of
/// GLSL wherever it stands, and the front end puts its stores together in
/// the list the statement is in (lower.rs `store_among`).
pub(super) fn list_holding<'a>(m: &Module<'a>, v: ValueId) -> Option<&'a [Node]> {
    fn find<'a>(m: &Module<'a>, nodes: &'a [Node], v: ValueId, depth: u32) -> Option<&'a [Node]> {
        if depth > 64 {
            return None;
        }
        for n in nodes {
            match *n {
                Node::Instr(x) if x.0 == v.0 => return Some(nodes),
                Node::If { then_, else_, .. } => {
                    if let Some(l) = find(m, m.nodes_of(then_), v, depth + 1) {
                        return Some(l);
                    }
                    if let Some(l) = find(m, m.nodes_of(else_), v, depth + 1) {
                        return Some(l);
                    }
                }
                Node::Loop { body, .. } => {
                    if let Some(l) = find(m, m.nodes_of(body), v, depth + 1) {
                        return Some(l);
                    }
                }
                _ => {}
            }
        }
        None
    }
    find(m, m.nodes_of(m.body), v, 0)
}

/// The uniform a read at a run-time index (`Op::LoadUniformIdx`, lower.rs:
/// `u[i]` of a uniform array) reads, when the translation builds it: an
/// array of floats or float vectors of the source (no structure's member,
/// no built-in), read whole element by element. Else the refusal's text.
pub(in super::super) fn uniform_array(m: &Module<'_>, op: &Op) -> Result<usize, &'static str> {
    let &Op::LoadUniformIdx { base_dw, stride_dw, len, comps, .. } = op else {
        return Err("a uniform read at a run-time index");
    };
    let other = "a uniform read at a run-time index of other than an array of floats or float vectors (not built)";
    let (u, at) = super::vars::uniform_at(m, base_dw).ok_or(other)?;
    let d = m.uniforms[u];
    let Some((_, rows, 1)) = super::vars::float_type(d.gl_type) else { return Err(other) };
    let elems = u16::from(d.array_len);
    if d.array_len < 2
        || d.inner > 1
        || d.name.contains('.')
        || d.name.starts_with("gl_")
        || at.elem != 0
        || at.lane != 0
        || len != elems
        || stride_dw != d.dwords / elems
        || comps != rows
    {
        return Err(other);
    }
    Ok(u)
}

impl Tx<'_, '_, '_, '_> {
    /// `u[i]`: the index first, as glsl_to_nir evaluates an
    /// `ir_dereference_array`'s index before its array
    /// (glsl_to_nir.cpp:2916-2929), then `deref_var` of the array,
    /// `deref_array` and `load_deref` of the element. The index is the IR
    /// value the read names, made at its own place before it.
    pub(super) fn uniform_array_read(&mut self, op: Op) -> Result<Val, PassError> {
        let Op::LoadUniformIdx { index, .. } = op else { return Err(shape("a uniform read at a run-time index")) };
        let u = uniform_array(self.m, &op).map_err(shape)?;
        let d = self.m.uniforms[u];
        let (_, rows, cols, base) = super::vars::uniform_type(d.gl_type).ok_or(shape("a uniform array's type"))?;
        let s = self.src(index, 1)?;
        let k = if s.swizzle[0] == 0 && self.b.sh.def(s.def).comps == 1 { s.def } else { self.swizzle(s, 1)? };
        let var = self.uniform_var(u, rows, cols, base)?;
        let deref = self.b.deref_var(var)?;
        let i = self.b.sh.deref_array_create(deref, k)?;
        self.b.insert(i)?;
        let deref = self.b.sh.instr(i).def;
        let def = self.load_deref(deref, rows)?;
        Ok(Val { def, swz: [0, 1, 2, 3] })
    }

    /// Where the tree of `u[i]` starts: at its index's own instructions,
    /// made before it (glsl_to_nir evaluates the index first), when the
    /// read alone reads the index; an operand's tree is what a constant
    /// operand before it is read ahead of (alu.rs `Tx::alu`).
    pub(super) fn index_first(&self, op: Op) -> Option<InstrId> {
        let Op::LoadUniformIdx { index, .. } = op else { return None };
        let k = index.val.0 as usize;
        let f = *self.first.get(k)?;
        (self.uses.get(k) == Some(&1) && !f.is_none()).then_some(f)
    }
}
