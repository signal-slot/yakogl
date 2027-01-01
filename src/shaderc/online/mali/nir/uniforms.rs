// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Uniforms: the one a dword falls in, arrays, matrices, fp16 uniforms and
//! indexed reads.

use super::*;

/// The uniform a front-end dword falls in, and its component count in
/// Mesa's packed block (one dword per component, `PackedDriverUniformStorage`):
/// the types the back end takes.
pub fn uniform_of<'m>(m: &Module<'m>, dword: u16) -> Result<(&'m ir::UniformDecl<'m>, u16), MaliError> {
    uniform_of_stage(m, dword, false)
}

/// [`uniform_of`] for the vertex stage (`vertex`), which also takes a
/// square matrix array, each column a load of its own ([`matrix_array`]).
pub fn uniform_of_stage<'m>(
    m: &Module<'m>,
    dword: u16,
    vertex: bool,
) -> Result<(&'m ir::UniformDecl<'m>, u16), MaliError> {
    let u = m
        .uniforms
        .iter()
        .find(|u| {
            u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK
                && dword >= u.dword_off
                && dword < u.dword_off + u.dwords.max(1)
        })
        .ok_or(MaliError::Defect(Defect::IrIndex))?;
    /* the walks of the front end's IR take square matrices alone: a
     * program with another is the shader NIR path's */
    if matrix_layout(u.gl_type).is_some() && matrix_cols(u.gl_type).is_none() {
        return Err(MaliError::UniformType);
    }
    if u.array_len > 1 {
        /* a float, vec2, vec3 or vec4 array, read element by element
         * ([`array_element`]; gl_test cases 149 and 150's shape,
         * uniarray_vsconst, deqp_uniarray_*_const_vs) */
        if array_element(u).is_some() || (vertex && matrix_array(u).is_some()) {
            return Ok((u, u.dwords));
        }
        return Err(MaliError::UniformArray);
    }
    let comps = match u.gl_type as u32 {
        GL_FLOAT => 1,
        GL_FLOAT_VEC2 => 2,
        GL_FLOAT_VEC3 => 3,
        GL_FLOAT_VEC4 => 4,
        GL_FLOAT_MAT4 => 16,
        /* a mat2 or mat3: Mesa's packed columns, no padding (4 and 9 words,
         * `glsl_count_dword_slots`; vsmat2_highp, vsmat3_highp), each
         * column its own load ([`matrix_cols`]) */
        GL_FLOAT_MAT2 => 4,
        GL_FLOAT_MAT3 => 9,
        /* a bvec's lanes are 32-bit words, as a bool's (vsbvec3) */
        GL_BOOL_VEC2 => 2,
        GL_BOOL_VEC3 => 3,
        GL_BOOL_VEC4 => 4,
        /* an int or a bool is one 32-bit word a component, raw bits
         * (docs/notes/mali-int-uniforms.md: Mesa's packed block, a word
         * per component; intuni_ishr's `ivec2 v` at `u2.w0`, `u2.w1`) */
        GL_INT | GL_UNSIGNED_INT | GL_BOOL => 1,
        GL_INT_VEC2 | GL_UNSIGNED_INT_VEC2 => 2,
        GL_INT_VEC3 | GL_UNSIGNED_INT_VEC3 => 3,
        /* intuni_intrt's `uvec4 u_v`, `.xyz` at `u2.w0` to `u3.w0` */
        GL_INT_VEC4 | GL_UNSIGNED_INT_VEC4 => 4,
        _ => return Err(MaliError::UniformType),
    };
    Ok((u, comps))
}

/// The element of a float, vec2, vec3 or vec4 array uniform `u`: (its
/// front-end dword stride, its components). The front end strides an
/// element to the alignment of its vector (reflect.rs `type_layout`: a vec3
/// takes 4 dwords); Mesa's block does not, and a mediump array is fp16
/// there, each element from a word of its own (docs/notes/mali-deqp-uniarray.md
/// sections 3 and 7: `u_arr[k]` of a `mediump float` at byte 4k, of a vec2
/// at 4k, of a vec3 and a vec4 at 8k; a struct member's array fp32, one word
/// a component, nothing aligned). None: not an array of those.
pub(in super::super) fn array_element(u: &ir::UniformDecl<'_>) -> Option<(u16, u16)> {
    if u.array_len <= 1 {
        return None;
    }
    let (stride, comps) = match u.gl_type as u32 {
        GL_FLOAT => (1, 1),
        GL_FLOAT_VEC2 => (2, 2),
        GL_FLOAT_VEC3 => (4, 3),
        GL_FLOAT_VEC4 => (4, 4),
        /* an int or bool array: fp32 words, one a component, an element
         * at the vector's stride as a float array's (deqp_unif2_arr_int_array,
         * arr_bool_array: `u5.w1`, `u6.w0`, `u6.w1` each loaded alone;
         * Mesa narrows no integer, docs/notes/mali-unif2-lowering.md 6
         * step 3) */
        GL_INT | GL_UNSIGNED_INT | GL_BOOL => (1, 1),
        GL_INT_VEC2 | GL_UNSIGNED_INT_VEC2 | GL_BOOL_VEC2 => (2, 2),
        GL_INT_VEC3 | GL_UNSIGNED_INT_VEC3 | GL_BOOL_VEC3 => (4, 3),
        GL_INT_VEC4 | GL_UNSIGNED_INT_VEC4 | GL_BOOL_VEC4 => (4, 4),
        _ => return None,
    };
    /* in 32 bits: the products of an array that does not have this shape
     * can pass a u16 */
    let (n, dwords) = (u32::from(u.array_len), u32::from(u.dwords));
    let (s, c) = (u32::from(stride), u32::from(comps));
    (dwords == s * n || dwords == s * (n - 1) + c).then_some((stride, comps))
}

