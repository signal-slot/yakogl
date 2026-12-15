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
//! fp16 pairs and 16-bit texture reads.

use super::*;

/// Two 16-bit lanes as one operand of a two-lane fp16 operation
/// ([`vs_alu16u`]): an fp16 uniform's lanes 0 and 1 are its first word
/// ([`Val::Pair`] `H01`), one lane twice its half in both
/// ([`Val::Pair`] `H00` / `H11`), a constant twice its half; anything else
/// [`vs_vec16`].
pub(super) fn vs_pair16(vs: &mut Nir<'_>, p: Val, q: Val) -> Result<Val, MaliError> {
    match (p, q) {
        (Val::Const(a), Val::Const(b)) if a == b => Ok(Val::Const(half(a)?)),
        /* a later word of an fp16 uniform (a vec4's or a mat4 column's z
         * and w): that word's own node, read as a first word is
         * (deqp_unitype_fsivec4's `vMatrix * vTest`: `FMA.v2f16 r2, u7.w0,
         * r0.h11, 0x0.neg` of column 1's zw, `MOV.i32 r2, u5.w0` of
         * `vTest.zw` read by its halves) */
        (Val::Lane(n, c), Val::Lane(m, d))
            if n == m
                && c >= 2
                && (d == c + 1 && c % 2 == 0 || c == d)
                && matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }) =>
        {
            let Kind::Uniform { dword, comps } = vs.nodes[n as usize].kind else {
                return Err(MaliError::Defect(Defect::IrIndex));
            };
            let w = c & !1;
            let k = vs.load16(Kind::Uniform { dword: dword + u16::from(w), comps: (comps - w).min(2) })?;
            vs_pair16(vs, Val::Lane(k, c - w), Val::Lane(k, d - w))
        }
        (Val::Lane(n, c), Val::Lane(m, d)) if n == m => {
            let nd = vs.nodes[n as usize];
            let uniform = matches!(nd.kind, Kind::Uniform { .. });
            match (c, d) {
                (0, 1) if uniform => Ok(Val::Pair(n, Swz::H01)),
                (c, d) if c == d && c < 2 && (uniform || nd.width <= 2) => {
                    Ok(Val::Pair(n, if c == 0 { Swz::H00 } else { Swz::H11 }))
                }
                _ => vs_vec16(vs, p, q),
            }
        }
        _ => vs_vec16(vs, p, q),
    }
}

/// Node `n` is an fp16 vertex look-up ([`Kind::VsTex`] at 16 bits).
pub(in super::super) fn vs_is_tex16(vs: &Nir<'_>, n: u16) -> bool {
    matches!(vs.nodes[n as usize], NirNode { kind: Kind::VsTex { .. }, bits: 16, .. })
}

/// Node `n` loads its 16-bit lanes two a register in lane order: an fp16
/// vertex look-up ([`vs_is_tex16`]) or an fp16 array element read at a
/// run-time index ([`uniform_idx16`], the `LD_PKA` words).
pub(in super::super) fn vs_is_word16(vs: &Nir<'_>, n: u16) -> bool {
    vs_is_tex16(vs, n) || matches!(vs.nodes[n as usize], NirNode { kind: Kind::UniformIdx { .. }, bits: 16, .. })
}

/// Source `v` of a two-lane fp16 operation `nd` is a whole register of an
/// fp16 look-up or indexed element ([`vs_is_word16`]): lane `c` (even) for
/// its lanes `c` and `c + 1` ([`vs_vec16`]). A `vec2` reads its sources one
/// half each.
pub(in super::super) fn vs_tex16_word(vs: &Nir<'_>, nd: &NirNode, v: Val) -> bool {
    matches!(v, Val::Lane(n, c) if c % 2 == 0 && vs_is_word16(vs, n))
        && nd.bits == 16
        && nd.width == 2
        && nd.kind != Kind::Alu(Alu::Vec2)
}

