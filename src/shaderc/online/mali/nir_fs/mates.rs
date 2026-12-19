// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lanes that pair as mates ([`mates`], [`vector_mates`]).

use super::*;

/// The order of lane `v`'s node among the nodes of its key ([`Pairs::org`]):
/// its IR instruction (plus one) when it is a lane of a three-lane
/// instruction in a shader with a matrix varying, or of a `vec3` product
/// by a uniform's column ([`Fs::uniform_column`]), else 0.
/// `nir_lower_alu_width` splits each `vec3` operation into its pair and
/// its last lane where it stands, so the product's instructions follow
/// each other, each its pair then its lane (deqp_fcr4_mat3_vec3_mul_mp:
/// `FMA.v2f16 r6, r6^, r5.h00, 0x0.neg`, `FMA.v2f16 r2, r2^.h11, r5.h00,
/// 0x0.neg`, then the next term's two), where the pair graph's nodes of
/// one key otherwise stand by lane pair.
pub(super) fn column_origin(f: &Fs<'_>, v: Val) -> u16 {
    match (v, f.pair_lane(v, None)) {
        (Val::Lane(n, _), Some((_, _, 3))) if f.mat_col != 0 => f.origin[n as usize] + 1,
        (Val::Lane(n, _), Some((_, _, 3))) if f.uniform_column(v) => f.origin[n as usize] + 1,
        _ => 0,
    }
}

