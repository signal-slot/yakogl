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
//! Integer division, clamps, compares against zero and b2f.

use super::*;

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
fn vs_sampler_uniform<'m>(m: &Module<'m>, b: u8) -> Option<(&'m ir::UniformDecl<'m>, u16)> {
    m.uniforms.iter().filter(|u| u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK).find_map(|u| {
        let e = u16::from(b).checked_sub(u16::from(u.binding))?;
        (e < u.array_len.max(1)).then_some((u, e))
    })
}

/// `name` without the indices of its arrays of structs (`u_var[1].m0` is
/// `u_var.m0`), compared with `other` so.
fn struct_path_eq(name: &str, other: &str) -> bool {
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

/// `n / d` of two 32-bit signed integers in the vertex stage: the
/// `nir_lower_idiv` sequence node for node as nir_fs.rs `Fs::idiv` builds
/// it (`emit_udiv` under `nir_lower_idiv_fast`'s absence: the reciprocal
/// estimate by `frcp` scaled by `0x4f7ffffe`, refined once by the 16-bit
/// halves' `umul_high`, the quotient by another, two corrections and the
/// sign; deqp_intval_opvs_div_ivec2_highp, the sequence twice). Both
/// operands are run-time values here (two constants are folded): none of the folds of the fragment
/// walk's `iop` applies, except `extract_u16(extract_u16(a, 1), 0)` as its
/// source.
pub(super) fn vs_idiv(vs: &mut Nir<'_>, n: Val, d: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    /* of two constants, the quotient the GLSL front end folds (`9 / 3`,
     * deqp_cfold2_const_other_iabs; a zero divisor has no reference) */
    if let (Val::Const(a), Val::Const(b)) = (n, d) {
        if b != 0 {
            return Ok(Val::Const((a as i32).wrapping_div(b as i32) as u32));
        }
    }
    let op = |vs: &mut Nir<'_>, op: Alu, a: Val, b: Val, c: Val| -> Result<Val, MaliError> {
        if let (Alu::Extract16(0), Some((Alu::Extract16(1), _))) = (op, vs_alu_of(vs, a)) {
            return Ok(a);
        }
        vs.alu(op, a, b, c)
    };
    let umul_high = |vs: &mut Nir<'_>, x: Val, y: Val| -> Result<Val, MaliError> {
        let x0 = op(vs, Alu::Extract16(0), x, u, u)?;
        let y0 = op(vs, Alu::Extract16(0), y, u, u)?;
        let x1 = op(vs, Alu::Extract16(1), x, u, u)?;
        let y1 = op(vs, Alu::Extract16(1), y, u, u)?;
        let p00 = op(vs, Alu::Imul, x0, y0, u)?;
        let p01 = op(vs, Alu::Imul, x0, y1, u)?;
        let p10 = op(vs, Alu::Imul, x1, y0, u)?;
        let p11 = op(vs, Alu::Imul, x1, y1, u)?;
        let carry = op(vs, Alu::Extract16(1), p00, u, u)?;
        let s1 = op(vs, Alu::Iadd, p10, carry, u)?;
        let s1l = op(vs, Alu::Extract16(0), s1, u, u)?;
        let s1h = op(vs, Alu::Extract16(1), s1, u, u)?;
        let s2 = op(vs, Alu::Iadd, p01, s1l, u)?;
        let s2h = op(vs, Alu::Extract16(1), s2, u, u)?;
        let t = op(vs, Alu::Iadd, s2h, s1h, u)?;
        op(vs, Alu::Iadd, p11, t, u)
    };
    let a = op(vs, Alu::Iabs, n, u, u)?;
    let b = op(vs, Alu::Iabs, d, u, u)?;
    let sign = op(vs, Alu::Ixor, n, d, u)?;
    let f = op(vs, Alu::U2f, b, u, u)?;
    let r = op(vs, Alu::Frcp, f, u, u)?;
    let m = op(vs, Alu::Fmul, r, Val::Const(IDIV_RCP_SCALE), u)?;
    let e = op(vs, Alu::F2u, m, u, u)?;
    let t = op(vs, Alu::Imul, b, e, u)?;
    let neg = op(vs, Alu::Ineg, t, u, u)?;
    let hi = umul_high(vs, e, neg)?;
    let e = op(vs, Alu::Iadd, e, hi, u)?;
    let q = umul_high(vs, a, e)?;
    let qd = op(vs, Alu::Imul, q, b, u)?;
    let rem = op(vs, Alu::Isub, a, qd, u)?;
    let c1 = op(vs, Alu::Ucmp(Cmpf::Ge), rem, b, u)?;
    let i1 = op(vs, Alu::B2i, c1, u, u)?;
    let q = op(vs, Alu::Iadd, q, i1, u)?;
    let rs = op(vs, Alu::Isub, rem, b, u)?;
    let rem = op(vs, Alu::Bcsel, c1, rs, rem)?;
    let c2 = op(vs, Alu::Ucmp(Cmpf::Ge), rem, b, u)?;
    let i2 = op(vs, Alu::B2i, c2, u, u)?;
    let q = op(vs, Alu::Iadd, q, i2, u)?;
    let nq = op(vs, Alu::Ineg, q, u, u)?;
    let neg_sign = op(vs, Alu::Icmp(Cmpf::Lt), sign, Val::Const(0), u)?;
    op(vs, Alu::Bcsel, neg_sign, nq, q)
}