/// The IR values `a` and `b` compute the same thing by their instructions
/// (an input, a constant, a uniform, or the same operation over such),
/// the shape `nir_opt_cse` merges; `depth` bounds the walk. Anything else
/// (a local's read, an indexed uniform) is not compared: false.
pub(super) fn ir_same(m: &Module<'_>, a: ValueId, b: ValueId, depth: u8) -> bool {
    if a == b {
        return true;
    }
    let same = |x: ir::Src, y: ir::Src| x.swizzle == y.swizzle && ir_same(m, x.val, y.val, depth - 1);
    match (m.def(a), m.def(b)) {
        _ if depth == 0 => false,
        (Some(x @ (IrOp::LoadInput { .. } | IrOp::ConstF32(_) | IrOp::LoadUniform { .. })), Some(y)) => x == y,
        (Some(IrOp::Alu(p, s)), Some(IrOp::Alu(q, t))) => {
            p == q && (0..super::super::nir_fs::ir_arity(*p)).all(|k| same(s[k], t[k]))
        }
        (
            Some(&IrOp::Tex { dim, shadow, proj, ret, sampler, coord, lod, offset }),
            Some(&IrOp::Tex {
                dim: dim2,
                shadow: shadow2,
                proj: proj2,
                ret: ret2,
                sampler: sampler2,
                coord: coord2,
                lod: lod2,
                offset: offset2,
            }),
        ) => {
            (dim, shadow, proj, ret, sampler, offset) == (dim2, shadow2, proj2, ret2, sampler2, offset2)
                && same(coord, coord2)
                && match (lod, lod2) {
                    (TexLod::Lod(x), TexLod::Lod(y)) => same(x, y),
                    (x, y) => x == y,
                }
        }
        _ => false,
    }
}