/// `nir_opt_vectorize` (nir_opt_vectorize.c) on the scalar 16-bit
/// operations of the colour's trees that no vector IR operation made
/// ([`Fs::pair_lane`] keeps those paired): in program order, each `fadd`,
/// `fmul`, `ffma`, `fmin` or `fmax` joins the first earlier one of its
/// operation still alone whose sources it can share, each source pair the
/// same value, two lanes of one varying's load or two constants; two make
/// a pair, which takes no third (`bi_vectorize_filter`'s width 2).
/// Measured: gm2_fsmisc_6's `dist.x * dist.w` and `dist.y * dist.w` one
/// `FMA.v2f16 r0, r0^, r1.h11, 0x0.neg`, `dist.z * dist.w` alone.
pub(super) fn mates(f: &Fs<'_>, mate: &mut [Option<(u16, u16)>; MAX_NODES]) {
    let candidate = |n: usize| {
        let nd = f.nir.nodes[n];
        f.live[n / 64] >> (n % 64) & 1 != 0
            && nd.bits == 16
            && nd.width == 1
            && matches!(nd.kind, Kind::Alu(Alu::Fadd | Alu::Fmul | Alu::Ffma | Alu::Fmin | Alu::Fmax))
            && f.pair_lane(Val::Lane(n as u16, 0), None).is_none()
            && !f.loop_vec2(n)
            && halfswap::operand_lanes(f, Val::Lane(n as u16, 0)).is_none()
    };
    /* `minmax`: the sources of an `fmin` or `fmax`, where two lanes of
     * one varying are shared only in one aligned pair of its components
     * (`alu_srcs_equal`'s `swizzle[0] & ~1`; deqp_opform_clamp_vec3_float's
     * `max(v_in0.zxy, v_in1.x)`: y and z, the varying's x and y, are one
     * `FMAX.v2f16 r1, r1^, r0.h00`, x is alone) */
    let shared_src = |a: Val, b: Val, minmax: bool| match (a, b) {
        (Val::Const(_), Val::Const(_)) => true,
        _ if a == b => true,
        /* an fp16 uniform's two components of one word of the block, in
         * order (deqp_mixprec_cmpv2's `u_var - vec2(..)` of `compare_vec2`'s
         * scalar lanes: one `FADD_IMM.v2f16 r0, u2.w0, #..`) */
        /* (two components of one load: the elements of a float array are
         * each its own load and its own word, which `alu_srcs_equal` does
         * not share: deqp_uniarray_api_float's `u_var[1] - K` and `u_var[2]
         * - K`, each `MOV.i32 r0, u4.w0` of the constant's word and
         * `FADD.v2f16 r0, u2.w1.h00, r0^`) */
        _ if f.uniform_dword(a).is_some() || f.uniform_dword(b).is_some() => {
            matches!((f.uniform_dword(a), f.uniform_dword(b)), (Some(d), Some(e)) if d % 2 == 0 && e == d + 1)
                && matches!((a, b), (Val::Lane(m, _), Val::Lane(n, _)) if f.origin[m as usize] == f.origin[n as usize])
        }
        /* two lanes of one fp16 look-up's texel word, in order
         * (deqp_mixprec_cmptex's `texture2D(..) - vec4(..)` of
         * `compare_vec4`'s scalar lanes: `FADD_IMM.v2f16 r0, r0^, #..` on
         * the texel register itself, x,y then z,w) */
        _ if f.texel16(a) || f.texel16(b) => {
            matches!((f.texel(a), f.texel(b)), (Some((j, c)), Some((k, d))) if j == k && c % 2 == 0 && d == c + 1)
                && f.texel16(a)
        }
        _ => match (f.input_lane(a), f.input_lane(b)) {
            (Some((v, i)), Some((w, j))) => {
                /* a matrix varying's lanes are shared only in one
                 * aligned pair of its packed components too (the same
                 * `swizzle[0] & ~1`): the y lanes of a `mat2`'s two columns,
                 * lanes 1 and 3 of its load, are two operations of one lane
                 * (deqp_fcr4_vec2_mat2_mul_lp's `FMA.v2f16 r3, r2.h11,
                 * r0.h11, 0x0.neg` and `FMA.v2f16 r3, r2.h11, r1.h11,
                 * 0x0.neg`). Any other load keeps the pairing its
                 * references pin */
                let mat = |l: u8| f.mat_col.checked_shr(u32::from(l)).is_some_and(|m| m & 3 != 0);
                let aligned = minmax || mat(v) || mat(w);
                matches!((index(f, v, i), index(f, w, j)), (Ok((k, c)), Ok((e, d))) if k == e && (!aligned || c / 2 == d / 2))
            }
            _ => false,
        },
    };
    /* two constants of lanes `u` and `v` of one loop pass's vector
     * instruction share only in one aligned pair of the constant as
     * `nir_opt_shrink_vectors` leaves it ([`loop_const_pair`]) */
    let shared = |u: u16, v: u16, s: usize, minmax: bool| {
        let (a, b) = (f.nir.nodes[u as usize].src[s], f.nir.nodes[v as usize].src[s]);
        match (a, b) {
            (Val::Const(_), Val::Const(_)) if a != b => loop_const_pair(f, u, v, s) != Some(false),
            _ => shared_src(a, b, minmax),
        }
    };
    /* the operands of the compares inside an `&&` ([`and_cmps`]) share
     * two lanes of one varying only in one aligned pair as well, as
     * `alu_srcs_equal` does for every operation: each compare is built of
     * single lanes (gm2_celop_2's `Normal.x * Normal.y` stays apart from
     * the dot's `Normal.z * Normal.z`, `FMA.v2f16 r0, r0^.h00, r0^.h11,
     * 0x0.neg`). The rule for every other operation would move four dEQP
     * references from refused to words that are not Mesa's
     * (docs/notes/mali-fs-operand.md) */
    let mut in_and = [false; MAX_NODES];
    for k in 0..f.nir.n.min(MAX_NODES) {
        let Some((a, b)) = and_cmps(f, Val::Lane(k as u16, 0)) else { continue };
        for c in [a, b] {
            let Some((_, s)) = f.alu_of(c) else { continue };
            for x in &s[..2] {
                if let Val::Lane(m, _) = *x {
                    in_and[m as usize] = true;
                }
            }
        }
    }
    /* two products of two `dot(v, v)` chains, each its own scalar IR
     * instruction (no lane of a vector operation, which
     * `nir_lower_alu_width` splits by position): `hash_alu_src` keys every
     * source by its aligned pair (`swizzle[0] & ~(max_vec - 1)`,
     * nir_opt_vectorize.c), so they share a varying's lanes of one aligned
     * pair only (gm2_terrarith_6: `y * y` with `x * x`, `FMA.v2f16 r2,
     * r0.h10, r0.h10, 0x0.neg`, and `z * z` with `w * w`; docs/notes/
     * mali-fs-arith.md 5.3 rule 4) */
    let dots = |u: u16, v: u16| {
        let square = |n: u16| {
            !f.is_vector_node(n)
                && matches!(f.nir.nodes[n as usize].kind, Kind::Alu(Alu::Fmul))
                && f.nir.nodes[n as usize].src[0] == f.nir.nodes[n as usize].src[1]
        };
        square(u) && square(v)
    };
    let mut order = [0u16; MAX_NODES];
    let mut n = 0;
    for k in (0..f.nir.n).filter(|&k| candidate(k)) {
        order[n] = k as u16;
        n += 1;
    }
    order[..n].sort_unstable_by_key(|&k| (f.key(Val::Lane(k, 0)), k));
    for i in 0..n {
        let v = order[i] as usize;
        let nv = f.nir.nodes[v];
        let Kind::Alu(op) = nv.kind else { continue };
        let found = order[..i].iter().copied().find(|&u| {
            let nu = f.nir.nodes[u as usize];
            mate[u as usize].is_none()
                && nu.kind == nv.kind
                && (0..op.arity()).all(|s| shared(u, v as u16, s, matches!(op, Alu::Fmin | Alu::Fmax) || in_and[u as usize] || in_and[v] || dots(u, v as u16)))
                && (0..op.arity()).any(|s| nu.src[s] != nv.src[s])
                /* two `min`s or `max`es on lanes of different conversions
                 * stay one lane each ([`split_minmax`]) */
                && !split_minmax(f, Val::Lane(u, 0), Val::Lane(v as u16, 0)).unwrap_or(false)
        });
        if let Some(u) = found {
            mate[u as usize] = Some((u, v as u16));
            mate[v] = Some((u, v as u16));
        }
    }
}