/// The load Mesa makes of front-end dword `dword` of array `u`
/// ([`array_element`]): its element's first dword and its components.
pub(in super::super) fn element_load(u: &ir::UniformDecl<'_>, dword: u16) -> Option<(u16, u16)> {
    let (stride, comps) = array_element(u)?;
    Some((u.dword_off + (dword - u.dword_off) / stride * stride, comps))
}

/// A square float matrix's (columns, rows, front-end column stride): the
/// front end strides a column to the alignment of a vector of its rows
/// (reflect.rs `type_layout`: a mat2 column 2 dwords, a mat3's 4), Mesa's
/// packed block does not ([`select::UboLayout`] lays one row a column).
pub(in super::super) fn matrix_cols(gl_type: u16) -> Option<(u16, u16, u16)> {
    match gl_type as u32 {
        GL_FLOAT_MAT2 => Some((2, 2, 2)),
        GL_FLOAT_MAT3 => Some((3, 3, 4)),
        GL_FLOAT_MAT4 => Some((4, 4, 4)),
        _ => None,
    }
}

/// The components uniform `u` takes in Mesa's packed block, of the types
/// the shader NIR path declares: [`uniform_of_stage`]'s, and every float
/// matrix (a mat2x3's 6 words, `glsl_count_dword_slots`).
#[cfg(any(test, feature = "host-test", mali_snir))]
pub(in super::super) fn block_extent(m: &Module<'_>, u: &ir::UniformDecl<'_>) -> Result<u16, MaliError> {
    match matrix_layout(u.gl_type) {
        Some(_) if u.array_len > 1 => Ok(u.dwords),
        Some((cols, rows, _)) => Ok(cols * rows),
        None => super::super::nir_fs::uniform_extent(m, u.dword_off).map(|(_, comps)| comps),
    }
}

/// [`matrix_cols`] of every float matrix type: matCxR is C columns of R
/// rows.
pub(in super::super) fn matrix_layout(gl_type: u16) -> Option<(u16, u16, u16)> {
    match gl_type as u32 {
        GL_FLOAT_MAT2x3 => Some((2, 3, 4)),
        GL_FLOAT_MAT2x4 => Some((2, 4, 4)),
        GL_FLOAT_MAT3x2 => Some((3, 2, 2)),
        GL_FLOAT_MAT3x4 => Some((3, 4, 4)),
        GL_FLOAT_MAT4x2 => Some((4, 2, 2)),
        GL_FLOAT_MAT4x3 => Some((4, 3, 4)),
        _ => matrix_cols(gl_type),
    }
}

/// A float matrix array's (columns, rows, front-end column stride,
/// front-end element stride): the front end lays an element's columns as a
/// matrix's ([`matrix_layout`]) and the elements one after another, the last
/// one cut after its last row (reflect.rs `type_layout`). Mesa's block
/// holds a plain mediump one as fp16 halves, a column from a word of its
/// own (a mat2 element two words, a mat3 six, a mat4 eight:
/// deqp_vsuarr_init_mat4's 24 words, FAU 11 to 34), each column its own
/// load (the element's offset is no constant to
/// `nir_lower_uniforms_to_ubo`). None: not such an array.
pub(in super::super) fn matrix_array(u: &ir::UniformDecl<'_>) -> Option<(u16, u16, u16, u16)> {
    if u.array_len <= 1 {
        return None;
    }
    let (cols, rows, stride) = matrix_layout(u.gl_type)?;
    let elem = cols * stride;
    /* in 32 bits, as [`array_element`] */
    let (n, dwords, e) = (u32::from(u.array_len), u32::from(u.dwords), u32::from(elem));
    (dwords == e * n || dwords == e * (n - 1) + u32::from((cols - 1) * stride + rows))
        .then_some((cols, rows, stride, elem))
}