/// `nir_lower_idiv`'s scale of the divisor's reciprocal, 4294966784.0 (the
/// largest float below 2^32: the estimate never overshoots;
/// intbig_case79.stderr's `fmul %17, %18 (4.294967e+09)`); the fragment
/// walk's too.
pub(in super::super) const IDIV_RCP_SCALE: u32 = 0x4f7f_fffe;

/// A constant in [0, 1] (`is_zero_to_one`).
pub(super) fn zero_to_one(v: Val) -> bool {
    matches!(v, Val::Const(c) if (0.0..=1.0).contains(&f32::from_bits(c)))
}

/// A vertex `fmax(p, q)` or `fmin(p, q)` as NIR's rules leave it
/// (docs/notes/mali-vs-compare-clamp.md section 3, vsarith_182_fsat and
/// _fsatfolded): `fmax(a, 0.0)` is `fclamp_pos(a)` (bifrost_nir_algebraic.py:34),
/// `fmin(fclamp_pos(a), 1.0)` and `fmax(fmin(a, 1.0), 0.0)` are `fsat(a)`
/// (nir_opt_algebraic.py:1088, :1091); with a bound `b` in [0, 1] on the
/// other side, `fmin(fmax(a, 0.0), b)` is `fsat(fmin(a, b))` and
/// `fmin(fmax(a, b), 1.0)` `fsat(fmax(a, b))` (the `FMIN.f32.clamp_0_1` and
/// `FMAX.f32.clamp_0_1` of the reference: opt.rs folds the saturate into
/// its producer). The node an outer rule replaces is left to [`dce`]. A
/// bound is a constant: two computed operands are a plain `FMAX`/`FMIN`
/// no vertex reference draws.
pub(super) fn vs_clamp(vs: &mut Nir<'_>, a: AluOp, p: Val, q: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let (x, k) = match (p, q) {
        (_, Val::Const(_)) => (p, q),
        (Val::Const(_), _) => (q, p),
        _ => return Err(MaliError::Arithmetic),
    };
    let inner = vs_alu_of(vs, x);
    if a == AluOp::Fmax {
        if k == Val::Const(F32_ZERO) {
            return match inner {
                Some((Alu::Fmin, [b, Val::Const(F32_ONE), _])) => vs.alu(Alu::Fclamp(clamp::ZERO_ONE), b, u, u),
                Some((Alu::Fmin, [_, c, _])) if zero_to_one(c) => vs.alu(Alu::Fclamp(clamp::ZERO_ONE), x, u, u),
                _ => vs.alu(Alu::Fclamp(clamp::ZERO_INF), x, u, u),
            };
        }
        /* `fmax(fmin(a, 1.0), b)`, a clamp to [b, 1]: no reference */
        return match inner {
            Some((Alu::Fmin, [_, Val::Const(F32_ONE), _])) if zero_to_one(k) => Err(MaliError::Arithmetic),
            _ => vs.alu(Alu::Fmax, x, k, u),
        };
    }
    match inner {
        Some((Alu::Fclamp(clamp::ZERO_INF), [b, ..])) if k == Val::Const(F32_ONE) => {
            vs.alu(Alu::Fclamp(clamp::ZERO_ONE), b, u, u)
        }
        Some((Alu::Fclamp(clamp::ZERO_INF), [b, ..])) if zero_to_one(k) => {
            let n = vs.alu(Alu::Fmin, b, k, u)?;
            vs.alu(Alu::Fclamp(clamp::ZERO_ONE), n, u, u)
        }
        Some((Alu::Fclamp(clamp::ZERO_INF), _)) => Err(MaliError::Arithmetic),
        Some((Alu::Fmax, [_, c, _])) if k == Val::Const(F32_ONE) && zero_to_one(c) => {
            vs.alu(Alu::Fclamp(clamp::ZERO_ONE), x, u, u)
        }
        _ => vs.alu(Alu::Fmin, x, k, u),
    }
}