/// Nodes `u` and `v` are lanes of one vector instruction of one unrolled
/// loop's pass ([`Fs::loop_lane`]) whose source `s` is a constant in each:
/// Some(their components of that constant fall in one aligned pair once it
/// is shrunk). `nir_opt_shrink_vectors` (`opt_shrink_vectors_load_const`)
/// keeps each component the instruction reads once, in order of first
/// occurrence, and points the readers at it; `nir_opt_vectorize`'s
/// `alu_srcs_equal` then shares two sources only when `swizzle[0] & ~1`
/// is equal. gm2_ideas_3's lamp 1 `(0.3, 0.3, 0.5, 1.0)` is `(0.3, 0.5,
/// 1.0)`, z component 1 and w component 2: the z and w products are one
/// lane each (two `FMA.v2f16`, then `MKVEC.v2i16`). Lamp 2's `(0.2, 0.2,
/// 0.2, 1.0)` is `(0.2, 1.0)` and its z and w are one pair. None when the
/// two are not such lanes; a component no node of the pass holds (a lane
/// the walk folded) is not counted.
pub(super) fn loop_const_pair(f: &Fs<'_>, u: u16, v: u16, s: usize) -> Option<bool> {
    let (at, mu) = *f.loop_lane.get(u as usize)?;
    let (bt, mv) = *f.loop_lane.get(v as usize)?;
    let pass = f.pass[u as usize];
    if at == u16::MAX || at != bt || pass != f.pass[v as usize] || mu == 0 || mv == 0 {
        return None;
    }
    /* the constant's components, from every lane of the instruction */
    let mut comps = [None::<u32>; 4];
    for k in 0..f.nir.n {
        let (a, m) = f.loop_lane[k];
        if a != at || f.pass[k] != pass || f.nir.nodes[k].kind != f.nir.nodes[u as usize].kind {
            continue;
        }
        if let Val::Const(c) = f.nir.nodes[k].src[s] {
            for (j, x) in comps.iter_mut().enumerate() {
                if m >> j & 1 != 0 {
                    *x = Some(c);
                }
            }
        }
    }
    /* `reswizzle`: each read component's place in the shrunk constant */
    let mut kept = [0u32; 4];
    let mut n = 0;
    let mut place = [None::<usize>; 4];
    for (j, c) in comps.iter().enumerate() {
        let Some(c) = *c else { continue };
        place[j] = Some(kept[..n].iter().position(|&k| k == c).unwrap_or_else(|| {
            kept[n] = c;
            n += 1;
            n - 1
        }));
    }
    let at_of = |m: u8| place.get(m.trailing_zeros() as usize).copied().flatten();
    Some(at_of(mu)? / 2 == at_of(mv)? / 2)
}

