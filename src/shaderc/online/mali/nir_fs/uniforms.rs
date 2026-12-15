// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Uniform reads and the zero and unit products of the walk.

use super::*;

/// The uniform of the block that holds front-end dword `dword`, and the
/// components it takes in Mesa's packed block (`PackedDriverUniformStorage`,
/// select.rs [`UboLayout`]): a float, vec2, vec3, vec4 or mat4 as the
/// vertex stage reads it (`nir::uniform_of`), or an array of float, vec2,
/// vec3 or vec4 (femtovg's `frag[14]`, case108_uniidx's `u_arr[4]`,
/// deqp_uniarray_*: the front end's `dwords`, each element's place in
/// Mesa's block is [`nir::array_element`]'s). Any other array has no
/// reference yet ([`MaliError::UniformArray`]).
pub fn uniform_extent<'m>(m: &Module<'m>, dword: u16) -> Result<(&'m ir::UniformDecl<'m>, u16), MaliError> {
    /* a matrix array of a fragment shader: its elements' columns one
     * after the other ([`super::super::select::UboLayout::fs16`],
     * deqp_fsunif_arr_mat4); the vertex stage's walk refuses it
     * ([`nir::uniform_of`]) */
    if let Some(u) = m.uniforms.iter().find(|u| {
        u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK
            && dword >= u.dword_off
            && dword < u.dword_off + u.dwords.max(1)
            && u.array_len > 1
            && nir::matrix_cols(u.gl_type).is_some()
    }) {
        return Ok((u, u.dwords));
    }
    nir::uniform_of(m, dword)
}

/// The `load_ubo` Mesa makes for a read at front-end dword `dword` of a
/// highp fragment shader: (its first dword, its components). A vector is
/// loaded whole, a mat4 by its column, a vec4 array by its element
/// (`frag[6]` is one four-component load at its element's offset: the
/// constant index folds into the deref's offset, nir_lower_io); the lanes
/// NIR shrinks away are taken off at the selection ([`shrink_uniforms`]).
pub(super) fn uniform_load(m: &Module<'_>, dword: u16) -> Result<(u16, u16), MaliError> {
    let (u, total) = uniform_extent(m, dword)?;
    /* an array's element ([`nir::element_load`]) */
    if let Some(load) = nir::element_load(u, dword) {
        return Ok(load);
    }
    /* a mat3: a column of its own, three words at the front end's
     * column stride of four, as the block lays it ([`UboLayout`]'s
     * `push_uniform`: one row a column); its packed nine words are no
     * front-end range (deqp_arithres_matdiv_hp_mat3_float's
     * `u_in0[2]` at dword 8: `FADD.f32 r1, u5.w0, r1^`) */
    if let (Some((_, rows, stride)), 1) = (nir::matrix_cols(u.gl_type), u.array_len.max(1)) {
        if stride != rows {
            return Ok((u.dword_off + (dword - u.dword_off) / stride * stride, rows));
        }
    }
    Ok(if total == 16 { (u.dword_off + (dword - u.dword_off) / 4 * 4, 4) } else { (u.dword_off, total) })
}