/// Uniform `u` of a vertex shader is an fp16 uniform: a float, vec2, vec3,
/// vec4 or mat4 that is no array, declared mediump or lowp (`fp16` names
/// those). `lower_variables_visitor::visit(ir_variable)`
/// (lower_precision.cpp:1023-1060) retypes it to 16 bits when the stage
/// has `fp16_const_buffers`, which panfrost sets for every stage from v6
/// (pan_screen.c:588); the block holds it as halves, two a word
/// ([`select::UboLayout::vs`]). A struct's member stays fp32 there (the
/// base type must be a float; mod.rs gives `fp16` plain uniforms only).
/// Another type or an array of that precision has no reference: refused
/// (mod.rs, [`MaliError::UniformPrecision`]).
pub(in super::super) fn fp16_uniform(u: &ir::UniformDecl<'_>, fp16: &dyn Fn(&str) -> bool) -> bool {
    let float = matches!(
        u.gl_type as u32,
        GL_FLOAT | GL_FLOAT_VEC2 | GL_FLOAT_VEC3 | GL_FLOAT_VEC4 | GL_FLOAT_MAT2 | GL_FLOAT_MAT3 | GL_FLOAT_MAT4
    );
    /* a float, vec2, vec3 or vec4 array too: each element fp16 from a word
     * of its own (deqp_uniarray_*_const_vs, [`array_element`]) */
    /* `fp16` names a struct's mediump members too ([`member16`]), whose
     * storage stays fp32 */
    float
        && !u.name.contains('.')
        && (u.array_len <= 1 || array_element(u).is_some() || matrix_array(u).is_some())
        && fp16(u.name)
}

/// `gl_type` is an integer uniform's (`int`, `ivec2/3/4`): one raw 32-bit
/// word a component whatever its precision (`caps->int16` is false,
/// pan_screen.c:591, so lower_precision narrows no integer;
/// docs/notes/mali-int-uniforms.md section 2), read by the walk's integer
/// arms as it is (deqp_loops_vs_for_uni's `ICMP_OR.s32.ge.m1 r1, r2, u5.w1`
/// of `uniform mediump int ui_three`).
pub(in super::super) fn int_type(gl_type: u32) -> bool {
    matches!(gl_type, GL_INT | GL_INT_VEC2 | GL_INT_VEC3 | GL_INT_VEC4)
}

/// An fp32 read of a float array's element at an int uniform's index (the
/// vertex stage and a highp fragment shader; uniarray_vs, uniarray_highp):
/// Mesa's 32-bit `load_ubo(0, base + (index << 2))`, one dword an element
/// (docs/notes/mali-uniform-arrays.md), as a [`Kind::UniformIdx`] node of
/// the graph `g`, its one lane the element. Any other array or index form
/// has no reference ([`MaliError::UniformIndexed`]).
pub(in super::super) fn uniform_idx(
    g: &mut Nir<'_>,
    m: &Module<'_>,
    base_dw: u16,
    comps: u8,
    idx: Val,
) -> Result<u16, MaliError> {
    uniform_idx_at(g, m, base_dw, 0, comps, idx)
}