/// Lanes `a` and `b` are two nodes of one 16-bit `fadd`, `fmul` or `ffma`
/// vector instruction of one unrolled loop's pass ([`Fs::loop_lane`]),
/// each its own lanes: Some(their nodes). The walk makes such lanes apart,
/// so [`Fs::same_op`] does not see them as one operation.
pub(super) fn loop_pair(f: &Fs<'_>, a: Val, b: Val) -> Option<(u16, u16)> {
    let (Val::Lane(u, _), Val::Lane(v, _)) = (a, b) else { return None };
    let (at, mu) = *f.loop_lane.get(u as usize)?;
    let (bt, mv) = *f.loop_lane.get(v as usize)?;
    let (nu, nv) = (f.nir.nodes[u as usize], f.nir.nodes[v as usize]);
    let op = matches!(f.alu_of(a), Some((Alu::Fadd | Alu::Fmul | Alu::Ffma, _)));
    (u != v
        && op
        && at != u16::MAX
        && at == bt
        && f.pass[u as usize] == f.pass[v as usize]
        && mu != 0
        && mv != 0
        && mu & mv == 0
        && nu.kind == nv.kind
        && nu.bits == 16
        && nv.bits == 16)
        .then_some((u, v))
}

/// Lane `v` is one node for both lanes of an aligned pair of a 16-bit
/// `fadd`, `fmul` or `ffma` vector instruction of a loop's pass
/// ([`Fs::loop_vec2`]): Mesa's `vec2` of that pair, an operation of two
/// lanes on its sources read in both halves (`.xx`), fused as one
/// (gm2_ideasspec_1's x and y of lamp 1, `ffma %50.xx, (0.3, 0.5,
/// 1.0).xx, %33.xx`: `FMA.v2f16 r1, r0.h00, u5.w0, r4.h00`), not one lane
/// read twice.
pub(super) fn loop_vec2_op(f: &Fs<'_>, v: Val) -> bool {
    matches!(v, Val::Lane(n, _) if f.loop_vec2(n as usize) && f.nir.nodes[n as usize].bits == 16)
        && matches!(f.alu_of(v), Some((Alu::Fadd | Alu::Fmul | Alu::Ffma, _)))
}

