// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Uniforms of a structure type (#25321).
//!
//! GLSL keeps `uniform S s;` (or `uniform S s[n];`) one variable of the
//! structure type, and glsl_to_nir declares it so, in the order of the
//! source (glsl_to_nir.cpp:186, :442): `decl_var uniform S s`, no
//! precision (a structure has none, ast_to_hir.cpp
//! `select_gles_precision`). A read of a member is a dereference chain,
//! as for a local structure (aggregates.rs): the array indices'
//! `const_temp`s from the last to the first, then `deref_var`,
//! `deref_array` and `deref_struct` link by link, then `load_deref` of the
//! leaf (glsl_to_nir.cpp:2878-2929). A member is stored at 32 bits:
//! `lower_variables_visitor` gives no structure a 16-bit type
//! (lower_precision.cpp:1018-1060), so a read in a lowered tree is `f2fmp`
//! of the leaf's read (precision.rs `narrow_read`), as Mesa prints it.
//!
//! The front end's table has one row per leaf of the type (each row with
//! its array elements and a matrix's columns), the rows in the order of
//! the type's slots (reflect.rs `push_struct_members`), and its record of
//! the uniform's type (`ir::Aggregate::Uniform`, lower.rs
//! `uniform_aggregates`) maps a row to the slots of aggregates.rs, whose
//! chain is the dereference ([`super::aggregates::Holder::Uniform`]). A
//! read at a run-time index of an array of structures is a select among
//! the elements' reads, which aggregates.rs makes one dereference at that
//! index, as for a local.
//!
//! Refused by name (in vars.rs, as before): a uniform of a structure type
//! the record does not describe (a sampler member), a built-in structure
//! (`gl_DepthRange`).

use super::aggregates::{slots, Holder, Slot};
use super::*;
use crate::shaderc::online::ir::Aggregate;

/// The slots one row of a uniform of a structure type takes: its array's
/// elements times its columns.
fn row_slots(m: &Module<'_>, u: usize) -> Option<u32> {
    let d = m.uniforms.get(u)?;
    let (_, _, cols, _) = super::vars::uniform_type(d.gl_type)?;
    Some(u32::from(d.array_len.max(1)) * u32::from(cols.max(1)))
}

/// The root name of a uniform row (`s` of `s[1].a.b`).
fn root(name: &str) -> &str {
    name.split(['.', '[']).next().unwrap_or(name)
}

/// The slot of the uniform of a structure type that the block dword
/// `dword_off` is in, and the lane of its leaf it starts at.
pub(super) fn uniform_slot(m: &Module<'_>, dword_off: u16) -> Option<(Slot, u8)> {
    let (u, at) = super::vars::uniform_at(m, dword_off)?;
    for x in m.aggregates {
        let Aggregate::Uniform { first, ty } = *x else { continue };
        let f = usize::from(first);
        let name = root(m.uniforms.get(f)?.name);
        if u < f || root(m.uniforms[u].name) != name {
            continue;
        }
        /* the rows of the uniform are one run of the table, as many slots
         * as its type */
        let mut k = 0u32;
        for r in f..u {
            if root(m.uniforms[r].name) != name {
                return None;
            }
            k += row_slots(m, r)?;
        }
        let (_, _, cols, _) = super::vars::uniform_type(m.uniforms[u].gl_type)?;
        k += u32::from(at.elem) * u32::from(cols.max(1)) + u32::from(at.col);
        let total: u32 = (f..m.uniforms.len())
            .take_while(|&r| root(m.uniforms[r].name) == name)
            .map(|r| row_slots(m, r))
            .sum::<Option<u32>>()?;
        if total != slots(m, ty, 0)? || k >= total {
            return None;
        }
        return Some((Slot { holder: Holder::Uniform { first, ty }, k: u16::try_from(k).ok()? }, at.lane));
    }
    None
}

/// The precision qualifier of the leaf of a uniform of a structure type
/// the block dword `dword_off` is in: its field's own, or the default in
/// force where the structure was declared (lower.rs `aggregate_type`).
/// None for a dword of anything else, or a leaf that is no float.
pub(super) fn member_word(m: &Module<'_>, dword_off: u16) -> Option<crate::shaderc::online::ir::GlslPrecision> {
    let (s, _) = uniform_slot(m, dword_off)?;
    let Holder::Uniform { ty, .. } = s.holder else { return None };
    let (_, leaf) = super::aggregates::path(m, ty, s.k)?;
    match *m.aggregates.get(usize::from(leaf))? {
        Aggregate::Leaf { ty, word, .. } if ty.scalar == ScalarType::F32 => Some(word),
        _ => None,
    }
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The variable of the uniform of a structure type whose first row is
    /// `first`, of type `ty`: declared in the order of the source
    /// ([`Tx::declare_uniforms`]), or here.
    pub(super) fn uniform_struct_var(&mut self, first: u16, ty: u16) -> Result<VarId, PassError> {
        let f = usize::from(first);
        if let Some(&v) = self.uniforms.get(f).filter(|v| !v.is_none()) {
            return Ok(v);
        }
        let nty = self.aggregate_type(ty, false, 0)?;
        let name: &'a str = self.m.uniforms.get(f).map(|d| root(d.name)).ok_or(shape("a uniform's row"))?;
        let var = self.b.sh.var_create(Var {
            mode: mode::UNIFORM,
            ty: nty,
            precision: 0,
            location: -1,
            location_frac: 0,
            interpolation: 0,
            driver_location: 0,
            name,
        })?;
        self.uniforms[f] = var;
        Ok(var)
    }

    /// A read of a member of a uniform of a structure type that starts
    /// past its leaf's first lane (`s.v.yz`): the leaf's read, through
    /// the lanes read. None for a read of anything else; a read across
    /// two leaves is refused.
    pub(super) fn uniform_struct_lanes(&mut self, op: Op) -> Result<Option<Val>, PassError> {
        let Op::LoadUniform { dword_off, comps } = op else { return Ok(None) };
        let Some((s, lane)) = uniform_slot(self.m, dword_off) else { return Ok(None) };
        let d = self.slot_deref(s, None)?;
        let n = self.deref_comps(d);
        if lane + comps > n {
            return Err(shape("a uniform read across two members of a structure"));
        }
        let def = self.load_deref(d, n)?;
        let mut swz = [0u8; 4];
        for (k, l) in swz.iter_mut().enumerate() {
            *l = (lane + k as u8).min(n - 1);
        }
        Ok(Some(Val { def, swz }))
    }
}