/// One side of a product of dEQP's mediump `compare_float` results
/// (`abs(a - b) < c ? 1.0 : 0.0`, uniform_api's `compare_vec2`,
/// `compare_mat2`): the walk's `b2f(flt(fabs(f2f32(x)), c))` of a 16-bit
/// lane `x`, `x - 0.0` read as `x` (`fadd(a, -0.0)` is `a`,
/// nir_opt_algebraic.py), or a product already folded
/// ([`vs_cmp_and`]): (the fp16 value compared, true for a leaf whose
/// `fabs` is still to make, `c` as an fp16 half).
pub(super) fn vs_cmp_side(vs: &Nir<'_>, v: Val) -> Option<(Val, bool, u16)> {
    let (Alu::B2f, [m, ..]) = vs_alu_of(vs, v)? else { return None };
    match vs_alu_of(vs, m)? {
        (Alu::Fcmp(Cmpf::Lt), [a, Val::Const(c), _]) if vs.nodes[lane_node(m)? as usize].bits == 32 => {
            /* `fabs(f2f32(x))`, or `f2f32(fabs(x))` of the 16-bit `fabs`
             * the walk makes of a mediump `abs` ([`vs_fabs16`]) */
            let x = match vs_alu_of(vs, a)? {
                (Alu::Fabs, [w, ..]) => {
                    let (Alu::F2f32, [x, ..]) = vs_alu_of(vs, w)? else { return None };
                    x
                }
                (Alu::F2f32, [w, ..]) if vs_is_f16(vs, w) => {
                    let (Alu::Fabs, [x, ..]) = vs_alu_of(vs, w)? else { return None };
                    x
                }
                _ => return None,
            };
            if !vs_is_f16(vs, x) {
                return None;
            }
            /* `x - 0.0`: the identity at the link */
            let x = match vs_alu_of(vs, x) {
                Some((Alu::Fadd, [y, Val::Const(0 | 0x8000 | F32_NEG_ZERO), _])) if vs_is_f16(vs, y) => y,
                _ => x,
            };
            Some((x, true, select::f16_rtne(c)?))
        }
        (Alu::I2i32, [k, ..]) => {
            let (Alu::Fcmp(Cmpf::Lt), [mx, Val::Const(c16), _]) = vs_alu_of(vs, k)? else { return None };
            Some((mx, false, (c16 & 0xffff) as u16))
        }
        _ => None,
    }
}

/// The 32-bit word `x` of `b2f(ieq(x, 0))` (a lane `v` of the walk's
/// `B2f` of a 32-bit `Icmp(Eq)` against the constant 0, the constant on
/// either side), not a 16-bit mask's.
pub(super) fn vs_zero_test(vs: &Nir<'_>, v: Val) -> Option<Val> {
    let (Alu::B2f, [c, ..]) = vs_alu_of(vs, v)? else { return None };
    let Val::Lane(n, 0) = c else { return None };
    match vs.nodes[n as usize] {
        NirNode { kind: Kind::Alu(Alu::Icmp(Cmpf::Eq)), src: [x, Val::Const(0), _], bits: 32, width: 1 }
        | NirNode { kind: Kind::Alu(Alu::Icmp(Cmpf::Eq)), src: [Val::Const(0), x, _], bits: 32, width: 1 }
            if !matches!(x, Val::Const(_)) =>
        {
            Some(x)
        }
        _ => None,
    }
}