/// Lane `v` is read by lanes of one vector instruction of one loop's pass
/// alone ([`loop_pair`]'s, at least one) and the colour does not store it:
/// Mesa's product of that instruction is read by one sum, the vector one,
/// before `nir_lower_alu_width` splits it, so the late fusion takes it
/// (gm2_ideasspec_2's lamp 2 `p * (0.2, 0.2, 0.2, 1.0)`, whose x, y and z
/// the walk keeps as one node: `%72 = ffma %70.xx, (0.2, 1.0).xx, %52` and
/// `%74 = ffma %70.xx, (0.2, 1.0), %73`).
pub(super) fn loop_used_once(f: &Fs<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    if f.colour.is_some_and(|c| c.contains(&v)) {
        return false;
    }
    let mut reader = None;
    for (k, nd) in f.nir.nodes[..f.nir.n].iter().enumerate() {
        if f.live[k / 64] >> (k % 64) & 1 == 0
            || !nd.src[..nd.arity().min(3)].iter().any(|s| matches!(*s, Val::Lane(x, _) if x == n))
        {
            continue;
        }
        let (at, _) = f.loop_lane[k];
        let key = (at, f.pass[k]);
        if at == u16::MAX || reader.is_some_and(|r| r != key) {
            return false;
        }
        reader = Some(key);
    }
    reader.is_some()
}

/// Two lanes of a [`loop_pair`] that `nir_opt_vectorize` leaves one lane
/// each: a constant source of theirs falls in two aligned pairs
/// ([`loop_const_pair`]), or a sum's product that the late fusion takes
/// ([`loop_used_once`]) has such a constant. Mesa fuses each lane's
/// `fadd(a, fmul(b, #k))` before it vectorises, so the `ffma`s keep the
/// product's constant (gm2_ideasspec_2's lamp 1 z and w: `%53 = ffma %50,
/// %51.y, %33` and `%54 = ffma %50, %51.z, %33`, `FMA.v2f16 r8, r6.h00,
/// 0x38000000.h11, r4.h00` and `FMA.v2f16 r4, r6^.h00, 0x3C000000.h11,
/// r4^.h00`).
pub(super) fn loop_pair_apart(f: &Fs<'_>, u: u16, v: u16) -> bool {
    let consts_apart = |u: u16, v: u16| {
        let (nu, nv) = (f.nir.nodes[u as usize], f.nir.nodes[v as usize]);
        (0..nu.arity().min(3)).any(|s| {
            matches!((nu.src[s], nv.src[s]), (Val::Const(x), Val::Const(y)) if x != y)
                && loop_const_pair(f, u, v, s) == Some(false)
        })
    };
    if consts_apart(u, v) {
        return true;
    }
    let (nu, nv) = (f.nir.nodes[u as usize], f.nir.nodes[v as usize]);
    if !matches!(f.alu_of(Val::Lane(u, 0)), Some((Alu::Fadd, _))) {
        return false;
    }
    (0..2).any(|s| {
        let (p, q) = (nu.src[s], nv.src[s]);
        p != q
            && matches!(f.alu_of(p), Some((Alu::Fmul, _)))
            && loop_used_once(f, p)
            && loop_used_once(f, q)
            && loop_pair(f, p, q).is_some_and(|(x, y)| consts_apart(x, y))
    })
}