/// Lane `i` of IR source `s` is a 0.0 the pair walk folded from a product
/// of a value with 0.0, or a sum of such products of one value: Some(the
/// value), the `a` of `fmul(a, 0.0)` that the link's vector factoring still
/// sees (nir_opt_algebraic.py:246 runs on the vec4 operations before the
/// mediump split).
pub(super) fn zero_product(
    f: &Fs<'_>,
    m: &Module<'_>,
    vals: &[[Val; 4]],
    s: ir::Src,
    i: usize,
    depth: u8,
) -> Option<Val> {
    let c = s.swizzle[i] as usize & 3;
    let at = |s: ir::Src, c: usize| vals.get(s.val.0 as usize).map_or(Val::Undef, |v| v[s.swizzle[c] as usize & 3]);
    let zero = |v: Val| matches!(v, Val::Const(0 | F32_NEG_ZERO));
    let v = vals.get(s.val.0 as usize)?[c];
    /* a zero product the walk kept (`fmul(a, 0.0)` in a pair with another
     * constant) */
    if let Some((Alu::Fmul, [p, q, _])) = f.alu_of(v) {
        return match (p, q) {
            (z, p) | (p, z) if zero(z) && matches!(p, Val::Lane(..)) => Some(p),
            _ => None,
        };
    }
    if depth > 8 || !zero(v) {
        return None;
    }
    match m.def(s.val)? {
        /* a local's lane: the last whole store before the read, in a body
         * without control flow (the matrix `res` of the constmat cases) */
        ir::Op::LoadLocal { local, index: None, .. } => {
            if m.nodes.iter().any(|nd| matches!(nd, Node::If { .. } | Node::Loop { .. })) {
                return None;
            }
            let st = (0..s.val.0 as usize).rev().find_map(|j| match m.instrs[j] {
                ir::Op::StoreLocal { local: l, index, src, write_mask } if l == *local => {
                    Some((index, src, write_mask))
                }
                _ => None,
            })?;
            let (None, src, mask) = st else { return None };
            if mask >> c & 1 == 0 {
                return None;
            }
            let mut sw = [0u8; 4];
            sw[0] = src.swizzle[c];
            zero_product(f, m, vals, ir::Src { val: src.val, swizzle: sw }, 0, depth + 1)
        }
        ir::Op::Alu(AluOp::Fmul, zs) => match (at(zs[0], c), at(zs[1], c)) {
            (z, p) | (p, z) if zero(z) && matches!(p, Val::Lane(..)) => Some(p),
            _ => None,
        },
        ir::Op::Alu(AluOp::Fadd, zs) => {
            let p = zero_product(f, m, vals, zs[0], c, depth + 1)?;
            (zero_product(f, m, vals, zs[1], c, depth + 1)? == p).then_some(p)
        }
        _ => None,
    }
}

/// Lane `i` of IR source `s` is a value `a` the pair walk folded from its
/// product with 1.0, or from the sum of that product and products of `a`
/// with 0.0 ([`zero_product`]): Some(`a`), the `a` of `fmul(a, 1.0)` that
/// the link's vector factoring still sees, as [`zero_product`]'s.
pub(super) fn unit_product(
    f: &Fs<'_>,
    m: &Module<'_>,
    vals: &[[Val; 4]],
    s: ir::Src,
    i: usize,
    depth: u8,
) -> Option<Val> {
    let c = s.swizzle[i] as usize & 3;
    let at = |s: ir::Src, c: usize| vals.get(s.val.0 as usize).map_or(Val::Undef, |v| v[s.swizzle[c] as usize & 3]);
    let v = vals.get(s.val.0 as usize)?[c];
    /* a product by 1.0 the walk kept (a lane of a vector product) */
    if let Some((Alu::Fmul, [p, q, _])) = f.alu_of(v) {
        return match (p, q) {
            (Val::Const(F32_ONE), p) | (p, Val::Const(F32_ONE)) if matches!(p, Val::Lane(..)) => Some(p),
            _ => None,
        };
    }
    if depth > 8 || !matches!(v, Val::Lane(..)) {
        return None;
    }
    match m.def(s.val)? {
        ir::Op::LoadLocal { local, index: None, .. } => {
            if m.nodes.iter().any(|nd| matches!(nd, Node::If { .. } | Node::Loop { .. })) {
                return None;
            }
            let st = (0..s.val.0 as usize).rev().find_map(|j| match m.instrs[j] {
                ir::Op::StoreLocal { local: l, index, src, write_mask } if l == *local => {
                    Some((index, src, write_mask))
                }
                _ => None,
            })?;
            let (None, src, mask) = st else { return None };
            if mask >> c & 1 == 0 {
                return None;
            }
            let mut sw = [0u8; 4];
            sw[0] = src.swizzle[c];
            unit_product(f, m, vals, ir::Src { val: src.val, swizzle: sw }, 0, depth + 1)
        }
        ir::Op::Alu(AluOp::Fmul, zs) => match (at(zs[0], c), at(zs[1], c)) {
            (Val::Const(F32_ONE), p) | (p, Val::Const(F32_ONE)) if matches!(p, Val::Lane(..)) => Some(p),
            _ => None,
        },
        ir::Op::Alu(AluOp::Fadd, zs) => {
            let unit = |k: usize| unit_product(f, m, vals, zs[k], c, depth + 1);
            let zero = |k: usize| zero_product(f, m, vals, zs[k], c, depth + 1);
            match (unit(0), zero(1), zero(0), unit(1)) {
                (Some(p), Some(q), ..) | (.., Some(q), Some(p)) if p == q => Some(p),
                _ => None,
            }
        }
        _ => None,
    }
}