/// `fmul(b2f(ieq(x, 0)), b2f(ieq(y, 0)))` of [`vs_zero_test`]s:
/// `b2f(iand(..))` (nir_opt_algebraic.py:1679) and `iand(ieq(x, 0), ieq(y,
/// 0))` is `ieq(umax(x, y), 0)`, one `CSEL.u32.gt` per further word and one
/// `ICMP_OR.u32.eq.m1` (deqp_vs16ref_uapi_ivec3: `compare_ivec3(u_var,
/// ivec3(0))` is `CSEL.u32.gt r0, u5.w1, r0^, u5.w1, r0^` of x and y, then
/// of z, `ICMP_OR.u32.eq.m1 r0, r0^, 0x0` and the colour's `CSEL.u32.eq`).
pub(super) fn vs_zero_and(vs: &mut Nir<'_>, p: Val, q: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let (Some(x), Some(y)) = (vs_zero_test(vs, p), vs_zero_test(vs, q)) else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    /* a fourth word: Mesa's passes rebalance the chain into a tree
     * (deqp_vs16ref_uapi_struct_int_ivec4: `umax(umax(a, b.x), umax(b.y,
     * b.z))`, then `b.w`), which this left-to-right chain does not build */
    let deep = |v: Val| {
        matches!(vs_alu_of(vs, v), Some((Alu::Umax, [a, b, _]))
        if [a, b].iter().any(|&s| matches!(vs_alu_of(vs, s), Some((Alu::Umax, _)))))
    };
    if deep(x) || deep(y) {
        return Err(MaliError::IntValue);
    }
    /* a uniform's word before a computed one (the second `CSEL.u32.gt r0,
     * u6.w1, r0^` of the reference: z, then the max so far) */
    let word = |v: Val| matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. }));
    let (x, y) = if !word(x) && word(y) { (y, x) } else { (x, y) };
    /* two words of two loads (an int array's elements): the later load
     * first, as `ior` of two bool elements ([`vs_b2f_and`];
     * deqp_vsuarr_init_int: `MOV.i32 r0, u5.w1` of `u_var[0]`, then
     * `CSEL.u32.gt r0, u6.w0, r0^, u6.w0, r0^` of `u_var[1]`). Lanes of
     * one load keep theirs (deqp_vs16ref_uapi_ivec3: x first) */
    let (x, y) = match (x, y) {
        (Val::Lane(a, _), Val::Lane(b, _)) if word(x) && word(y) && a < b => (y, x),
        _ => (x, y),
    };
    let mx = vs.alu(Alu::Umax, x, y, u)?;
    let c = vs.alu(Alu::Icmp(Cmpf::Eq), mx, Val::Const(0), u)?;
    vs.alu(Alu::B2f, c, u, u)
}

/// The 32-bit boolean `a` of a lane `v` that is `b2f(a)`: the walk's
/// `B2f` of a boolean ([`vs_is_bool`]), or the `bcsel(c, 0.0, 1.0)` the
/// walk makes of `bcsel(inot(c), 1.0, 0.0)`, whose boolean is `inot(c)`
/// (`(false, c)`: the `inot` is still to make). None: not such a lane.
pub(super) fn vs_b2f_mask(vs: &Nir<'_>, m: &Module<'_>, v: Val) -> Option<(bool, Val)> {
    match vs_alu_of(vs, v)? {
        (Alu::B2f, [a, ..]) if vs_is_bool(vs, m, a) && !vs_is_mask16(vs, a) => Some((true, a)),
        (Alu::Bcsel, [c, Val::Const(F32_ZERO), Val::Const(F32_ONE)])
            if vs_is_bool(vs, m, c) && !vs_is_mask16(vs, c) =>
        {
            Some((false, c))
        }
        _ => None,
    }
}

/// `fmul(b2f(a), b2f(b))` of two [`vs_b2f_mask`]s: `b2f(iand(a, b))`
/// (nir_opt_algebraic.py:1679).
pub(super) fn vs_b2f_and(vs: &mut Nir<'_>, m: &Module<'_>, p: Val, q: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    /* both booleans negated: `iand(inot(a), inot(b))` is `inot(ior(a,
     * b))` (nir_opt_algebraic.py's De Morgan rule) and its `b2f` the
     * `bcsel(ior, 0.0, 1.0)` the next product reads as negated again
     * (deqp_vsuarr_init_bool's three `== false`: `MOV.i32 r0, u5.w1`,
     * `LSHIFT_OR.i32 r0, u6.w0, 0x0.b00, r0^`, `LSHIFT_OR.i32 r0, r0^,
     * 0x0.b00, u6.w1`, then `CSEL.u32.eq r0, r0^, 0x0, 0x3F800000, 0x0`):
     * two words the later first, a computed value before a word */
    if let (Some((false, a)), Some((false, b))) = (vs_b2f_mask(vs, m, p), vs_b2f_mask(vs, m, q)) {
        let word = |v: Val| matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. }));
        let (x, y) = if word(a) { (b, a) } else { (a, b) };
        let o = vs.alu(Alu::Ior, x, y, u)?;
        return vs.alu(Alu::Bcsel, o, Val::Const(F32_ZERO), Val::Const(F32_ONE));
    }
    let mask = |vs: &mut Nir<'_>, v: Val| -> Result<Val, MaliError> {
        match vs_b2f_mask(vs, m, v) {
            Some((true, a)) => Ok(a),
            Some((false, c)) => vs.alu(Alu::Inot, c, u, u),
            None => Err(MaliError::Defect(Defect::IrIndex)),
        }
    };
    let a = mask(vs, p)?;
    let b = mask(vs, q)?;
    /* the later boolean first: Mesa's `LSHIFT_AND.i32 r0, u6.w0, 0x0.b00,
     * r0^` and `ICMP_AND.u32.eq.m1 r0, u6.w0, 0x7060504.b0, r0^` read the
     * mask so far last */
    let c = vs.alu(Alu::Iand, b, a, u)?;
    vs.alu(Alu::B2f, c, u, u)
}