/// [`mates`] for the lanes of one vector `fadd`, `fmul`, `ffma`, `fmin` or
/// `fmax` ([`vector_lanes`]) whose own pairs, lanes `2h` and `2h + 1`, cannot
/// share their sources: `nir_lower_alu_width` leaves the instruction as
/// scalar operations and `nir_opt_vectorize` pairs each with the first
/// earlier one still alone whose sources it shares, each source pair the
/// same value, two constants, one aligned pair of one varying's components
/// (`alu_srcs_equal`'s `swizzle[0] & ~1`). Two computed lanes are never
/// shared: an operation on a computed vector keeps its own pairs, each
/// source the `vec2` of its two lanes (the same reference's `color * 0.5`
/// after it). dEQP's operator harness reads `in0 = v_in0.yzwx`: of
/// `++in0`'s four sums the first and the last share the varying's (x, y)
/// and the middle two its (z, w) (deqp_fclres_swz_inc_vec4_mp: `FADD.v2f16
/// r0, r0^.h10, 0x3C000000.h11` and `FADD_IMM.v2f16 r1, r1^, #0x3C003C00`,
/// then the colour's words `MKVEC.v2i16 r2, r0.h0, r1.h0` and `MKVEC.v2i16
/// r0, r1^.h1, r0^.h1`). A lane that shares with none is an operation of
/// one lane (deqp_highpfs_pt_add_vec4's `v_in0.yzwx + v_in1.wzyx`, four
/// `FADD.v2f16` of one lane each). An instruction whose own pairs share
/// their sources is left as it was ([`lane_tree`]).
/// The lanes of the vector `fadd`, `fmul`, `ffma` ([`Fs::pair_lane`]),
/// `fmin`, `fmax`, or `sin`, `cos`, `log2` or `pow` of a varying's lanes
/// ([`raw_transc`]; `pow`'s: deqp_ffwd_pow_pow_mediump_vec3) that 16-bit
/// lane `v` is one of, and their count.
pub(super) fn vector_lanes(f: &Fs<'_>, v: Val) -> Option<([Val; 4], usize)> {
    if let Some((lanes, _, w)) = f.pair_lane(v, None) {
        return Some((lanes, w));
    }
    if let Some(l) = halfswap::operand_lanes(f, v) {
        return Some(l);
    }
    let Val::Lane(n, 0) = v else { return None };
    let kernel = raw_transc(f, v);
    if f.nir.nodes[n as usize].bits != 16 || !(kernel || matches!(f.alu_of(v), Some((Alu::Fmin | Alu::Fmax, _)))) {
        return None;
    }
    let o = f.origin[n as usize] as usize;
    let w = usize::from(*f.ir_comps.get(o)?).min(4);
    let lanes = *f.ir_vals.get(o)?;
    (w > 1 && lanes[..w].contains(&v)).then_some((lanes, w))
}