/// The vertex look-up `id` of a lowp or mediump sampler is fp16 in
/// Mesa's code ([`Kind::VsTex`]`::medium`): a mediump `fmul`, `fadd`,
/// `ffma` or `fneg` reads it, or reads a look-up `nir_opt_cse` makes one
/// with it ([`ir_same`]; gm2_texvert_4's `v_a` beside `v_b`).
pub(super) fn vs_tex_read16(vs: &Nir<'_>, m: &Module<'_>, id: ir::InstrId) -> Result<bool, MaliError> {
    let me = ValueId(id.0);
    let is_tex = |v: ValueId| v == me || (matches!(m.def(v), Some(IrOp::Tex { .. })) && ir_same(m, v, me, 8));
    /* or the load of a local only the look-up is stored to: the mediump
     * parameter of an inlined function (`compare_float(texture2D(..).x,
     * ..)` of dEQP's `compare_vec4`, deqp_texmisc_tv_2d_compare; a cube's
     * at its constant direction, whose sequence the look-up arm builds
     * unfolded: deqp_texmisc_tv_cube_compare's `CUBEFACE1 r0, 0x0, 0x0,
     * 0x0` .. `TEX_SINGLE...16.cube.zero`) */
    let tex = |v: ValueId| {
        is_tex(v)
            || match m.def(v) {
                Some(&IrOp::LoadLocal { local, index: None, .. }) => {
                    let mut stores = m.instrs.iter().filter_map(|op| match *op {
                        IrOp::StoreLocal { local: l, index, src, .. } if l == local => Some((index, src)),
                        _ => None,
                    });
                    let first = stores.next();
                    matches!(first, Some((None, src)) if is_tex(src.val)) && stores.next().is_none()
                }
                _ => false,
            }
    };
    for (i, op) in m.instrs.iter().enumerate() {
        if let IrOp::Alu(a @ (AluOp::Fmul | AluOp::Fadd | AluOp::Ffma | AluOp::Fneg), s) = op {
            if vs_class_of(vs, m, ValueId(i as u32))? == Prec::Medium
                && s[..super::super::nir_fs::ir_arity(*a)].iter().any(|x| tex(x.val))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The vertex look-up `id` reads a sampler that is a struct member, which
/// the front end classes High (the look-up reads the struct's variable,
/// which has no precision), and its value is stored whole to locals and
/// read nowhere else: the mediump parameter of an inlined function (dEQP's
/// `compare_vec4`). Mesa narrows the value at that store and
/// `nir_fold_16bit_tex_image` folds the conversion into the look-up: Mesa
/// 26.2.1's `TEX_SINGLE...16` for `compare_vec4(texture2D(u_var[0].m0,
/// ..), ..)` (deqp_ivtex_structinarr, deqp_ivtex_arrinstruct,
/// deqp_ivtex_nested; INTVAL I1). [`vs_tex_read16`] still asks for a
/// mediump reader of the local. A plain sampler declared highp keeps its
/// fp32 look-up (no reference of one read through a mediump parameter).
pub(super) fn vs_tex_to_medium_local(m: &Module<'_>, id: ir::InstrId) -> bool {
    let me = ValueId(id.0);
    let member = match m.instrs.get(id.0 as usize) {
        Some(&IrOp::Tex { sampler, .. }) => vs_sampler_uniform(m, sampler).is_some_and(|(u, _)| u.name.contains('.')),
        _ => false,
    };
    let mut stores = 0usize;
    for op in m.instrs.iter() {
        let mut read = false;
        op.for_each_src(|s| read |= s.val == me);
        if !read {
            continue;
        }
        match *op {
            IrOp::StoreLocal { index: None, src, write_mask: 0xf, .. } if src.val == me => stores += 1,
            _ => return false,
        }
    }
    member && stores > 0
}

/// The sampler uniform that holds binding `b`, and `b`'s element in it.
pub(super) fn vs_sampler_uniform<'m>(m: &Module<'m>, b: u8) -> Option<(&'m ir::UniformDecl<'m>, u16)> {
    m.uniforms.iter().filter(|u| u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK).find_map(|u| {
        let e = u16::from(b).checked_sub(u16::from(u.binding))?;
        (e < u.array_len.max(1)).then_some((u, e))
    })
}

/// `name` without the indices of its arrays of structs (`u_var[1].m0` is
/// `u_var.m0`), compared with `other` so.
pub(super) fn struct_path_eq(name: &str, other: &str) -> bool {
    fn path(s: &str) -> impl Iterator<Item = u8> + '_ {
        let b = s.as_bytes();
        let mut skip_to = 0usize;
        b.iter().enumerate().filter_map(move |(i, &c)| {
            if i < skip_to {
                return None;
            }
            if c == b'[' {
                let close = b[i..].iter().position(|&x| x == b']').map_or(b.len(), |k| i + k);
                if b.get(close + 1) == Some(&b'.') {
                    skip_to = close + 1;
                    return None;
                }
            }
            Some(c)
        })
    }
    path(name).eq(path(other))
}

/// The order Mesa's linker gives sampler binding `b` among the program's
/// samplers when a sampler is a member of an array of structs, or None
/// when none is (the binding's own order holds). Mesa numbers each such
/// member as one array over the struct array's elements (`u_var.m0[3]`,
/// then `u_var.m1[3]`), in the order the members are first declared, as
/// its references show: Mesa 26.2.1's handles 0, 3, 1, 4, 2, 5 for
/// deqp_ivtex_structinarr's look-ups of `u_var[0].m0`, `u_var[0].m1`, ..,
/// and 4, 6, 5, 7 for deqp_ivtex_nested's `m1.ms2[0].mss0`,
/// `m1.ms2[0].mss1`, `m1.ms2[1].mss0`, `m1.ms2[1].mss1`. The key orders
/// by (the path's first sampler, the uniform, the element).
pub(super) fn vs_sampler_key(m: &Module<'_>, b: u8) -> Option<u32> {
    let samplers = || m.uniforms.iter().filter(|u| u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK);
    if !samplers().any(|u| u.name.contains("].")) {
        return None;
    }
    let (u, e) = vs_sampler_uniform(m, b)?;
    let at = samplers().position(|v| core::ptr::eq(v, u))?;
    let first = samplers().position(|v| struct_path_eq(v.name, u.name))?;
    Some((first as u32) << 20 | (at as u32) << 10 | u32::from(e))
}