/// [`uniform_idx`], or with `stride` > 0 a vertex shader's float or int
/// member of a uniform struct array at an int uniform's index (glsl.rs
/// `struct_array_reads`, `base_dw` element 0's member, `stride` the
/// front-end dwords to the next element's): Mesa's `load_ubo(0, base +
/// index * stride)`, `LSHIFT_OR.i32` of the index, `IADD_IMM.i32` of the
/// member's byte offset, `LD_PKA.i32` (deqp_vsunif_struct_dynidx).
pub(in super::super) fn uniform_idx_at(
    g: &mut Nir<'_>,
    m: &Module<'_>,
    base_dw: u16,
    stride: u16,
    comps: u8,
    idx: Val,
) -> Result<u16, MaliError> {
    if stride > 0 {
        let (u, _) = uniform_of(m, base_dw)?;
        let int_word = matches!(idx, Val::Lane(n, 0) if matches!(g.nodes[n as usize],
            NirNode { kind: Kind::Uniform { dword, .. }, bits: 32, .. }
                if uniform_of(m, dword).is_ok_and(|(i, _)| i.gl_type as u32 == GL_INT)));
        let shape = comps == 1 && matches!(u.gl_type as u32, GL_FLOAT | GL_INT);
        if !shape || u.array_len > 1 || u.dword_off != base_dw || !int_word {
            return Err(MaliError::UniformIndexed);
        }
        let src = [idx, Val::Undef, Val::Undef];
        return g.push_node(NirNode {
            kind: Kind::UniformIdx { dword: base_dw, comps, stride },
            src,
            bits: 32,
            width: 1,
        });
    }
    let (u, _) = super::super::nir_fs::uniform_extent(m, base_dw)?;
    let int_word = match idx {
        Val::Lane(n, 0) => match g.nodes[n as usize].kind {
            Kind::Uniform { dword, .. } => uniform_of(m, dword).is_ok_and(|(i, _)| i.gl_type as u32 == GL_INT),
            /* a vec4 array's element at an int sum (builtin_45's `cols[idx
             * + i]` in a kept loop: `IADD.s32 r5, u2.w0, r4`, then the
             * shift and `LD_PKA.i128`) */
            Kind::Alu(Alu::Iadd) => u.gl_type as u32 == GL_FLOAT_VEC4 && g.nodes[n as usize].bits == 32,
            _ => false,
        },
        _ => false,
    };
    /* a float array's element (one dword), or a vec4 array's (four: the
     * element's 16 bytes, which the selection loads from the lowest lane
     * read to the highest, `select::vec4_fetch`) */
    let shape = match u.gl_type as u32 {
        GL_FLOAT => comps == 1,
        GL_FLOAT_VEC4 => comps == 4,
        _ => false,
    };
    if !shape || u.array_len <= 1 || u.dword_off != base_dw || !int_word {
        return Err(MaliError::UniformIndexed);
    }
    let src = [idx, Val::Undef, Val::Undef];
    g.push_node(NirNode { kind: Kind::UniformIdx { dword: base_dw, comps, stride: 0 }, src, bits: 32, width: 1 })
}

/// The uniform at front-end dword `dword` is read by graph `g` only as the
/// int index of fp16 elements at a run-time index ([`uniform_idx16`]): each
/// live reader of its 32-bit node is such a read.
pub(in super::super) fn index16_only(g: &Nir<'_>, dword: u16) -> bool {
    let mut any = false;
    for &id in &g.order[..g.len] {
        let nd = g.nodes[id as usize];
        if !g.live[id as usize] || !matches!(nd.kind, Kind::Uniform { dword: d, .. } if d == dword) {
            continue;
        }
        for (u, _) in g.uses(id).filter(|&(u, _)| g.live[u as usize]) {
            if !matches!(g.nodes[u as usize], NirNode { kind: Kind::UniformIdx { .. }, bits: 16, .. }) {
                return false;
            }
            any = true;
        }
    }
    any
}

/// A vertex shader's read of a mediump float, vec2, vec3 or vec4 array's
/// element at an int uniform's index ([`fp16_uniform`]: the block holds it
/// as fp16 halves, a word an element of one or two lanes, two of three or
/// four): Mesa's 16-bit `load_ubo(0, base + (index << 2 or 3))`,
/// `LSHIFT_OR.i32` by the byte table's 2 or 3, `IADD_IMM.i32` of the base,
/// `LD_PKA.i16` (a float's half), `.i32`, `.i48` or `.i64`
/// (deqp_res_runtime_index_float_dyn_vs, deqp_uniarray_dyn_vec{2,3,4}_vs,
/// the fragment walk's `ubo_offset` and `ubo_fetch` in nir_fs.rs), as a 16-bit
/// [`Kind::UniformIdx`] node whose lanes are the element's, two a register
/// ([`vs_is_word16`]). Any other array or index form has no reference
/// ([`MaliError::UniformIndexed`]).
pub(in super::super) fn uniform_idx16(
    g: &mut Nir<'_>,
    m: &Module<'_>,
    base_dw: u16,
    comps: u8,
    idx: Val,
) -> Result<u16, MaliError> {
    let (u, _) = super::super::nir_fs::uniform_extent(m, base_dw)?;
    let int_word = matches!(idx, Val::Lane(n, 0) if matches!(g.nodes[n as usize],
        NirNode { kind: Kind::Uniform { dword, .. }, bits: 32, .. }
            if uniform_of(m, dword).is_ok_and(|(i, _)| i.gl_type as u32 == GL_INT)));
    let shape = match u.gl_type as u32 {
        GL_FLOAT => comps == 1,
        GL_FLOAT_VEC2 => comps == 2,
        GL_FLOAT_VEC3 => comps == 3,
        GL_FLOAT_VEC4 => comps == 4,
        _ => false,
    };
    if !shape || u.array_len <= 1 || u.dword_off != base_dw || !int_word {
        return Err(MaliError::UniformIndexed);
    }
    let src = [idx, Val::Undef, Val::Undef];
    g.push_node(NirNode { kind: Kind::UniformIdx { dword: base_dw, comps, stride: 0 }, src, bits: 16, width: 1 })
}