pub(super) fn vector_mates(
    f: &Fs<'_>,
    mate: &mut [Option<(u16, u16)>; MAX_NODES],
    apart: &mut [bool; MAX_NODES],
) -> bool {
    let mut two_loads = false;
    let mut order = [0u16; MAX_NODES];
    let mut n = 0;
    for k in 0..f.nir.n.min(MAX_NODES) {
        let v = Val::Lane(k as u16, 0);
        if f.live[k / 64] >> (k % 64) & 1 != 0 && vector_lanes(f, v).is_some() {
            order[n] = k as u16;
            n += 1;
        }
    }
    order[..n].sort_unstable_by_key(|&k| (f.key(Val::Lane(k, 0)), k));
    let is_live = |m: u16| f.live[m as usize / 64] >> (m as usize % 64) & 1 != 0;
    let mut seen = [false; MAX_NODES];
    for &first in &order[..n] {
        if seen[first as usize] {
            continue;
        }
        let Some((lanes, w)) = vector_lanes(f, Val::Lane(first, 0)) else { continue };
        for l in &lanes[..w] {
            if let Val::Lane(m, 0) = *l {
                seen[m as usize] = true;
            }
        }
        let Some((op, _)) = f.alu_of(lanes[0]) else { continue };
        /* every lane its own node of the one operation */
        let mut nodes = [0u16; 4];
        let mut distinct = w >= 2;
        for i in 0..w {
            match (lanes[i], f.alu_of(lanes[i])) {
                (Val::Lane(m, 0), Some((o, _))) if o == op && !nodes[..i].contains(&m) => nodes[i] = m,
                _ => distinct = false,
            }
        }
        if !distinct || nodes[..w].iter().any(|&m| mate[m as usize].is_some()) {
            continue;
        }
        /* the front end's `ffma` of a computed operand (`reflect`'s `I - 2.0
         * * d * N`) is Mesa's product and difference, fused per lane after
         * the pairing (deqp_arith_op_geometric_reflect_fs_mediump: two
         * `FMA.v2f16` products, their `MKVEC.v2i16`, two `FADD.v2f16`, and
         * the third lane one fused `FMA.v2f16`): not modelled, left as it
         * was. `mix` of three varyings' lanes is drawn
         * (deqp_arith_op_common_mix_fs_mediump) */
        let computed = |m: u16| f.nir.nodes[m as usize].src[..op.arity()].iter().any(|&x| f.alu_of(x).is_some());
        /* nor is a `min` or `max` of computed lanes (`clamp`'s `min` of its
         * `max`: [`mates`], [`vectorise`]'s `mated_apart` arm) */
        if matches!(op, Alu::Ffma | Alu::Fmin | Alu::Fmax) && nodes[..w].iter().any(|&m| computed(m)) {
            continue;
        }
        /* two lanes of one varying, bare: Some(one aligned pair of its
         * components) */
        let lanes_of_one = |a: Val, b: Val| match (f.alu_of(a), f.alu_of(b), f.input_lane(a), f.input_lane(b)) {
            (None, None, Some((v, i)), Some((u, j))) if v == u && (v as usize) < MAX_VARYINGS => Some(i / 2 == j / 2),
            /* two components of an fp16 uniform: one word of the block
             * ([`mates`]' rule) */
            (None, None, None, None) if f.uniform_dword(a).is_some() && f.uniform_dword(b).is_some() => {
                let (d, e) = (f.uniform_dword(a)?, f.uniform_dword(b)?);
                (d != e).then_some(d / 2 == e / 2)
            }
            /* two lanes of one computed vector, read through a swizzle
             * (deqp_irdef_mat4_mat4's `res[0].xyz + res[1].yzw`: the first
             * two sums read `res[1]`'s y and z, no aligned pair, and are
             * one lane each) */
            (Some(_), Some(_), ..) => match (a, b) {
                (Val::Lane(x, 0), Val::Lane(y, 0)) if x != y && f.origin[x as usize] == f.origin[y as usize] => {
                    let o = f.origin[x as usize] as usize;
                    let v = f.ir_vals.get(o)?;
                    let at = |l: Val| v.iter().position(|&q| q == l);
                    Some(at(a)? / 2 == at(b)? / 2)
                }
                _ => None,
            },
            _ => None,
        };
        /* lanes that are not each other's own pair share one value (a
         * scalar operand in every lane) or one aligned pair */
        let shares = |x: u16, y: u16| {
            let (sx, sy) = (f.nir.nodes[x as usize].src, f.nir.nodes[y as usize].src);
            (0..op.arity()).all(|s| sx[s] == sy[s] || lanes_of_one(sx[s], sy[s]) == Some(true))
                && (0..op.arity()).any(|s| sx[s] != sy[s])
        };
        /* source `s` of every lane is a bare lane of one varying: the
         * varying read through a swizzle (the harness's `in0 =
         * v_in0.yzwx`). A vector the shader builds of lanes and a constant
         * (`vec4(v.z, v.x, v.y, 1.0) * 0.5`, deqp_mixprec3_mp_vec3_scale's
         * `MKVEC.v2i16 r1, r1^.h0, r0.h0` under one `FMA.v2f16`) is one
         * value and keeps its own pairs */
        let swizzled = |s: usize| {
            let loc = |m: u16| {
                let v = f.nir.nodes[m as usize].src[s];
                f.input_lane(v).filter(|&(l, _)| f.alu_of(v).is_none() && (l as usize) < MAX_VARYINGS).map(|(l, _)| l)
            };
            loc(nodes[0]).is_some() && nodes[..w].iter().all(|&m| loc(m) == loc(nodes[0]))
        };
        /* the instruction's own pair reads, per source, components `2h`
         * and `2h + 1` of one vector: an aligned pair unless the vector is
         * a varying or a computed vector read through a swizzle (a vector
         * the shader builds, `c + vec4(e, 1.5, f, -5.5)`, is one value:
         * deqp_newtext_link_bexpr85's `MKVEC.v2i16 r0, r0^.h0, u2.w0.h0`
         * under `FADD.v2f16 r0, r1^, r0^`), and both lanes are read */
        /* an unread lane and a computed vector's swizzle are measured on
         * sums alone (the `mat4` column sums): a product of a varying's
         * column and a uniform's with an unread lane is Mesa's fused
         * `FMA.v2f16` chain in another order (deqp_fsunires_mat4_compmult_dyn),
         * left as it was */
        let product = |m: u16| {
            f.nir.nodes[m as usize].src[..2].iter().any(|&x| matches!(f.alu_of(x), Some((Alu::Fmul | Alu::Ffma, _))))
        };
        /* nor a sum of products, which the late fusion makes `ffma`s
         * (deqp_fsunires_mat4_div_mat4) */
        let sum = op == Alu::Fadd && !nodes[..w].iter().any(|&m| product(m));
        /* a sum of two varyings' lanes with an unread lane (`v_m0 + v_m1`
         * of two `mat4`, `v_mat4 + v_coords`): the link packs those
         * varyings otherwise than this back end does, or the vertex
         * stage's words differ (deqp_irindex3_mat4_mat4,
         * deqp_irindex_mat4_pair_unread); [`select`] keeps such a shader
         * refused */
        let lane = |x: Val| f.alu_of(x).is_none() && f.varying_lane(x);
        let bare = |x: Val| lane(x) || matches!(f.alu_of(x), Some((Alu::Fneg, [y, ..])) if lane(y));
        if op == Alu::Fadd
            && nodes[..w].iter().any(|&m| !is_live(m))
            && nodes[..w].iter().any(|&m| f.nir.nodes[m as usize].src[..2].iter().all(|&x| bare(x)))
        {
            two_loads = true;
        }
        let own = |x: u16, y: u16| {
            let (sx, sy) = (f.nir.nodes[x as usize].src, f.nir.nodes[y as usize].src);
            (!sum || (is_live(x) && is_live(y)))
                && (0..op.arity()).all(|s| {
                    lanes_of_one(sx[s], sy[s]) != Some(false)
                        || if f.alu_of(sx[s]).is_none() { !swizzled(s) } else { !sum }
                })
        };
        /* a kernel's lanes on the load's fp32 words are narrowed in these
         * pairs whatever their own are (deqp_arithres_fsvec_*) */
        let kernel = matches!(op, Alu::Fsin | Alu::Fcos | Alu::Flog2);
        if !kernel && (0..w / 2).all(|h| own(nodes[2 * h], nodes[2 * h + 1])) {
            continue;
        }
        let mut made = [None::<(u16, u16)>; 4];
        for i in (1..w).filter(|&i| is_live(nodes[i])) {
            let found = (0..i).find(|&j| is_live(nodes[j]) && made[j].is_none() && shares(nodes[j], nodes[i]));
            if let Some(j) = found {
                made[j] = Some((nodes[j], nodes[i]));
                made[i] = made[j];
            }
        }
        for i in 0..w {
            mate[nodes[i] as usize] = made[i];
            apart[nodes[i] as usize] = true;
        }
    }
    two_loads
}

/// Lanes `a` and `b` are lanes of one vector operation ([`vector_lanes`]) that
/// [`vector_mates`] did not pair with each other, in this order:
/// each is its own lane of the word, a half of its pair's operation or an
/// operation of one lane ([`lane_tree`]).
pub(super) fn vector_mated_apart(f: &Fs<'_>, pr: &Pairs, a: Val, b: Val) -> bool {
    let (Val::Lane(na, 0), Val::Lane(nb, 0)) = (a, b) else { return false };
    let Some((lanes, w)) = vector_lanes(f, a) else { return false };
    na != nb
        && lanes[..w].contains(&b)
        && pr.apart.get(na as usize).copied().unwrap_or(false)
        && pr.mate.get(na as usize).copied().flatten() != Some((na, nb))
}
