// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 16-bit vectorisation, fusion and integer colour passes, and the
//! conversion of inputs.

use super::*;

/// What `nir_opt_vectorize` compares of an fp16 lane `v` read by an
/// operation (`alu_srcs_equal`, nir_opt_vectorize.c:166-175): a constant,
/// or the value it is a lane of and that lane's aligned pair. A uniform's
/// component is a lane of its load (its uniform's first word in the fp16
/// block), the pair its word.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LaneKey {
    Const,
    Def(u32, u16),
}

pub(super) fn lane_key(f: &Fs<'_>, v: Val) -> Option<LaneKey> {
    match v {
        Val::Const(_) => Some(LaneKey::Const),
        Val::Lane(n, c) => match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Uniform { dword, .. }, bits: 16, .. } => {
                let (w, _, base) = f.ubo.half(dword)?;
                Some(LaneKey::Def(1 << 16 | u32::from(base), w))
            }
            NirNode { bits: 16, .. } => Some(LaneKey::Def(u32::from(n), u16::from(c / 2))),
            /* a select's 32-bit integer mask in a loop unrolled by the
             * array it reads ([`read16`]): one mask for both lanes, the
             * `MUX.v2i16`'s `.h00` (deqp_loops2_fs_idx_tmp_vec4_sd's
             * `MUX.v2i16 r6, r6^, u3.w0, r9.h00`) */
            NirNode { kind: Kind::Alu(Alu::Icmp(_)), bits: 32, width: 1, .. } if read16(f) => {
                Some(LaneKey::Def(u32::from(n), 0))
            }
            _ => None,
        },
        _ => None,
    }
}

/// The half lane `v` of [`lane_key`] stands in: a uniform's in its word, a
/// lane's in its value's.
pub(super) fn lane_half(f: &Fs<'_>, v: Val) -> Option<u8> {
    match v {
        Val::Lane(n, c) => match f.nir.nodes[n as usize].kind {
            Kind::Uniform { dword, .. } => f.ubo.half(dword).map(|(_, h, _)| h),
            _ => Some(c % 2),
        },
        _ => None,
    }
}

/// An fp16 compare of `f` reads a conversion of two lanes of two loads
/// the link packed into one slot ([`convert_inputs16`]: dEQP's scalar
/// varyings). Each such compare is a scalar one in Mesa's NIR, which the
/// link's `nir_opt_move` (bifrost_nir.c:889-890) puts right before its
/// first user before `nir_opt_vectorize` runs: the compares then pair in
/// the order their users come (deqp_fsint3_vc_bfib_bvec4: `fneu_pan %4`
/// of `.y` before `fneu_pan %3` of `.x`, after the pairing `fneu_pan
/// %3.yx`, `FCMP_OR.v2f16.ne.m1 r0, r0^.h10, 0x0, 0x0`).
pub(super) fn beside16(f: &Fs<'_>) -> bool {
    let beside = |v: Val| match v {
        Val::Lane(n, _) => matches!(f.nir.nodes[n as usize],
            NirNode { kind: Kind::Alu(Alu::F2f16), width: 2, src: [Val::Lane(a, _), Val::Lane(b, _), _], .. } if a != b),
        _ => false,
    };
    !f.prec.highp
        && f.nir.order[..f.nir.len].iter().any(|&id| {
            matches!(f.nir.nodes[id as usize], NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 16, width: 1, src, .. } if beside(src[0]))
        })
}

/// The 16-bit `inot`s of fp16 `fneu`s Mesa keeps ([`Fs::int_lane`]: a
/// load's lanes compared, `!bvec4(v)`) as they stand when `nir_opt_vectorize`
/// runs: each `inot` of one lane right before the first node that reads it
/// (the `ieq` of `bvec4 == ref` in `lower_reduction`'s order), and the
/// compares of one aligned pair of lanes, which `nir_lower_alu_width` made
/// one `vec2` operation of the vector compare, right before the first of
/// their `inot`s, in lane order. So the pairing makes the compares one
/// operation in lane order and the `inot`s one in the order their readers
/// come, a pair read the other way round (Mesa 26.2.1's NIR of
/// deqp_fsint3_fn_arr_local_bool after `pan_nir_lower_bool_to_bitsize`:
/// `fneu_pan %13` of `.zw` right before `inot %15.x`, `inot %15.y`, then
/// `fneu_pan %12` of `.xy` before `inot %23.y`, `inot %23.x`; after
/// `nir_opt_vectorize`, `inot %20.yx`).
///
/// Mesa vectorises after the link's `nir_opt_move` (bifrost_nir.c:889-890),
/// whose order of two compares that share a user is the other one: that
/// run is made here, before the `inot`s are placed, and the caller makes
/// only the compile's later (true).
pub(super) fn sink_kept_inots(f: &mut Fs<'_>, scratch: &Arena<'_>) -> Result<bool, MaliError> {
    if !masks16(f) {
        return Ok(false);
    }
    let kept = |f: &Fs<'_>, id: usize| {
        matches!(f.nir.nodes[id], NirNode { kind: Kind::Alu(Alu::Inot), bits: 16, width: 1, src: [Val::Lane(m, 0), ..] }
            if matches!(f.nir.nodes[m as usize], NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 16, width: 1, .. }))
    };
    let pos = |f: &Fs<'_>, id: u16| f.nir.order[..f.nir.len].iter().position(|&x| x == id);
    /* move node `id` to right before position `to` of the order */
    let move_to = |f: &mut Fs<'_>, id: u16, to: usize| -> Result<(), MaliError> {
        let from = pos(f, id).ok_or(MaliError::Defect(Defect::IrIndex))?;
        if from < to {
            f.nir.order.copy_within(from + 1..to, from);
            f.nir.order[to - 1] = id;
        } else if from > to {
            f.nir.order.copy_within(to..from, to + 1);
            f.nir.order[to] = id;
        }
        Ok(())
    };
    let first_reader = |f: &Fs<'_>, id: u16| f.nir.uses(id).filter_map(|(u, _)| pos(f, u)).min();
    let mut inots = [0u16; 16];
    let mut ni = 0;
    for &id in &f.nir.order[..f.nir.len] {
        if kept(f, id as usize) && ni < inots.len() {
            inots[ni] = id;
            ni += 1;
        }
    }
    if ni == 0 {
        return Ok(false);
    }
    let ints = int_colour16(f);
    nir::move_compares(&mut f.nir, scratch, ints)?;
    for &id in &inots[..ni] {
        if let Some(r) = first_reader(f, id) {
            let at = f.nir.order[r] as usize;
            if f.nir.block[id as usize] == f.nir.block[at] {
                move_to(f, id, r)?;
                /* and where the reader stands in [`select_highp`]'s events: a
                 * compare at its own first user (`nir_move_comparisons`) */
                let mut o = at;
                for _ in 0..8 {
                    if !matches!(f.nir.nodes[o].kind, Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_))) {
                        break;
                    }
                    match f.nir.uses(o as u16).filter_map(|(u, _)| pos(f, u).map(|q| (q, u))).min() {
                        Some((_, u)) => o = u as usize,
                        None => break,
                    }
                }
                f.origin[id as usize] = f.origin[o];
            }
        }
    }
    /* the compares the `inot`s read, by aligned pair of their lanes */
    let mut cmps = [(0u16, None::<LaneKey>); 16];
    let mut nc = 0;
    for &id in &f.nir.order[..f.nir.len] {
        let nd = f.nir.nodes[id as usize];
        if !matches!(nd, NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 16, width: 1, .. }) {
            continue;
        }
        let read = f.nir.uses(id).next().is_some();
        if !read || !f.nir.uses(id).all(|(u, _)| kept(f, u as usize)) || nc == cmps.len() {
            continue;
        }
        cmps[nc] = (id, lane_key(f, nd.src[0]));
        nc += 1;
    }
    let mut done = [false; 16];
    for i in 0..nc {
        if done[i] {
            continue;
        }
        let key = cmps[i].1;
        let group = |j: usize| j == i || (key.is_some() && cmps[j].1 == key);
        let Some(to) = (0..nc).filter(|&j| group(j)).filter_map(|j| first_reader(f, cmps[j].0)).min() else {
            continue;
        };
        let at = f.nir.order[to];
        /* in lane order (their order now), right before the first reader */
        for j in (0..nc).filter(|&j| group(j)) {
            done[j] = true;
            if f.nir.block[cmps[j].0 as usize] != f.nir.block[at as usize] {
                continue;
            }
            let to = pos(f, at).ok_or(MaliError::Defect(Defect::IrIndex))?;
            move_to(f, cmps[j].0, to)?;
            f.origin[cmps[j].0 as usize] = f.origin[at as usize];
        }
    }
    Ok(true)
}

/// `nir_opt_vectorize` (nir_opt_vectorize.c:650-710) with
/// `bi_vectorize_filter`'s width 2 at 16 bits (bifrost_nir.c:106-179) over
/// the fp16 operations of a mediump shader [`select_highp`] flattens
/// ([`guarded16`]): in program order, each one-lane operation looks for
/// an earlier one left unpaired whose operation is the same and whose every
/// source is a lane of the same value in the same aligned pair, or a
/// constant where the other's is one (`instrs_equal`, :226-272); found,
/// the two are one operation of two lanes where the earlier stood
/// (`instr_try_combine_alu`, :548-612), the earlier's readers reading its
/// lane 0 and the later's its lane 1 (`rewrite_uses`, :333-391). A source
/// of the pair is the value's halves through a swizzle ([`Val::Pair`]),
/// two constants one word of two fp16 halves. Every constant of an fp16
/// node is its fp16 value after (`_mesa_float_to_half`). Measured:
/// cflow_71_deadloop's `FMA.v2f16 r0, u2.w0, u2.w1, ..` of `u_k.x * 3.0`
/// and `u_k.y * 2.0`, and its compares of passes 0 and 1, 2 and 3, 4 and
/// 5, in that order (`FCMP_OR.v2f16.lt.m1 r3, u4.w0, r1.h00, 0x0`).
///
/// In a loop unrolled by the array it reads ([`read16`]) a lone product
/// that only sums read is no candidate: Mesa's optimisation loop fuses it
/// into its sum (`fuse_ffma16`, nir_opt_algebraic.py) before it
/// vectorises, and the passes' `ffma`s chain, one reading the other
/// (deqp_loops2_fs_idx_tmp_float_dldl: three `FMA.v2f16` of `.h00`
/// lanes, none paired). A product of a vector's lanes is one operation
/// already, paired as it stands (deqp_loops2_fs_idx_tmp_vec4_sd).
pub(super) fn vectorize16(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let only_summed = |f: &Fs<'_>, id: usize| {
        let mut sums = 0;
        for &u in &f.nir.order[..f.nir.len] {
            let nd = f.nir.nodes[u as usize];
            let reads = nd.src.iter().any(|s| matches!(*s, Val::Lane(n, _) if n as usize == id));
            if reads && nd.kind != Kind::Alu(Alu::Fadd) {
                return false;
            }
            sums += usize::from(reads);
        }
        sums > 0
    };
    /* a lane of a store at the counter's index into a mediump vector a
     * kept loop carries (`tmp[i] = coords.x`; [`walk_kept_loop`]'s phis):
     * an fp16 select of the phi's lane on the 32-bit mask of its index's
     * compare. Mesa's pair has the `vec2` of the two masks as its
     * condition (`nir_opt_vectorize` makes the vector of differing
     * sources: deqp_loops_undef_vec2_direct_fs's `MKVEC.v2i16 r3, r3^.h0,
     * r4^.h0`, `MUX.v2i16 r1, r1^, r0.h00, r3^`) */
    let phi_store = |f: &Fs<'_>, id: usize| match f.nir.nodes[id] {
        NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 16, width: 1, src: [c, y, z] } => {
            !read16(f)
                && matches!(c, Val::Lane(n, 0) if matches!(
                    f.nir.nodes[n as usize],
                    NirNode { kind: Kind::Alu(Alu::Icmp(_)), bits: 32, width: 1, .. }
                ))
                && lane_key(f, y).is_some()
                && matches!(z, Val::Lane(n, _) if matches!(
                    f.nir.nodes[n as usize],
                    NirNode { kind: Kind::Phi, bits: 16, width: 2, .. }
                ))
        }
        _ => false,
    };
    let pairable = |f: &Fs<'_>, id: usize| match f.nir.nodes[id] {
        NirNode { kind: Kind::Alu(op), bits: 16, width: 1, src } => {
            !matches!(op, Alu::Vec2 | Alu::F2f16 | Alu::Frcp | Alu::Frsq)
                && (src[..op.arity()].iter().all(|&v| lane_key(f, v).is_some()) || phi_store(f, id))
        }
        _ => false,
    };
    /* two products of one IR operation (a vector's lanes) in one pass */
    let one_op = |f: &Fs<'_>, a: usize, b: usize| f.origin[a] == f.origin[b] && f.pass[a] == f.pass[b];
    /* two products outside every pass (a matrix's columns stored before
     * the loop that reads them) stand in one block when bifrost's loop
     * first vectorises, an iteration before `nir_opt_algebraic` could fuse
     * either (bifrost_nir.c:227-239): they pair, and a pair two sums read
     * is no `ffma` (msub_vec_mat3's `FMA.v2f16 r2, r0.h10, u2.w1, 0x0.neg`
     * of `coords.y * 0.5` and `coords.x * 0.25`) */
    let outside = |f: &Fs<'_>, a: usize, b: usize| f.pass[a] == 0 && f.pass[b] == 0;
    let fused = |f: &Fs<'_>, a: usize, b: usize| {
        read16(f)
            && f.nir.nodes[a].kind == Kind::Alu(Alu::Fmul)
            && !one_op(f, a, b)
            && !outside(f, a, b)
            && (only_summed(f, a) || only_summed(f, b))
    };
    /* a select of [`read16`]'s ladder whose side is a lane of a varying's
     * conversion, where the selects on its mask read more than one pair of
     * those lanes (a `vec4` local's level next to the varying it starts
     * as): Mesa leaves its lanes apart, `MUX.v2i16 r5, r0.h00, r2.h00,
     * r4.h00` and the next three, then the outer level too, whose sides
     * are those lanes (deqp_loops2_fs_idx_tmp_vec4_sd). A `vec2` local's
     * pairs (deqp_gaps_loops_fs_kept_for_index's `MUX.v2i16 r0, r0^, r1^,
     * r2^.h00`). So does a select no unrolled pass made, the ladder of a
     * read at a run-time index outside a loop (deqp_idx_read16_tmp_vec4's
     * `MUX.v2i16 r10, r2, r0, r9.h00` and `MUX.v2i16 r9, r3, r1,
     * r9^.h00` of a `vec4` element next to the varying) */
    let converted = |f: &Fs<'_>, v: Val| match v {
        Val::Lane(n, c) => match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::F2f16), src, width, .. } => {
                let s = if width == 2 { src[c as usize & 1] } else { src[0] };
                f.input_lane(s).map(|(loc, k)| (loc, k / 2))
            }
            _ => None,
        },
        _ => None,
    };
    let wide_varying = |f: &Fs<'_>, id: usize| {
        let NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, ..], bits: 16, .. } = f.nir.nodes[id] else {
            return false;
        };
        if !read16(f) || f.pass[id] == 0 || !f.nir.nodes[id].src[1..].iter().any(|&v| converted(f, v).is_some()) {
            return false;
        }
        let mut pairs = [None::<(u8, u8)>; 2];
        for &u in &f.nir.order[..f.nir.len] {
            let nd = f.nir.nodes[u as usize];
            if nd.kind != Kind::Alu(Alu::Bcsel) || nd.src[0] != c {
                continue;
            }
            for p in nd.src[1..].iter().filter_map(|&v| converted(f, v)) {
                if pairs[0].is_none_or(|q| q == p) {
                    pairs[0] = Some(p);
                } else {
                    pairs[1] = Some(p);
                }
            }
        }
        pairs[1].is_some()
    };
    /* a scalar select of 1.0 and 0.0 is `b2f16` by then (`bcsel(a, 1.0,
     * 0.0)`, nir_opt_algebraic.py), another operation than a select: the
     * two stay apart (deqp_fsint3_seqstmt's `out0 = 1.0, out1 = 0.0` under
     * `if`: `MUX.v2i16 r1, 0x3C000000.h11, 0x0, r0.h00` of `out1`, `out0`'s
     * `MUX.v2i16 r0, 0x0, 0x3C000000.h11, r0^.h00` later). A lane of a
     * local vector's select ([`Fs::vsel`]) is Mesa's vector `bcsel` */
    let b2f = |f: &Fs<'_>, a: usize| {
        matches!(
            f.nir.nodes[a],
            NirNode { kind: Kind::Alu(Alu::Bcsel), src: [_, Val::Const(F32_ONE), Val::Const(0)], .. }
        ) && !f.is_vsel(Val::Lane(a as u16, 0))
    };
    /* lanes 2k and 2k + 1 of one vector select of the ladder of a read at
     * a run-time index outside a loop: the select is a vector when Mesa
     * makes it (`nir_opt_peephole_select` of the `if`s of
     * `nir_lower_indirect_derefs`, after the front end scalarised the
     * rest), and `nir_lower_alu_width` cuts it into its `vec2`s whatever
     * their sides are; a side of two values is their `vec2`
     * (deqp_idx_read16_mat3: a column of `mat3`, `vec3(coords.yzwx) *
     * 0.5`, whose products pair as `.zw` and `.yx`; `MKVEC.v2i16 r8,
     * r4.h0, r3.h0`, then `MUX.v2i16 r5, r4, r8, r5^.h00` and the third
     * lane's `MUX.v2i16 r9, r4.h11, r3.h11, r5.h00`) */
    let lane_of = |f: &Fs<'_>, id: usize| {
        (0..id).filter(|&o| f.nir.nodes[o].kind == Kind::Alu(Alu::Bcsel) && one_op(f, o, id)).count()
    };
    let value16 = |f: &Fs<'_>, v: Val| match v {
        Val::Lane(n, _) => matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(_), bits: 16, .. }),
        _ => false,
    };
    let chunk = |f: &Fs<'_>, a: usize, b: usize| {
        let (x, y) = (f.nir.nodes[a], f.nir.nodes[b]);
        read16(f)
            && x.kind == Kind::Alu(Alu::Bcsel)
            && f.pass[a] == 0
            && one_op(f, a, b)
            && x.src[0] == y.src[0]
            && matches!(x.src[0], Val::Lane(n, 0) if matches!(
                f.nir.nodes[n as usize],
                NirNode { kind: Kind::Alu(Alu::Icmp(_)), bits: 32, width: 1, .. }
            ))
            && lane_of(f, a) % 2 == 0
            && lane_of(f, b) == lane_of(f, a) + 1
            && (1..3).all(|s| {
                lane_key(f, x.src[s]) == lane_key(f, y.src[s]) || (value16(f, x.src[s]) && value16(f, y.src[s]))
            })
    };
    /* two lanes of a `?:` of `bvec`s on one `bool` ([`super::fselect::
     * select_bool`]): Mesa's vector `bcsel`, cut into its `vec2`s by
     * `nir_lower_alu_width` whatever its arms are; an arm of two compares
     * that did not pair is their `vec2` (deqp_c1_fselect_bvec2: `MKVEC.v2i16
     * r1, r2^.h0, r1^.h0` of `in2`, `MUX.v2i16 r0, r1^, r0^, r2^.h00`) */
    let bool_select_pair = |f: &Fs<'_>, a: usize, b: usize| {
        super::fselect::select_bool(f, Val::Lane(a as u16, 0))
            && super::fselect::select_bool(f, Val::Lane(b as u16, 0))
            && f.nir.nodes[a].src[0] == f.nir.nodes[b].src[0]
            && one_op(f, a, b)
    };
    let (chunks, nchunks) = sum_chunks16(f);
    let chunk_of = |n: usize| chunks[..nchunks].iter().find(|c| c.0 as usize == n || c.1 as usize == n);
    /* a lit colour beside highp taps ([`lit_taps`]): a vector's first two
     * lanes read two conversions ([`conv_pair16`]) */
    let lit = lit_taps(f);
    let same = |f: &Fs<'_>, a: usize, b: usize| {
        let (x, y) = (f.nir.nodes[a], f.nir.nodes[b]);
        let Kind::Alu(op) = x.kind else { return false };
        /* a lane of a pair `nir_lower_alu_width` left whole pairs with
         * its other lane alone ([`sum_chunks16`]) */
        if let Some(c) = chunk_of(a).or(chunk_of(b)) {
            return *c == (a as u16, b as u16);
        }
        x.kind == y.kind
            && b2f(f, a) == b2f(f, b)
            && ((0..op.arity()).all(|s| {
                lane_key(f, x.src[s]) == lane_key(f, y.src[s])
                    || int_pair16(f, x.src[s], y.src[s])
                    || frame16(f, x.src[s], y.src[s])
                    || (lit && one_op(f, a, b) && conv_pair16(f, x.src[s], y.src[s]))
                    || (one_op(f, a, b) && straddle16(f, x.src[s], y.src[s]))
                    || (one_op(f, a, b) && beside_pair16(f, x.src[s], y.src[s]))
            }) || chunk(f, a, b)
                || lane_const16(f, a, b)
                || bool_select_pair(f, a, b)
                || (phi_store(f, a)
                    && phi_store(f, b)
                    && (1..3).all(|s| lane_key(f, x.src[s]) == lane_key(f, y.src[s]))
                    && matches!(
                        (
                            f.nir.order[..f.nir.len].iter().position(|&o| Val::Lane(o, 0) == y.src[0]),
                            f.nir.order[..f.nir.len].iter().position(|&o| o as usize == a),
                        ),
                        (Some(p), Some(q)) if p < q
                    )))
            && !fused(f, a, b)
            && !wide_varying(f, a)
    };
    let half = |b: u32| f16_rtne(b).map(u32::from).ok_or(MaliError::Fp16Inexact);
    let swz = |lo: u8, hi: u8| match (lo, hi) {
        (0, 0) => Swz::H00,
        (1, 1) => Swz::H11,
        (0, _) => Swz::H01,
        _ => Swz::H10,
    };
    let mut pending = [0u16; MAX_NODES];
    let mut np = 0;
    let mut k = 0;
    while k < f.nir.len {
        let b = f.nir.order[k] as usize;
        k += 1;
        if !pairable(f, b) {
            continue;
        }
        let Some(j) = (0..np).find(|&j| same(f, pending[j] as usize, b)) else {
            pending[np] = b as u16;
            np += 1;
            continue;
        };
        let a = pending[j] as usize;
        pending.copy_within(j + 1..np, j);
        np -= 1;
        if !f.nir.dominates(f.nir.block[a], f.nir.block[b]) {
            pending[np] = b as u16;
            np += 1;
            continue;
        }
        let (x, y) = (f.nir.nodes[a], f.nir.nodes[b]);
        let Kind::Alu(op) = x.kind else { return Err(MaliError::Defect(Defect::IrIndex)) };
        let mut src = [Val::Undef; 3];
        for s in 0..op.arity() {
            src[s] = match (x.src[s], y.src[s]) {
                (Val::Const(p), Val::Const(q)) => Val::Const(half(p)? | half(q)? << 16),
                /* two texels of an fp16 look-up's word ([`multi16`]): the
                 * word is the `vec2` of its texels ([`Fs::vec16`]), made
                 * once, right after the look-up, which no instruction
                 * stands for */
                (p @ Val::Lane(n, c), Val::Lane(m, d))
                    if n == m && f.nir.nodes[n as usize].kind == Kind::Tex && c / 2 == d / 2 && multi16(f) =>
                {
                    let (lo, hi) = (lane_half(f, p).unwrap_or(0), d % 2);
                    let w = c / 2 * 2;
                    let v = NirNode {
                        kind: Kind::Alu(Alu::Vec2),
                        src: [Val::Lane(n, w), Val::Lane(n, w + 1), Val::Undef],
                        bits: 16,
                        width: 2,
                    };
                    let id = match (0..f.nir.n).find(|&i| f.nir.nodes[i] == v) {
                        Some(i) => i as u16,
                        None => {
                            let pos = f.nir.order[..f.nir.len]
                                .iter()
                                .position(|&o| o == n)
                                .ok_or(MaliError::Defect(Defect::IrIndex))?;
                            let id = f.nir.insert_before(pos + 1, v)?;
                            f.origin[id as usize] = f.origin[n as usize];
                            if pos + 1 < k {
                                k += 1;
                            }
                            id
                        }
                    };
                    Val::Pair(id, swz(lo, hi))
                }
                /* a varying's x and y of two conversions ([`frame16`]):
                 * their `vec2`, one for every pair that reads it, right
                 * before the first */
                (p, q) if frame16(f, p, q) => {
                    let v = NirNode { kind: Kind::Alu(Alu::Vec2), src: [p, q, Val::Undef], bits: 16, width: 2 };
                    let pos = f.nir.order[..f.nir.len]
                        .iter()
                        .position(|&o| o as usize == a)
                        .ok_or(MaliError::Defect(Defect::IrIndex))?;
                    let made = f.nir.order[..pos].iter().copied().find(|&i| f.nir.nodes[i as usize] == v);
                    let id = match made {
                        Some(i) => i,
                        None => {
                            let id = f.nir.insert_before(pos, v)?;
                            f.origin[id as usize] = f.origin[a];
                            f.pass[id as usize] = f.pass[a];
                            if pos < k {
                                k += 1;
                            }
                            id
                        }
                    };
                    Val::Pair(id, Swz::H01)
                }
                /* a lane beside a constant of a [`lane_const16`] pair: their
                 * `vec2`, the constant's fp16 half, right before the pair
                 * (`U16_TO_U32 r5, r1.h0` of `vec2(z, 0.0)`) */
                (p, q)
                    if matches!((p, q), (Val::Lane(..), Val::Const(_)) | (Val::Const(_), Val::Lane(..)))
                        && lane_const16(f, a, b) =>
                {
                    let h = |v: Val| match v {
                        Val::Const(c) => half(c).map(Val::Const),
                        v => Ok(v),
                    };
                    let v = NirNode { kind: Kind::Alu(Alu::Vec2), src: [h(p)?, h(q)?, Val::Undef], bits: 16, width: 2 };
                    let pos = f.nir.order[..f.nir.len]
                        .iter()
                        .position(|&o| o as usize == a)
                        .ok_or(MaliError::Defect(Defect::IrIndex))?;
                    let id = f.nir.insert_before(pos, v)?;
                    f.origin[id as usize] = f.origin[a];
                    f.pass[id as usize] = f.pass[a];
                    if pos < k {
                        k += 1;
                    }
                    Val::Pair(id, Swz::H01)
                }
                /* the masks of a [`phi_store`] pair, or two narrowed
                 * integers' floats ([`int_pair16`]): their `vec2`, right
                 * before the pair */
                /* a vector's two lanes of two conversions ([`conv_pair16`]):
                 * their `vec2`, right before the pair (gm2_bumph_1: `MKVEC.v2i16
                 * r7, r3.h1, r6.h0`, then `FMA.v2f16 r2, r5.neg.h00, r7^, r2^`) */
                (p @ Val::Lane(n, _), q @ Val::Lane(m, _)) if n != m && lit && conv_pair16(f, p, q) => {
                    let v = NirNode { kind: Kind::Alu(Alu::Vec2), src: [p, q, Val::Undef], bits: 16, width: 2 };
                    let pos = f.nir.order[..f.nir.len]
                        .iter()
                        .position(|&o| o as usize == a)
                        .ok_or(MaliError::Defect(Defect::IrIndex))?;
                    let id = f.nir.insert_before(pos, v)?;
                    f.origin[id as usize] = f.origin[a];
                    if pos < k {
                        k += 1;
                    }
                    Val::Pair(id, Swz::H01)
                }
                (Val::Lane(n, 0), Val::Lane(m, 0))
                    if n != m && ((s == 0 && phi_store(f, a)) || int_pair16(f, x.src[s], y.src[s])) =>
                {
                    let v = NirNode {
                        kind: Kind::Alu(Alu::Vec2),
                        src: [Val::Lane(n, 0), Val::Lane(m, 0), Val::Undef],
                        bits: 16,
                        width: 2,
                    };
                    let pos = f.nir.order[..f.nir.len]
                        .iter()
                        .position(|&o| o as usize == a)
                        .ok_or(MaliError::Defect(Defect::IrIndex))?;
                    let id = f.nir.insert_before(pos, v)?;
                    f.origin[id as usize] = f.origin[a];
                    if pos < k {
                        k += 1;
                    }
                    Val::Pair(id, Swz::H01)
                }
                /* an arm of a [`bool_select_pair`] that is two masks: their
                 * `vec2`, right after the later of the two, where the
                 * front end's vector compare stood (Mesa 26.2.1's NIR of
                 * deqp_c1_fselect_bvec2 at the link: the `flt` of each
                 * lane, `vec2`, then the condition's `flt` and the
                 * `bcsel`); a copy the two runs of `nir_opt_move` move
                 * ([`super::fselect::fselect_bools`]) */
                (p @ Val::Lane(n, _), q @ Val::Lane(m, _))
                    if s > 0 && bool_select_pair(f, a, b) && lane_key(f, p) != lane_key(f, q) =>
                {
                    let v = NirNode { kind: Kind::Alu(Alu::Vec2), src: [p, q, Val::Undef], bits: 16, width: 2 };
                    let at = |o: u16| f.nir.order[..f.nir.len].iter().position(|&x| x == o);
                    let pos = at(n).max(at(m)).ok_or(MaliError::Defect(Defect::IrIndex))? + 1;
                    let id = f.nir.insert_before(pos, v)?;
                    f.origin[id as usize] = f.origin[a];
                    if pos < k {
                        k += 1;
                    }
                    Val::Pair(id, Swz::H01)
                }
                /* the side of a [`chunk`] that is two values: their
                 * `vec2`, one for the selects that read it
                 * (`nir_opt_cse`), right before the first; and the two
                 * lanes of a vector of other operations' lanes that a
                 * whole pair reads ([`sum_chunks16`]): their `vec2`,
                 * right before the pair */
                (p @ Val::Lane(..), q @ Val::Lane(..)) if lane_key(f, p) != lane_key(f, q) => {
                    let v = NirNode { kind: Kind::Alu(Alu::Vec2), src: [p, q, Val::Undef], bits: 16, width: 2 };
                    let pos = f.nir.order[..f.nir.len]
                        .iter()
                        .position(|&o| o as usize == a)
                        .ok_or(MaliError::Defect(Defect::IrIndex))?;
                    let made = f.nir.order[..pos].iter().copied().find(|&o| f.nir.nodes[o as usize] == v);
                    let id = match made {
                        Some(id) => id,
                        None => {
                            let id = f.nir.insert_before(pos, v)?;
                            f.origin[id as usize] = f.origin[a];
                            if pos < k {
                                k += 1;
                            }
                            id
                        }
                    };
                    Val::Pair(id, Swz::H01)
                }
                (p @ Val::Lane(n, _), q) => {
                    let (lo, hi) = (lane_half(f, p), lane_half(f, q));
                    Val::Pair(n, swz(lo.ok_or(MaliError::Defect(Defect::IrIndex))?, hi.unwrap_or(0)))
                }
                _ => return Err(MaliError::Defect(Defect::IrIndex)),
            };
        }
        f.nir.nodes[a] = NirNode { kind: x.kind, src, bits: 16, width: 2 };
        for id in 0..f.nir.n {
            for s in f.nir.nodes[id].src.iter_mut() {
                if *s == Val::Lane(b as u16, 0) {
                    *s = Val::Lane(a as u16, 1);
                }
            }
        }
        for r in f.nir.ifs[..f.nir.nifs].iter_mut() {
            if r.cond == Val::Lane(b as u16, 0) {
                r.cond = Val::Lane(a as u16, 1);
            }
        }
        f.nir.order.copy_within(k..f.nir.len, k - 1);
        f.nir.len -= 1;
        k -= 1;
        /* a one-lane phi that took `b` (a kept loop's lone carried lane,
         * `coords = coords.yzx * 0.5`'s `z`, whose next value is now the
         * pair's high half): a phi reads no swizzle, so NIR has the lane's
         * `mov`, the half beside a zero, right after the pair
         * (deqp_lone16phi_rot: `U16_TO_U32 r1, r4^.h1`). Two phis that take
         * the pair's two halves are one phi of two lanes instead
         * ([`pair_phis16`]: deqp_idxloc_fs_uni_vec3, deqp_loops2_fs_idx_uni_vec4) */
        let (lo, hi) = (Val::Lane(a as u16, 0), Val::Lane(a as u16, 1));
        let lone = |nd: &NirNode| matches!(nd, NirNode { kind: Kind::Phi, bits: 16, width: 1, .. });
        let reads = |f: &Fs<'_>, v: Val| f.nir.nodes[..f.nir.n].iter().any(|nd| lone(nd) && nd.src.contains(&v));
        if reads(f, hi) && !reads(f, lo) {
            let pos = f.nir.order[..f.nir.len]
                .iter()
                .position(|&o| o as usize == a)
                .ok_or(MaliError::Defect(Defect::IrIndex))?;
            let mov = NirNode { kind: Kind::Alu(Alu::Vec2), src: [hi, Val::Const(0), Val::Undef], bits: 16, width: 2 };
            /* after the pair: before what follows it in its block, or at
             * the end of the order */
            let id = if pos + 1 < f.nir.len && f.nir.block[f.nir.order[pos + 1] as usize] == f.nir.block[a] {
                f.nir.insert_before(pos + 1, mov)?
            } else {
                return Err(MaliError::LoopMediump);
            };
            f.origin[id as usize] = f.origin[a];
            if pos < k {
                k += 1;
            }
            for nd in f.nir.nodes[..f.nir.n].iter_mut().filter(|nd| lone(nd)) {
                for s in nd.src.iter_mut().filter(|s| **s == hi) {
                    *s = Val::Lane(id, 0);
                }
            }
        }
    }
    /* the one-lane nodes' constants; `pow`'s exponent stays the fp32
     * constant `bi_fexp_32` scales (gm2_refrtex_4's `FMA_RSCALE.f32 r0,
     * 0x42480000, ..`, [`transc_rows`]) */
    for id in 0..f.nir.n {
        let nd = f.nir.nodes[id];
        if let (Kind::Alu(op), 16, 1) = (nd.kind, nd.bits, nd.width) {
            if op == Alu::Fpow {
                continue;
            }
            for s in 0..op.arity() {
                if let Val::Const(c) = nd.src[s] {
                    f.nir.nodes[id].src[s] = Val::Const(half(c)?);
                }
            }
        }
    }
    Ok(())
}

/// The most pairs [`sum_chunks16`] holds.
const MAX_SUM_CHUNKS: usize = 32;

/// The sums of a loop unrolled by the array it reads ([`read16`]) that
/// `nir_lower_alu_width` leaves whole: (lane 2k's node, lane 2k+1's) of one
/// pass's vector `fadd`, each source's two lanes in one aligned pair of
/// one value (`alu_is_swizzled_in_bounds`, nir_lower_alu_width.c:72-86;
/// a `vec3` or `vec4` operation is cut two lanes by two, :392-430, at
/// `bi_vectorize_filter`'s width 2, bifrost_nir.c:107), where a source is
/// the lanes of another vector operation that the walk made lane by lane:
/// a product whose own swizzle is out of bounds, cut into scalars that
/// `nir_opt_vectorize` pairs by the value they read. The sum reads the
/// `vec2` of its two lanes then (msub_vec_mat4's `res += tmp[1]` with
/// `tmp[1] = coords.yzwx * 0.5`: `MKVEC.v2i16 r6, r2.h0, r3.h0` of
/// `y * 0.5` and `z * 0.5`, halves of two products, `FADD.v2f16 r6, r0,
/// r6^`). A sum whose sources are lanes of one node pairs by
/// [`lane_key`] as before.
fn sum_chunks16(f: &Fs<'_>) -> ([(u16, u16); MAX_SUM_CHUNKS], usize) {
    let mut out = ([(0u16, 0u16); MAX_SUM_CHUNKS], 0);
    if !read16(f) {
        return out;
    }
    let sum = |nd: &NirNode| matches!(nd, NirNode { kind: Kind::Alu(Alu::Fadd), bits: 16, width: 1, .. });
    /* (the vector operation, its pass, the lane) of a one-lane node's value */
    let lane_of = |v: Val| -> Option<(u16, u8, usize)> {
        let Val::Lane(n, 0) = v else { return None };
        let nd = f.nir.nodes[n as usize];
        if !matches!(nd, NirNode { kind: Kind::Alu(_), bits: 16, width: 1, .. }) {
            return None;
        }
        let (at, mask) = *f.loop_lane.get(n as usize)?;
        if at != u16::MAX && mask == 0 && sum(&nd) {
            /* a pass's sum the next pass replaced as the local's value:
             * its lane is its place among the pass's sums, as below */
            let pass = f.pass[n as usize];
            let one = |k: usize| sum(&f.nir.nodes[k]) && f.loop_lane[k].0 == at && f.pass[k] == pass;
            return Some((at, pass, (0..n as usize).filter(|&k| one(k)).count()));
        }
        if at != u16::MAX {
            return (mask.count_ones() == 1).then(|| (at, f.pass[n as usize], mask.trailing_zeros() as usize));
        }
        let o = f.origin[n as usize];
        let lanes = f.ir_vals.get(o as usize)?;
        (f.ir_comps.get(o as usize).is_some_and(|&c| c > 1) && lanes.iter().filter(|&&x| x == v).count() == 1)
            .then(|| lanes.iter().position(|&x| x == v).map(|i| (o, 0, i)))?
    };
    for &a in &f.nir.order[..f.nir.len] {
        let x = f.nir.nodes[a as usize];
        let (at, _) = f.loop_lane[a as usize];
        if !sum(&x) || at == u16::MAX || out.1 == MAX_SUM_CHUNKS {
            continue;
        }
        /* the lanes of one pass's `fadd` are the nodes the walk made in
         * lane order */
        let one = |k: usize| sum(&f.nir.nodes[k]) && f.loop_lane[k].0 == at && f.pass[k] == f.pass[a as usize];
        let rank = (0..a as usize).filter(|&k| one(k)).count();
        let Some(b) = (a as usize + 1..f.nir.n).find(|&k| one(k)) else { continue };
        if rank % 2 != 0 || !f.nir.order[..f.nir.len].contains(&(b as u16)) {
            continue;
        }
        let y = f.nir.nodes[b];
        let mut vectors = 0;
        let whole = (0..2).all(|s| {
            let (p, q) = (x.src[s], y.src[s]);
            match (lane_of(p), lane_of(q)) {
                (Some((i, pi, li)), Some((j, pj, lj))) if (i, pi) == (j, pj) && li % 2 == 0 && lj == li + 1 => {
                    vectors += 1;
                    true
                }
                _ => {
                    lane_key(f, p).is_some()
                        && lane_key(f, p) == lane_key(f, q)
                        && (lane_half(f, p), lane_half(f, q)) == (Some(0), Some(1))
                }
            }
        });
        if whole && vectors > 0 {
            out.0[out.1] = (a, b as u16);
            out.1 += 1;
        }
    }
    out
}

/// `p` and `q` are the first two lanes of one varying that two conversions
/// made ([`convert_inputs16`]: the first lane beside the slot before's last,
/// the second its own slot's first): the same operand of a vector
/// operation's first two lanes, which NIR keeps one operation of two lanes
/// over the `vec2` of the two (`nir_lower_alu_width` leaves a 16-bit vec2,
/// `bi_vectorize_filter`). Measured: gm2_bumph_1's `13.0 * dx * v_t`,
/// `vec2 %9.y, %18.x` then `ffma %19, %20, %6`.
fn conv_pair16(f: &Fs<'_>, p: Val, q: Val) -> bool {
    let lane = |v: Val| match v {
        Val::Lane(n, h) => match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 2, src } => {
                f.input_lane(src[h as usize & 1]).map(|l| (n, h, l))
            }
            _ => None,
        },
        _ => None,
    };
    matches!((lane(p), lane(q)), (Some((n, 1, (loc, 0))), Some((m, 0, (l, 1)))) if n != m && loc == l)
}

/// `p` and `q` are two different integers' floats narrowed where a mediump
/// variable takes them (`f2f16(i2f32(a))`, [`Fs::narrow_stored`]), the
/// same operand of two one-lane fp16 operations [`Fs::int_lanes16`] made:
/// `nir_opt_vectorize` pairs the operations over the `vec2` of the two
/// (deqp_fcfp16_ivec4_to_vec2: `MKVEC.v2i16 r0, r1^.h0, r0^.h0` then
/// `FADD.v2f16 r0, r0^, u2.w0.neg` of `vec2(in0) - ref_out0`). So are two
/// lanes of a highp helper's result narrowed at the return
/// ([`super::mod_floor::helper_result`]; gm2_terrarith_9's `MKVEC.v2i16
/// r2, r2^.h0, r3^.h0`, then `FADD.v2f16 r2, r2^, r0.h00`). So are two
/// lanes of a varying array's element read at a run-time index, each the
/// narrowing of its ladder's last `CSEL.u32` ([`varying_select`];
/// deqp_idx_varying_vec2_s_d's `MKVEC.v2i16 r1, r6^.h0, r1^.h0`, then
/// `FADD.v2f16 r1, r1^, r6^`).
fn int_pair16(f: &Fs<'_>, p: Val, q: Val) -> bool {
    let int16 = |v: Val| {
        matches!(v, Val::Lane(n, 0) if matches!(f.nir.nodes[n as usize],
            NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src }
                if f.int_float(src[0]) || super::mod_floor::helper_result(f, src[0]) || varying_select(f, src[0])))
    };
    p != q && int16(p) && int16(q)
}

/// `v` is a 32-bit select of a mediump shader's lanes on an integer
/// compare's mask: a rung of the ladder of a read at a run-time index of
/// a varying array (nir_fs/instr_int.rs), the only 32-bit select of float
/// lanes the walk makes on such a mask.
fn varying_select(f: &Fs<'_>, v: Val) -> bool {
    matches!(v, Val::Lane(n, 0) if matches!(f.nir.nodes[n as usize],
        NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 32, width: 1, src: [c, y, _] }
            if matches!(f.alu_of(c), Some((Alu::Icmp(_), _)))
                && (f.input_lane(y).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS) || varying_select(f, y))))
}

/// `iand(fge(a, b), fge(a, c))`, the first compare one lane used once, is
/// `fge(a, fmax(b, c))` (nir_opt_algebraic.py's `('iand',
/// ('fge(is_used_once,nnan)', a, b), ('fge(nnan)', a, c))`), on the fp16
/// lanes [`vectorize16`] paired: `all(lessThanEqual(diff, vec3(eps)))` of
/// dEQP's `mat3` `isOk` is `iand(iand(z, y), x)` over the pair compare of x
/// and y and z's compare alone, which folds twice into one compare of
/// `fmax(fmax(z, y), x)` (deqp_irdef_mat3_vertex: `FMAX.v2f16 r1, r1^.h00,
/// r0.h11`, `FMAX.v2f16 r0, r1^.h00, r0^.h00`, then `FCMP_OR.v2f16.ge.f1
/// r0, u5.w0, r0^.h00, 0x0`). A `vec2` or `vec4` reduction reads only pair
/// compares, each used twice: no lane is used once, nothing folds
/// (deqp_varylink2_mat2: `FCMP_OR.v2f16.ge.m1`, then `LSHIFT_AND.v2i16`).
pub(super) fn fold_fge_and16(f: &mut Fs<'_>) -> Result<(), MaliError> {
    /* lane `k` of operand `s` of compare `n`: a constant's half, or the
     * lane a pair's swizzle names */
    let lane = |f: &Fs<'_>, n: u16, s: usize, k: u8| -> Option<Val> {
        let nd = f.nir.nodes[n as usize];
        match (nd.width, nd.src[s]) {
            (1, Val::Const(c)) => Some(Val::Const(c & 0xffff)),
            (1, v @ Val::Lane(..)) => Some(v),
            (2, Val::Const(c)) => Some(Val::Const(c >> (16 * u32::from(k)) & 0xffff)),
            (2, Val::Pair(m, swz)) => {
                let (lo, hi) = match swz {
                    Swz::H01 => (0, 1),
                    Swz::H10 => (1, 0),
                    Swz::H00 => (0, 0),
                    Swz::H11 => (1, 1),
                    _ => return None,
                };
                Some(Val::Lane(m, if k == 0 { lo } else { hi }))
            }
            _ => None,
        }
    };
    let fge = |f: &Fs<'_>, v: Val| match v {
        Val::Lane(n, k) => {
            let nd = f.nir.nodes[n as usize];
            (nd.kind == Kind::Alu(Alu::Fcmp(Cmpf::Ge)) && nd.bits == 16 && k < nd.width).then_some((n, k))
        }
        _ => None,
    };
    let once = |f: &Fs<'_>, v: Val| {
        fge(f, v).is_some_and(|(n, _)| {
            f.nir.nodes[n as usize].width == 1
                && f.nir.uses(n).count() == 1
                && !f.nir.ifs[..f.nir.nifs].iter().any(|r| matches!(r.cond, Val::Lane(m, _) if m == n))
        })
    };
    let mut k = 0;
    while k < f.nir.len {
        let id = f.nir.order[k];
        let nd = f.nir.nodes[id as usize];
        k += 1;
        if nd.kind != Kind::Alu(Alu::Iand) || nd.bits != 16 || nd.width != 1 {
            continue;
        }
        let (p, q) = match (once(f, nd.src[0]), once(f, nd.src[1])) {
            (true, _) => (nd.src[0], nd.src[1]),
            (false, true) => (nd.src[1], nd.src[0]),
            _ => continue,
        };
        let (Some((m, 0)), Some((o, j))) = (fge(f, p), fge(f, q)) else { continue };
        let (Some(a), Some(b), Some(a2), Some(c)) =
            (lane(f, m, 0, 0), lane(f, m, 1, 0), lane(f, o, 0, j), lane(f, o, 1, j))
        else {
            continue;
        };
        if a != a2 {
            continue;
        }
        let max = NirNode { kind: Kind::Alu(Alu::Fmax), src: [b, c, Val::Undef], bits: 16, width: 1 };
        let x = f.nir.insert_before(k - 1, max)?;
        f.origin[x as usize] = f.origin[id as usize];
        k += 1;
        f.nir.nodes[id as usize] =
            NirNode { kind: Kind::Alu(Alu::Fcmp(Cmpf::Ge)), src: [a, Val::Lane(x, 0), Val::Undef], bits: 16, width: 1 };
    }
    nir::dce(&mut f.nir, None);
    Ok(())
}

/// `p` and `q` are the conversions ([`convert_inputs16`]) of an aligned
/// pair of one varying's lanes, `i` and `i + 1` with `i` even, that the
/// link's packing put in two conversions (a `mat3`'s column 1 at slot 0's
/// w and slot 1's x): the GLSL front end's operation on the column is one
/// vector operation, which `nir_lower_alu_width` cuts into the column's
/// `vec2` of x and y and its z alone, before the link splits the loads
/// by slot; the pair's operand is then the `vec2` of the two conversions'
/// halves (deqp_irdef_mat3_vertex's `out0[1] - ref_out0[1]`: `V2F32_TO_V2F16
/// r3, r4^, r5^` of slot 1's x and y, `MKVEC.v2i16 r1, r1^.h1, r3.h0`,
/// then `FADD.v2f16 r1, r1^, u3.w0.neg`).
fn straddle16(f: &Fs<'_>, p: Val, q: Val) -> bool {
    let conv = |v: Val| match v {
        Val::Lane(n, c) => match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::F2f16), src, width, .. } => {
                let s = if width == 2 { src[c as usize & 1] } else { src[0] };
                f.input_lane(s).map(|(loc, k)| (n, loc, k))
            }
            _ => None,
        },
        _ => None,
    };
    matches!((conv(p), conv(q)), (Some((n, v, i)), Some((m, w, j)))
        if n != m && v == w && i % 2 == 0 && j == i + 1)
}

/// One-lane nodes `a` and `b` are lanes `2k` and `2k + 1` of one IR vector
/// operation, the same operation, and an operand is a lane on one side and a
/// constant on the other (every other operand pairs as [`vectorize16`]'s
/// `same` pairs it): `nir_lower_alu_width` cuts the vector operation into
/// its `vec2`s whatever the lanes of a source are (bifrost_nir.c:107), so
/// the operand is the `vec2` of the lane and the constant, which no
/// algebraic rule folds lane by lane (dEQP's `mat3_to_mat4` `isOk`:
/// `mat4(in0)[0] - ref_out0[0]` is `vec4(in0[0], 0.0)` minus a column,
/// whose `.zw` is `U16_TO_U32 r5, r1.h0` of `vec2(z, 0.0)`, then
/// `FADD.v2f16 r5, r5^, u2.w1.neg`).
fn lane_const16(f: &Fs<'_>, a: usize, b: usize) -> bool {
    let (x, y) = (f.nir.nodes[a], f.nir.nodes[b]);
    let Kind::Alu(op) = x.kind else { return false };
    let o = f.origin[a];
    if x.kind != y.kind || o != f.origin[b] || f.pass[a] != f.pass[b] {
        return false;
    }
    let Some(lanes) = f.ir_vals.get(o as usize) else { return false };
    if f.ir_comps.get(o as usize).is_none_or(|&c| c < 2) {
        return false;
    }
    let at = |n: usize| lanes.iter().position(|&v| v == Val::Lane(n as u16, 0));
    let (Some(i), Some(j)) = (at(a), at(b)) else { return false };
    if i % 2 != 0 || j != i + 1 {
        return false;
    }
    let mut mixed = false;
    let paired = (0..op.arity()).all(|s| {
        let (p, q) = (x.src[s], y.src[s]);
        match (p, q) {
            (Val::Lane(..), Val::Const(_)) | (Val::Const(_), Val::Lane(..)) => {
                mixed = true;
                lane_key(f, p).is_some() && lane_key(f, q).is_some()
            }
            _ => lane_key(f, p).is_some() && lane_key(f, p) == lane_key(f, q) || straddle16(f, p, q),
        }
    });
    paired && mixed
}

/// `p` and `q` are lanes of two fp16 conversions, one of them the
/// conversion of two loads the link packed into one slot
/// ([`convert_inputs16`]'s `beside`): the same operand of a vector
/// operation's two lanes, which NIR keeps one operation of two lanes over
/// the `vec2` of the two (`nir_lower_alu_width` leaves a 16-bit `vec2`,
/// `bi_vectorize_filter`). Measured: deqp_audit_f1_conv_vec3_float_to_mat2
/// _fs's column 1, `vec2(in0.z, in1)` of `in1` at x and `in0` at y..w:
/// `MKVEC.v2i16 r0, r1^.h1, r0^.h1`, then `FADD.v2f16 r0, r0^, u2.w1.neg`;
/// deqp_fsopform_bm_conv_float_int_vec2's `vec2(in0, in1)` of the packed
/// `in0` and an int's float: `MKVEC.v2i16 r0, r0^.h1, r1^.h0`.
fn beside_pair16(f: &Fs<'_>, p: Val, q: Val) -> bool {
    let conv = |v: Val| match v {
        Val::Lane(n, _) => {
            matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, .. }).then_some(n)
        }
        _ => None,
    };
    let beside = |n: u16| {
        matches!(f.nir.nodes[n as usize],
            NirNode { kind: Kind::Alu(Alu::F2f16), width: 2, src: [x @ Val::Lane(a, _), y @ Val::Lane(b, _), _], .. }
                if a != b && f.input_lane(x).is_some() && f.input_lane(y).is_some())
    };
    matches!((conv(p), conv(q)), (Some(n), Some(m)) if n != m && (beside(n) || beside(m)))
}

/// Mesa's packed dword of each struct-member word the chain of member
/// checks of `f` reads ([`member_chain`]), into [`Fs::packed`]: the GL
/// driver's uniform storage holds the used uniforms in declaration order,
/// one dword a component, nothing aligned (`PackedDriverUniformStorage`,
/// [`UboLayout`]), and a struct whole, every member of it in order, the
/// unused too (measured: deqp_fclane3_uapi_unused_elems's `u_var.m3[1]`
/// loaded at byte 48, after `m0`, `m1`, `m2[3]` and `m3[0]` none of which
/// but `m0` is read; deqp_fclane3_uapi_mixed_scalar_struct's struct at
/// byte 20, after an `ivec4` and a `bool`). [`pair_members16`] pairs the
/// words' narrowings by it. A matrix array member's elements are placed as
/// the matrices they are (deqp_cf2b_chainprod_array's `mat4 m2[3]` and `mat2
/// m3[3]`: `V2F32_TO_V2F16 r1, u12.w0, u12.w1` and on, every column's pairs
/// as `m0`'s; unplaced, each lane was narrowed alone, `FADD.f32 r1.h0,
/// u12.w0, 0x0.neg`).
pub fn member_words(m: &Module<'_>, f: &mut Fs<'_>) {
    use crate::gl::consts::{GL_FLOAT_MAT2, GL_FLOAT_MAT3, GL_FLOAT_MAT4, GL_FLOAT_VEC2, GL_FLOAT_VEC3, GL_FLOAT_VEC4};
    f.npacked = 0;
    let comps = |ty: u16| -> u16 {
        match ty as u32 {
            GL_FLOAT_VEC2 | GL_INT_VEC2 | GL_BOOL_VEC2 => 2,
            GL_FLOAT_VEC3 | GL_INT_VEC3 | GL_BOOL_VEC3 => 3,
            GL_FLOAT_VEC4 | GL_INT_VEC4 | GL_BOOL_VEC4 | GL_FLOAT_MAT2 => 4,
            GL_FLOAT_MAT3 => 9,
            GL_FLOAT_MAT4 => 16,
            _ => 1,
        }
    };
    let top = |name: &str| -> usize { name.find(['.', '[']).unwrap_or(name.len()) };
    let read = |u: &ir::UniformDecl<'_>| {
        f.nir.order[..f.nir.len].iter().any(|&id| match f.nir.nodes[id as usize].kind {
            Kind::Uniform { dword, .. } => dword >= u.dword_off && dword < u.dword_off + u.dwords.max(1),
            _ => false,
        })
    };
    let rows = || m.uniforms.iter().filter(|u| u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK);
    let mut base = 0u16;
    let mut table = [(0u16, 0u16, 0u16); MAX_PACKED];
    let mut n = 0usize;
    for (i, u) in rows().enumerate() {
        let var = &u.name[..top(u.name)];
        /* a variable's first row */
        if rows().take(i).any(|v| &v.name[..top(v.name)] == var) {
            continue;
        }
        let leaves = || rows().filter(|v| &v.name[..top(v.name)] == var);
        if !leaves().any(read) {
            continue;
        }
        let member = u.name.contains('.') && !u.name.starts_with("gl_");
        for v in leaves() {
            let c = comps(v.gl_type);
            if member {
                for id in f.nir.order[..f.nir.len].iter().copied() {
                    let Kind::Uniform { dword: d, .. } = f.nir.nodes[id as usize].kind else { continue };
                    if d < v.dword_off || d >= v.dword_off + v.dwords.max(1) || table[..n].iter().any(|e| e.0 == d) {
                        continue;
                    }
                    let k = d - v.dword_off;
                    /* a matrix's column, an array's element, or the member */
                    let (at, vec) = match (nir::matrix_array(v), nir::matrix_cols(v.gl_type), nir::array_element(v)) {
                        /* a matrix array's element: its columns as a
                         * matrix's, the elements one after another, each
                         * of columns x rows packed dwords */
                        (Some((cols, rows, stride, elem)), ..) => {
                            let (e, w) = (k / elem, k % elem);
                            (e * cols * rows + w / stride * rows + w % stride, e * elem + w / stride * stride)
                        }
                        (None, Some((_, rows, stride)), _) => (k / stride * rows + k % stride, k / stride * stride),
                        (None, None, Some((stride, ec))) => (k / stride * ec + k % stride, k / stride * stride),
                        (None, None, None) => (k, 0),
                    };
                    if n < MAX_PACKED {
                        table[n] = (d, base + at, v.dword_off + vec);
                        n += 1;
                    }
                }
            }
            base += c * v.array_len.max(1);
        }
    }
    *f.packed = table;
    f.npacked = n as u8;
}

/// Mesa's packed dword of the struct-member word at front-end dword `d`
/// ([`member_words`]).
pub(super) fn packed_word(f: &Fs<'_>, d: u16) -> Option<u16> {
    f.packed[..f.npacked as usize].iter().find(|e| e.0 == d).map(|e| e.1)
}

/// The vector the struct-member word at front-end dword `d` is a lane of
/// and the lane ([`member_words`]): (the vector's first front-end dword,
/// the lane).
pub(super) fn member_lane(f: &Fs<'_>, d: u16) -> Option<(u16, u16)> {
    f.packed[..f.npacked as usize].iter().find(|e| e.0 == d).map(|e| (e.2, d - e.2))
}

/// Every read of lane 0 of one-lane node `b` reads `to` instead.
pub(super) fn reread(f: &mut Fs<'_>, b: usize, to: Val) {
    for id in 0..f.nir.n {
        for s in f.nir.nodes[id].src.iter_mut() {
            if *s == Val::Lane(b as u16, 0) {
                *s = to;
            }
        }
    }
}

/// [`pair_members16`]'s join of the checks `a`, at order position `*k - 1`,
/// and `b`, after it: one `fadd` of two lanes where `a` stood, `a`'s lane
/// the low one when `a_low`, its operand the narrowings' pair or their
/// `vec2` right before it, then their two `fabs` one where the first
/// stood. Two checks against 0.0, each the `fabs` of its lane, are one
/// `fabs` of two lanes where `a` stood. `*k` follows the nodes that move
/// before it. The `vec2` made and the `fabs` of two lanes, if any.
pub(super) fn join_checks(
    f: &mut Fs<'_>,
    k: &mut usize,
    a: usize,
    b: usize,
    a_low: bool,
) -> Result<(Option<u16>, Option<u16>), MaliError> {
    let mut made = (None, None);
    let defect = MaliError::Defect(Defect::IrIndex);
    let (lo, hi) = if a_low { (a, b) } else { (b, a) };
    let (x, y) = (f.nir.nodes[lo], f.nir.nodes[hi]);
    /* a check against 0.0 is the `fabs` itself (`u - 0.0` is `u`) */
    let bare = x.kind == Kind::Alu(Alu::Fabs);
    let consts = match (x.src[1], y.src[1]) {
        (Val::Const(p), Val::Const(q)) if !bare => Val::Const(p | q << 16),
        _ if bare => Val::Undef,
        _ => return Err(defect),
    };
    let src = match (x.src[0], y.src[0]) {
        (Val::Lane(n, c), Val::Lane(m, d)) if n == m => Val::Pair(
            n,
            match (c, d) {
                (0, 1) => Swz::H01,
                (1, 0) => Swz::H10,
                (0, 0) => Swz::H00,
                _ => Swz::H11,
            },
        ),
        (p0, p1) => {
            let v = NirNode { kind: Kind::Alu(Alu::Vec2), src: [p0, p1, Val::Undef], bits: 16, width: 2 };
            let id = f.nir.insert_before(*k - 1, v)?;
            made.0 = Some(id);
            f.origin[id as usize] = f.origin[a];
            *k += 1;
            Val::Pair(id, Swz::H01)
        }
    };
    let j = (*k..f.nir.len).find(|&j| f.nir.order[j] as usize == b).ok_or(defect)?;
    f.nir.nodes[a] = NirNode { kind: x.kind, src: [src, consts, Val::Undef], bits: 16, width: 2 };
    /* `a` holds the pair: its own readers read its lane, `b`'s the other */
    if a == hi {
        reread(f, a, Val::Lane(a as u16, 1));
    }
    reread(f, b, Val::Lane(a as u16, u8::from(b == hi)));
    f.nir.order.copy_within(j + 1..f.nir.len, j);
    f.nir.len -= 1;
    if bare {
        made.1 = Some(a as u16);
        return Ok(made);
    }
    /* the two `fabs` of the pair's lanes: one of two lanes where the
     * first stood */
    let abs_of = |f: &Fs<'_>, c: u8| {
        f.nir.order[..f.nir.len].iter().position(|&o| {
            matches!(f.nir.nodes[o as usize], NirNode { kind: Kind::Alu(Alu::Fabs), bits: 16, width: 1, src: [v, ..] }
                if v == Val::Lane(a as u16, c))
        })
    };
    if let (Some(i0), Some(i1)) = (abs_of(f, 0), abs_of(f, 1)) {
        let (first, second) = (i0.min(i1), i0.max(i1));
        let (n0, n1) = (f.nir.order[i0] as usize, f.nir.order[i1] as usize);
        let keep = f.nir.order[first] as usize;
        made.1 = Some(keep as u16);
        f.nir.nodes[keep] = NirNode {
            kind: Kind::Alu(Alu::Fabs),
            src: [Val::Pair(a as u16, Swz::H01), Val::Undef, Val::Undef],
            bits: 16,
            width: 2,
        };
        /* readers of lane 0's fabs read lane 0, lane 1's lane 1 */
        let (r0, r1) = (Val::Lane(keep as u16, 0), Val::Lane(keep as u16, 1));
        for id in 0..f.nir.n {
            if id == keep {
                continue;
            }
            for s in f.nir.nodes[id].src.iter_mut() {
                if *s == Val::Lane(n0 as u16, 0) {
                    *s = r0;
                } else if *s == Val::Lane(n1 as u16, 0) {
                    *s = r1;
                }
            }
        }
        f.nir.order.copy_within(second + 1..f.nir.len, second);
        f.nir.len -= 1;
        if second < *k {
            *k -= 1;
        }
    }
    Ok(made)
}

/// The narrowings and checks of a chain of dEQP's struct-member checks
/// ([`member_chain`]) as Mesa's NIR has them when it selects
/// (`nir_opt_vectorize` with `bi_vectorize_filter`'s width 2 at 16 bits,
/// nir_opt_vectorize.c:650-710): the `f2f16` of two words of one load's
/// aligned pair is one conversion of two lanes where the first stood (a
/// struct's members are one load then, [`UboLayout::struct_word`]; a
/// matrix member's column a load of its own), and the `fadd` and the
/// `fabs` of a member's two lanes of one aligned pair (their constants
/// fp16 halves by then, one word of the two) (`x, y` and `z, w`
/// of a `vec4`, a matrix column's) one operation of two lanes, the lower
/// lane first; its operand is the conversion's two lanes, or, when the
/// member's pair falls in two conversions (a member at an odd word), the
/// `vec2` of their halves right before it (measured, NIR_DEBUG of Mesa
/// 26.2.1's drm-shim: deqp_fclane2_struct_basic_float's `f2f16 %1.xy`,
/// `f2f16 %1.zw`, `vec2 %2.y, %6.x`, `fadd %10, (-6.01, 2.88)`, `fabs`,
/// then `fmax %13.x, %13.y`). A member's lone lane stays one lane.
pub(super) fn pair_members16(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let defect = MaliError::Defect(Defect::IrIndex);
    /* the aligned pair of a one-lane narrowing's member word: the struct
     * is loaded 16 bytes a load, so Mesa's packed dword's pair */
    let conv = |f: &Fs<'_>, id: usize| -> Option<u16> {
        let NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src: [Val::Lane(u, _), ..] } = f.nir.nodes[id]
        else {
            return None;
        };
        match f.nir.nodes[u as usize] {
            NirNode { kind: Kind::Uniform { dword, comps: 1 }, bits: 32, .. } => packed_word(f, dword).map(|p| p / 2),
            _ => None,
        }
    };
    /* a member vector's narrowings (a `vec4` member's, a column's, an
     * element's: one `f2f16` of the vector in the GL front end's NIR) stand
     * right before the first node that reads one of them, in lane order
     * (`nir_opt_move`; measured: deqp_fclane3_uapi_mat_struct's `f2f16
     * %1.xy`, `f2f16 %1.zw` before the first column's `fadd`s, its `mat2`'s
     * second column's `f2f16 %56.zw` right before that column's `fadd`) */
    let member = |f: &Fs<'_>, id: usize| -> Option<(u16, u16)> {
        let NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src: [Val::Lane(u, _), ..] } = f.nir.nodes[id]
        else {
            return None;
        };
        let Kind::Uniform { dword, .. } = f.nir.nodes[u as usize].kind else { return None };
        member_lane(f, dword)
    };
    /* the check of a ±0.0 constant is the `fabs` of the narrowing itself
     * (no `fadd`): it stands right before its first reader, so its
     * vector's narrowings do too (deqp_colbig_init_get_nested_both: each
     * column's two `V2F32_TO_V2F16` right before its `FMAX.v2f16`s).
     * Among checks that have an `fadd` only: checks against 0.0 alone
     * (dEQP's `value.initial` programs) keep the order they were measured
     * in (deqp_cf1_uapi_*) */
    let mixed = f.nir.order[..f.nir.len].iter().any(|&id| {
        matches!(f.nir.nodes[id as usize], NirNode { kind: Kind::Alu(Alu::Fadd), bits: 16, src: [Val::Lane(n, _), Val::Const(_), _], .. }
            if f.nir.nodes[n as usize].kind == Kind::Alu(Alu::F2f16))
    });
    let mut k = if mixed { 0 } else { f.nir.len };
    while k < f.nir.len {
        let r = f.nir.order[k] as usize;
        k += 1;
        let NirNode { kind: Kind::Alu(Alu::Fabs), bits: 16, width: 1, src: [Val::Lane(n, _), ..] } = f.nir.nodes[r]
        else {
            continue;
        };
        if member(f, n as usize).is_none() {
            continue;
        }
        let reads = |f: &Fs<'_>, id: usize| match f.nir.nodes[id].kind {
            Kind::Alu(op) => f.nir.nodes[id].src[..op.arity()].contains(&Val::Lane(r as u16, 0)),
            _ => false,
        };
        let Some(mut j) = (k..f.nir.len).find(|&j| reads(f, f.nir.order[j] as usize)) else { continue };
        /* the other such checks already before that reader stay there,
         * this one before them (each move passes a node that is none, so
         * the walk ends) */
        let zero_check = |f: &Fs<'_>, id: usize| {
            matches!(f.nir.nodes[id], NirNode { kind: Kind::Alu(Alu::Fabs), bits: 16, width: 1, src: [Val::Lane(n, _), ..] }
                if member(f, n as usize).is_some())
        };
        while j > k && zero_check(f, f.nir.order[j - 1] as usize) {
            j -= 1;
        }
        if j > k {
            f.nir.order.copy_within(k..j, k - 1);
            f.nir.order[j - 1] = r as u16;
            k -= 1;
        }
    }
    let mut placed = [0u16; MAX_PACKED];
    let mut nplaced = 0;
    let mut k = 0;
    while k < f.nir.len {
        let r = f.nir.order[k] as usize;
        k += 1;
        if member(f, r).is_some() {
            continue;
        }
        let Kind::Alu(op) = f.nir.nodes[r].kind else { continue };
        let read = f.nir.nodes[r].src[..op.arity()].iter().find_map(|&v| match v {
            Val::Lane(n, _) => member(f, n as usize).map(|(vec, _)| vec),
            _ => None,
        });
        let Some(vec) = read.filter(|v| !placed[..nplaced].contains(v)) else { continue };
        if nplaced < placed.len() {
            placed[nplaced] = vec;
            nplaced += 1;
        }
        /* the vector's narrowings before this reader: right before it, in
         * lane order */
        for lane in 0..4u16 {
            let Some(j) = (0..k - 1).find(|&j| member(f, f.nir.order[j] as usize) == Some((vec, lane))) else {
                continue;
            };
            let id = f.nir.order[j];
            f.nir.order.copy_within(j + 1..k - 1, j);
            f.nir.order[k - 2] = id;
        }
    }
    let mut open = [None::<(usize, u16)>; 16];
    let mut k = 0;
    while k < f.nir.len {
        let b = f.nir.order[k] as usize;
        k += 1;
        let Some(key) = conv(f, b) else { continue };
        match open.iter().position(|o| o.is_some_and(|(_, q)| q == key)) {
            Some(i) => {
                let (a, _) = open[i].take().ok_or(defect)?;
                let (x, y) = (f.nir.nodes[a], f.nir.nodes[b]);
                f.nir.nodes[a] = NirNode { src: [x.src[0], y.src[0], Val::Undef], width: 2, ..x };
                reread(f, b, Val::Lane(a as u16, 1));
                f.nir.order.copy_within(k..f.nir.len, k - 1);
                f.nir.len -= 1;
                k -= 1;
            }
            None => {
                let i = open.iter().position(|o| o.is_none()).ok_or(MaliError::FsUniform)?;
                open[i] = Some((b, key));
            }
        }
    }
    /* the vector a narrowed lane is a lane of, and the lane: (the front-end
     * dword of the vector's first lane, the lane), the vector a member's,
     * an array member's element or a matrix member's column */
    let lane = |f: &Fs<'_>, v: Val| -> Option<(u16, u16)> {
        let Val::Lane(n, c) = v else { return None };
        let nd = f.nir.nodes[n as usize];
        if nd.kind != Kind::Alu(Alu::F2f16) || c >= nd.width {
            return None;
        }
        let Val::Lane(u, _) = nd.src[c as usize] else { return None };
        let Kind::Uniform { dword, .. } = f.nir.nodes[u as usize].kind else { return None };
        member_lane(f, dword)
    };
    /* the checks' `fadd(x, -K)`, then their `fabs`; a check against 0.0
     * is the `fabs` of the lane (true), which pairs with another such
     * (value.initial's float_vec4: `vec2 %5.y, %9.x`, then `fmax` of the
     * `fabs` of its lanes, `MKVEC.v2i16` and `FMAX.v2f16 r1, r1^.abs.h00,
     * r1^.abs.h11`) */
    let check = |f: &Fs<'_>, id: usize| -> Option<(u16, u16, bool)> {
        match f.nir.nodes[id] {
            NirNode { kind: Kind::Alu(Alu::Fadd), bits: 16, width: 1, src: [x, Val::Const(_), _] } => {
                lane(f, x).map(|(r, l)| (r, l, false))
            }
            NirNode { kind: Kind::Alu(Alu::Fabs), bits: 16, width: 1, src: [x, ..] } => {
                lane(f, x).map(|(r, l)| (r, l, true))
            }
            _ => None,
        }
    };
    /* checks against 0.0 alone (dEQP's `value.initial` programs), one of
     * which reads a word [`member_words`] does not place (a matrix array
     * member's): the tree was measured other than Mesa's (value.initial's
     * array_in_struct.mat4_mat2 and nested_structs_arrays.mat4_mat2), so
     * it is refused */
    let narrowing =
        |f: &Fs<'_>, v: Val| matches!(v, Val::Lane(n, _) if f.nir.nodes[n as usize].kind == Kind::Alu(Alu::F2f16));
    let bare_chain = !f.nir.order[..f.nir.len].iter().any(|&id| {
        matches!(f.nir.nodes[id as usize], NirNode { kind: Kind::Alu(Alu::Fadd), bits: 16, src: [x, Val::Const(_), _], .. }
            if narrowing(f, x))
    });
    for &id in &f.nir.order[..if bare_chain { f.nir.len } else { 0 }] {
        let NirNode { kind: Kind::Alu(Alu::Fabs), bits: 16, width: 1, src: [Val::Lane(n, c), ..] } =
            f.nir.nodes[id as usize]
        else {
            continue;
        };
        let nd = f.nir.nodes[n as usize];
        if nd.kind != Kind::Alu(Alu::F2f16) || c >= nd.width {
            continue;
        }
        let Val::Lane(u, _) = nd.src[c as usize] else { continue };
        if let Kind::Uniform { dword, .. } = f.nir.nodes[u as usize].kind {
            if member_lane(f, dword).is_none() {
                return Err(MaliError::ColourForm);
            }
        }
    }
    /* a vector member's lanes, the two of each aligned pair (`x, y` and
     * `z, w` of a `vec4`, a column's): one vector operation already in the
     * GL front end's NIR */
    let mut last = [(0u16, 0u16); MAX_PACKED];
    let mut nlast = 0;
    let mut k = 0;
    while k < f.nir.len {
        let a = f.nir.order[k] as usize;
        k += 1;
        let Some((r, l, bare)) = check(f, a) else { continue };
        let Some(j) = (k..f.nir.len).find(|&j| {
            check(f, f.nir.order[j] as usize).is_some_and(|(q, m, z)| q == r && m != l && m / 2 == l / 2 && z == bare)
        }) else {
            /* a lone check against 0.0 stays where it stands */
            if bare {
                continue;
            }
            /* a lane whose pair's other lane checks ±0.0 has the pair's
             * only `fadd` (`nir_opt_algebraic` drops the other's, `a + 0.0`
             * with the sign kept by the `fabs` that reads it): it stays one
             * lane, and stands with its vector's other `fadd`s as a pair's
             * does (deqp_newtext_ftl_struct_in_array_both's `FADD.v2f16 r5,
             * r4.h11, u32.w0` before the first pair's `FMAX.v2f16`) */
            let abs = f.nir.order[..f.nir.len].iter().copied().find(|&o| {
                matches!(f.nir.nodes[o as usize], NirNode { kind: Kind::Alu(Alu::Fabs), bits: 16, width: 1, src: [v, ..] }
                    if v == Val::Lane(a as u16, 0))
            });
            let Some(i) = last[..nlast].iter().position(|e| e.0 == r) else { continue };
            let after = last[i].1;
            let at = f.nir.order[..f.nir.len].iter().position(|&o| o == after).ok_or(defect)?;
            if at >= k - 1 {
                continue;
            }
            for id in [a as u16].into_iter().chain(abs).rev() {
                let from = f.nir.order[..f.nir.len].iter().position(|&o| o == id).ok_or(defect)?;
                f.nir.order.copy_within(at + 1..from, at + 2);
                f.nir.order[at + 1] = id;
            }
            last[i].1 = abs.unwrap_or(a as u16);
            k = f.nir.order[..f.nir.len].iter().position(|&o| o as usize == a).ok_or(defect)? + 1;
            continue;
        };
        let (vec2, abs) = join_checks(f, &mut k, a, f.nir.order[j] as usize, l % 2 == 0)?;
        /* a vector's pairs stand together where its first does, each
         * `fadd` and `fabs` after the last pair's (Mesa splits the
         * vector's one `fadd` and `fabs`, `nir_lower_alu_width`:
         * deqp_fclane3_uapi_mat_struct's `fadd %2`, `fabs`, `fadd %3`,
         * `fabs`, then the `fmax`s) */
        let after = last[..nlast].iter().find(|e| e.0 == r).map(|e| e.1);
        if let (Some(after), Some(abs)) = (after, abs) {
            let abs = Some(abs).filter(|&x| x != a as u16);
            for id in vec2.into_iter().chain([a as u16]).chain(abs).rev() {
                let from = f.nir.order[..f.nir.len].iter().position(|&o| o == id).ok_or(defect)?;
                f.nir.order.copy_within(from + 1..f.nir.len, from);
                let at = f.nir.order[..f.nir.len - 1].iter().position(|&o| o == after).ok_or(defect)?;
                f.nir.order.copy_within(at + 1..f.nir.len - 1, at + 2);
                f.nir.order[at + 1] = id;
            }
            k = f.nir.order[..f.nir.len].iter().position(|&o| o as usize == a).ok_or(defect)? + 1;
        }
        if let Some(abs) = abs {
            match last[..nlast].iter().position(|e| e.0 == r) {
                Some(i) => last[i].1 = abs,
                None if nlast < last.len() => {
                    last[nlast] = (r, abs);
                    nlast += 1;
                }
                None => {}
            }
        }
    }
    /* then `nir_opt_vectorize` of the one-lane checks left: two on the
     * lanes of one narrowing (a float array member's elements), the
     * earlier's lane first (deqp_fclane2_struct_arrmember_float's `m2[1]`
     * and `m2[2]`: `FADD_IMM.v2f16 r3, r3^, #0xC6334076`, then `FMAX.v2f16
     * r3, r3^.abs.h11, r3^.abs.h00`) */
    let one = |f: &Fs<'_>, id: usize| -> Option<(u16, bool)> {
        let (_, _, bare) = check(f, id)?;
        match f.nir.nodes[id].src[0] {
            Val::Lane(n, _) if f.nir.nodes[n as usize].width == 2 => Some((n, bare)),
            _ => None,
        }
    };
    let mut k = 0;
    while k < f.nir.len {
        let a = f.nir.order[k] as usize;
        k += 1;
        let Some(n) = one(f, a) else { continue };
        let Some(j) = (k..f.nir.len).find(|&j| one(f, f.nir.order[j] as usize) == Some(n)) else { continue };
        join_checks(f, &mut k, a, f.nir.order[j] as usize, true)?;
    }
    /* Mesa selects the tree in that order, each column's narrowings,
     * checks and joins together: one place for every node under the
     * chain's compare, the place of its first node, so they are emitted
     * in this order */
    let Some(root) = f.nir.order[..f.nir.len].iter().rev().find_map(|&id| match f.nir.nodes[id as usize] {
        NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 16, src: [Val::Lane(n, _), ..], .. } => Some(n),
        _ => None,
    }) else {
        return Ok(());
    };
    /* the nodes under it: a node's sources stand before it in the order */
    let mut under = [0u64; MAX_NODES.div_ceil(64)];
    under[root as usize / 64] |= 1 << (root % 64);
    for &id in f.nir.order[..f.nir.len].iter().rev() {
        let nd = f.nir.nodes[id as usize];
        let Kind::Alu(op) = nd.kind else { continue };
        if under[id as usize / 64] >> (id % 64) & 1 == 0 {
            continue;
        }
        let arity = if op == Alu::F2f16 && nd.width == 2 { 2 } else { op.arity() };
        for v in &nd.src[..arity] {
            if let Val::Lane(n, _) | Val::Pair(n, _) = *v {
                if matches!(f.nir.nodes[n as usize].kind, Kind::Alu(_)) {
                    under[n as usize / 64] |= 1 << (n % 64);
                }
            }
        }
    }
    let first = f.nir.order[..f.nir.len].iter().find(|&&id| under[id as usize / 64] >> (id % 64) & 1 != 0);
    if let Some(&first) = first {
        let place = f.origin[first as usize];
        for &id in &f.nir.order[..f.nir.len] {
            if under[id as usize / 64] >> (id % 64) & 1 != 0 {
                f.origin[id as usize] = place;
            }
        }
    }
    Ok(())
}

/// The phis of [`Fs::uni_vec16`]'s kept passes, paired as [`vectorize16`]
/// pairs operations: NIR's phi of a mediump `vec2` is one vector, which
/// `nir_lower_phis_to_scalar` leaves whole and `bi_vectorize_filter` keeps
/// at two fp16 lanes. Two one-lane fp16 phis of one block whose sources
/// are, each, the low and the high half of one value (a pair of selects,
/// an fp16 uniform's word) or two constants become one phi of two lanes
/// where the first stood, its readers reading lane 0 and the second's
/// lane 1. Its copies out of SSA are then one `MOV.i32` of the word a join
/// (deqp_res_runtime_index_vec2_dyn_fs: `MOV.i32.reconverge r0, u2.w0`,
/// the pair's `IADD_IMM.i32.reconverge r0, 0x0, #0x0`).
pub(super) fn pair_phis16(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let half = |b: u32| super::super::select::f16_rtne(b).map(u32::from).ok_or(MaliError::Fp16Inexact);
    let one = |f: &Fs<'_>, id: usize| matches!(f.nir.nodes[id], NirNode { kind: Kind::Phi, bits: 16, width: 1, .. });
    /* the sources of a pair, or None: lane 0 of a value's low half and its
     * high half, or two constants */
    let joined = |f: &Fs<'_>, p: Val, q: Val| -> Result<Option<Val>, MaliError> {
        Ok(match (p, q) {
            (Val::Const(a), Val::Const(b)) => Some(Val::Const(half(a)? | half(b)? << 16)),
            (Val::Lane(n, _), Val::Lane(..)) => {
                let same = lane_key(f, p).is_some() && lane_key(f, p) == lane_key(f, q);
                (same && lane_half(f, p) == Some(0) && lane_half(f, q) == Some(1)).then_some(Val::Lane(n, 0))
            }
            _ => None,
        })
    };
    let mut k = 0;
    while k < f.nir.len {
        let a = f.nir.order[k] as usize;
        k += 1;
        if !one(f, a) {
            continue;
        }
        let x = f.nir.nodes[a];
        let mut found = None;
        for j in k..f.nir.len {
            let b = f.nir.order[j] as usize;
            if !one(f, b) || f.nir.block[b] != f.nir.block[a] {
                continue;
            }
            let y = f.nir.nodes[b];
            if let (Some(s0), Some(s1)) = (joined(f, x.src[0], y.src[0])?, joined(f, x.src[1], y.src[1])?) {
                found = Some((j, b, [s0, s1, Val::Undef]));
                break;
            }
        }
        let Some((j, b, src)) = found else { continue };
        f.nir.nodes[a] = NirNode { kind: Kind::Phi, src, bits: 16, width: 2 };
        for id in 0..f.nir.n {
            for s in f.nir.nodes[id].src.iter_mut() {
                if *s == Val::Lane(b as u16, 0) {
                    *s = Val::Lane(a as u16, 1);
                }
            }
        }
        f.nir.order.copy_within(j + 1..f.nir.len, j);
        f.nir.len -= 1;
    }
    Ok(())
}

/// `fmul(a, 2.0)` -> `fadd(a, a)` (bifrost_nir_algebraic.py:31, the late
/// rules, [`nir::late_rules`]) on the fp16 nodes [`vectorize16`] left, whose
/// constants are fp16 halves by then: a pair whose constant is 2.0 in both
/// halves (`ceil(u_k.x * 2.0)` beside `u_k.y * 2.0`: `FADD.v2f16 r0, u2.w0,
/// u2.w0`, tools/mali/testdata/deadloop_mul2), or a lone product.
pub(super) fn late_rules16(f: &mut Fs<'_>) {
    const F16_TWO: u32 = 0x4000;
    for k in 0..f.nir.len {
        let x = f.nir.order[k] as usize;
        let nd = f.nir.nodes[x];
        let two = match (nd.kind, nd.bits, nd.width) {
            (Kind::Alu(Alu::Fmul), 16, 1) => Val::Const(F16_TWO),
            (Kind::Alu(Alu::Fmul), 16, 2) => Val::Const(F16_TWO | F16_TWO << 16),
            _ => continue,
        };
        if let Some(k) = nd.src[..2].iter().position(|v| *v == two) {
            let a = nd.src[1 - k];
            f.nir.nodes[x] = NirNode { kind: Kind::Alu(Alu::Fadd), src: [a, a, Val::Undef], ..nd };
        }
    }
}

/// The late `fadd(fmul(a, b), c)` -> `ffma(a, b, c)` (nir_opt_algebraic.py:
/// 3816-3820) on the fp16 lanes of a shader with 2D array look-ups
/// ([`array_look_ups`]), before they pair ([`vectorise_int_sources`]):
/// case 42's `v_xy * 0.5 + 0.5`, one `FMA.v2f16` of the converted pair
/// (intbig_case42.expect.json). The product is left to the dead code.
pub fn fuse16(f: &mut Fs<'_>) {
    if !array_look_ups(f) {
        return;
    }
    fuse16_lanes(f);
}

/// The order of an [`int_sum_colour16`] shader: the widenings of its fp16
/// uniforms (`f2f32`) stand first, in the uniforms' order. A struct
/// member is not lowered (lower_precision.cpp:1029-1031), so a mediump
/// uniform stored to one is widened at that store, ahead of the colour's
/// arithmetic; the pressure scheduler then places them
/// (deqp_mixprec2_struct_nested: `F16_TO_F32 r1, u3.w0.h0` first).
pub fn int_sum_order(f: &mut Fs<'_>) {
    let widening = |f: &Fs<'_>, id: u16| match f.nir.nodes[id as usize] {
        NirNode { kind: Kind::Alu(Alu::F2f32), bits: 32, src: [Val::Lane(u, _), ..], .. } => {
            match f.nir.nodes[u as usize] {
                NirNode { kind: Kind::Uniform { dword, .. }, bits: 16, .. } => Some(dword),
                _ => None,
            }
        }
        _ => None,
    };
    let len = f.nir.len;
    let mut first = [(0u16, 0u16); 8];
    let mut nfirst = 0;
    let mut rest = 0;
    for k in 0..len {
        let id = f.nir.order[k];
        match widening(f, id) {
            Some(d) if nfirst < first.len() => {
                first[nfirst] = (d, id);
                nfirst += 1;
            }
            _ => {
                f.nir.order[rest] = id;
                rest += 1;
            }
        }
    }
    first[..nfirst].sort_unstable();
    f.nir.order.copy_within(0..rest, nfirst);
    for (k, &(_, id)) in first[..nfirst].iter().enumerate() {
        f.nir.order[k] = id;
    }
}

/// [`fuse16`]'s fusion on every one-lane fp16 sum of a product read once,
/// whatever the route (an [`int_sum_colour16`] shader's `w + w + w`, the
/// walk's `w * 2.0 + w`: deqp_mixprec2_struct_nested's `FMA.v2f16 r2,
/// r2^.h11, 0x40000000.h11, r2^.h11`).
pub fn fuse16_lanes(f: &mut Fs<'_>) {
    for x in 0..f.nir.n {
        let NirNode { kind: Kind::Alu(Alu::Fadd), src, bits: 16, width: 1 } = f.nir.nodes[x] else { continue };
        for s in 0..2 {
            let Val::Lane(m, 0) = src[s] else { continue };
            let fm = f.nir.nodes[m as usize];
            if !matches!(fm, NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, width: 1, .. })
                || f.nir.uses(m).count() != 1
            {
                continue;
            }
            f.nir.nodes[x].kind = Kind::Alu(Alu::Ffma);
            f.nir.nodes[x].src = [fm.src[0], fm.src[1], src[1 - s]];
            break;
        }
    }
}

/// Node `id` is `fabs` of one lane of an fp16 node, read by `f2i32`s
/// alone: what `nir_opt_vectorize` finds no partner for (case 79's
/// `abs(u_d.x * 10.0)`, `FADD.v2f16 r2, r4^.abs.h00` of the product pair).
pub(super) fn lone_abs(f: &Fs<'_>, id: usize) -> bool {
    let nd = f.nir.nodes[id];
    let source = match nd.src[0] {
        Val::Lane(n, _) => {
            matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(op), bits: 16, .. } if !op.is_int())
        }
        _ => false,
    };
    matches!(nd, NirNode { kind: Kind::Alu(Alu::Fabs), bits: 16, width: 1, .. })
        && source
        && f.nir
            .uses(id as u16)
            .all(|(u, _)| matches!(f.nir.nodes[u as usize], NirNode { kind: Kind::Alu(Alu::F2i32), bits: 32, .. }))
}

/// The fp16 nodes of a colour of masks ([`mask_colour`]), each the source
/// of `F16_TO_S32`s alone, in pairs: lanes `2p` and `2p + 1` of one varying
/// under the same operation and constants, which `nir_opt_vectorize` makes
/// one `vec2` operation (bi_vectorize_filter's width two at 16 bits) on the
/// pair `nir_lower_mediump_io` converts (intloop_int_compare.expect.json:
/// `V2F32_TO_V2F16 r0, r0^, r1^`, `FMA.v2f16 r0, u2.w0, r0^, 0x0.neg`, then
/// `F16_TO_S32.rtz` of `r0.h0` and `r0^.h1`), or two consecutive dwords of
/// an fp16 uniform, one word (intbig_case79.expect.json: `FMA.v2f16 r4,
/// u2.w0, r4^, 0x0.neg` of `u_d.xy * 10.0`, `FADD.v2f16 r0, u2.w1.abs,
/// 0x0.neg` of `abs(u_d.zw)`). A lone `fabs` of such a lane stays a lane
/// ([`lone_abs`]). Pairs in node order; `None` when a node pairs with none
/// (any other fp16 value: no reference).
pub(super) fn int_source_pairs(f: &Fs<'_>) -> Option<[Option<(u16, u16)>; 4]> {
    let nodes = &f.nir.nodes[..f.nir.n];
    let mut out = [None; 4];
    let mut no = 0;
    let mut pending: Option<u16> = None;
    let uniform = |n: u16| match nodes[n as usize] {
        NirNode { kind: Kind::Uniform { dword, comps: 1 }, bits: 16, width: 1, .. } => Some(dword),
        _ => None,
    };
    for (id, nd) in nodes.iter().enumerate() {
        let Kind::Alu(op) = nd.kind else { continue };
        if nd.bits != 16 || op.is_int() || lone_abs(f, id) {
            continue;
        }
        /* a colour lane's own fp16 product of a uniform lane and a
         * constant ([`super::instr_alu::uniform_const16`]) is no source */
        if super::instr_alu::uniform_const16(f, Val::Lane(id as u16, 0))
            && f.colour.is_some_and(|c| c.contains(&Val::Lane(id as u16, 0)))
        {
            continue;
        }
        /* a product [`fuse16`] fused into its sum reads nothing now */
        if f.nir.uses(id as u16).next().is_none() && array_look_ups(f) {
            continue;
        }
        /* read by `f2i32`s alone (the colour reads no fp16 lane), or by a
         * lone `fabs` of it */
        let readers = f.nir.uses(id as u16).all(|(u, _)| {
            matches!(f.nir.nodes[u as usize], NirNode { kind: Kind::Alu(Alu::F2i32 | Alu::F2f32), bits: 32, .. })
                || lone_abs(f, u as usize)
        });
        if nd.width != 1 || !matches!(op, Alu::Fmul | Alu::Fadd | Alu::Ffma | Alu::Fabs) || !readers {
            return None;
        }
        let Some(a) = pending.take() else {
            pending = Some(id as u16);
            continue;
        };
        let x = nodes[a as usize];
        let lanes = (0..op.arity()).all(|k| match (x.src[k], nd.src[k]) {
            (Val::Const(c), Val::Const(d)) => c == d && f16_exact(c).is_some(),
            (Val::Lane(n, c), Val::Lane(m, d)) if matches!(nodes[n as usize].kind, Kind::Input { .. }) => {
                n == m && c % 2 == 0 && d == c + 1
            }
            (Val::Lane(n, 0), Val::Lane(m, 0)) => {
                matches!((uniform(n), uniform(m)), (Some(p), Some(q)) if q == p + 1)
            }
            _ => false,
        });
        /* one varying or uniform operand, the others constants */
        let one = (0..op.arity()).filter(|&k| matches!(nd.src[k], Val::Lane(..))).count() == 1;
        if x.kind != nd.kind || !lanes || !one || no == out.len() {
            return None;
        }
        out[no] = Some((a, id as u16));
        no += 1;
    }
    pending.is_none().then_some(out)
}

/// [`int_source_pairs`] made `vec2` operations in place: the first node of
/// a varying's pair becomes the conversion of its two lanes (`f2f16` of a
/// `vec2`), the second the operation on it, its constants fp16 (in both
/// halves as a lane's), and the `f2i32`s read its halves. A uniform's pair
/// is one word already: the first node becomes the operation on it (a
/// 16-bit uniform node of two lanes, read whole), the second is left to
/// the dead code, its readers moved to the first's high half.
pub fn vectorise_int_sources(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let pairs = int_source_pairs(f).ok_or(MaliError::Defect(Defect::IrIndex))?;
    for (a, b) in pairs.into_iter().flatten() {
        let nd = f.nir.nodes[b as usize];
        let Kind::Alu(op) = nd.kind else { return Err(MaliError::Defect(Defect::IrIndex)) };
        let mut src = [Val::Undef; 3];
        let mut lanes = [Val::Undef; 2];
        let mut word = None;
        for k in 0..op.arity() {
            src[k] = match f.nir.nodes[a as usize].src[k] {
                Val::Const(c) => Val::Const(u32::from(f16_exact(c).ok_or(MaliError::Fp16Inexact)?)),
                Val::Lane(n, c) if matches!(f.nir.nodes[n as usize].kind, Kind::Input { .. }) => {
                    lanes = [Val::Lane(n, c), Val::Lane(n, c + 1)];
                    Val::Lane(a, 0)
                }
                Val::Lane(n, _) => {
                    let Kind::Uniform { dword, .. } = f.nir.nodes[n as usize].kind else {
                        return Err(MaliError::Defect(Defect::IrIndex));
                    };
                    let u =
                        NirNode { kind: Kind::Uniform { dword, comps: 2 }, src: [Val::Undef; 3], bits: 16, width: 2 };
                    let w = match f.nir.nodes[..f.nir.n].iter().position(|x| *x == u) {
                        Some(i) => i as u16,
                        None => f.nir.push_node(u)?,
                    };
                    word = Some(w);
                    Val::Lane(w, 0)
                }
                v => v,
            };
        }
        if word.is_some() {
            f.nir.nodes[a as usize] = NirNode { kind: nd.kind, src, bits: 16, width: 2 };
            for id in 0..f.nir.n {
                for s in 0..3 {
                    if f.nir.nodes[id].src[s] == Val::Lane(b, 0) {
                        f.nir.nodes[id].src[s] = Val::Lane(a, 1);
                    }
                }
            }
            continue;
        }
        f.nir.nodes[a as usize] =
            NirNode { kind: Kind::Alu(Alu::F2f16), src: [lanes[0], lanes[1], Val::Undef], bits: 16, width: 2 };
        f.nir.nodes[b as usize] = NirNode { kind: nd.kind, src, bits: 16, width: 2 };
        f.origin[b as usize] = f.origin[a as usize];
        for id in 0..f.nir.n {
            if !matches!(f.nir.nodes[id].kind, Kind::Alu(Alu::F2i32 | Alu::F2f32)) {
                continue;
            }
            match f.nir.nodes[id].src[0] {
                Val::Lane(n, 0) if n == a => f.nir.nodes[id].src[0] = Val::Lane(b, 0),
                Val::Lane(n, 0) if n == b => f.nir.nodes[id].src[0] = Val::Lane(b, 1),
                _ => {}
            }
        }
    }
    Ok(())
}

/// The colour of `f` is the `b2f` of a chain of dEQP's checks of struct
/// members ([`Fs::narrowed_link`], [`Fs::chain_product`]).
pub fn member_chain(f: &Fs<'_>) -> bool {
    f.colour.is_some_and(|c| {
        c.iter().any(|&v| {
            f.chain_of(v).is_some_and(|i| {
                let (_, leaves, n) = f.sel_chain[i];
                leaves[..n as usize].iter().all(|&m| f.chain_leaf(m).is_some_and(|(_, _, k)| link_ready(k).is_some()))
            })
        })
    })
}

/// The colour of `f` selects by a chain of dEQP's checks of a plain `mat4`
/// array's elements against constants ([`LINK_ARR_MAT4`]).
fn mat4_chain(f: &Fs<'_>) -> bool {
    f.colour.is_some_and(|c| {
        c.iter().any(|&v| {
            f.chain_of(v).is_some_and(|i| {
                let (_, leaves, n) = f.sel_chain[i];
                leaves[..n as usize].iter().all(|&m| f.chain_leaf(m).is_some_and(|(_, _, k)| k == LINK_ARR_MAT4))
            })
        })
    })
}

/// The mediump shader `f` computes its colour from booleans: dEQP's
/// shader-library result check, `vec4(RES, RES, RES, 1.0)` of an `isOk`
/// chain, and the operator suite's `float(res)` / `vec3(bvec3)` of a
/// compare (deqp_intval_reslib_float_fs, reslib_bvec_fs, reslib_mixed_fs,
/// opfs_cmp_ivec3, opfs_equal_bvec2, opfs_logical_xor, opfs_not). Each
/// colour lane is a constant or the `b2f` of a boolean (a 16-bit mask of
/// fp16 compares and their logic, or a 32-bit mask of integer compares),
/// at least one such; the graph holds 32-bit integer operations, fp16
/// operations (the compares' operands and masks), and the inputs,
/// uniforms and constants they read: no look-up, no branch, no discard.
/// Mesa's program is a highp shader's over these ([`select_highp`]: the
/// integer rows, the masks' `LSHIFT_*.v2i16`, the colour's `MUX.v2i16` at
/// the store), the varying lanes its fp16 operations read converted first
/// ([`convert_inputs16`]) and the fp16 lanes paired ([`vectorize16`]).
pub fn bool_colour(f: &Fs<'_>) -> bool {
    if f.prec.highp {
        return false;
    }
    let Some(c) = f.colour else { return false };
    /* or a 32-bit boolean's select of a varying's lane and 0.0, before
     * the link folds the varying ([`Fs::op`]'s `fmul` of the two) */
    let b2f = |v: Val| match v {
        Val::Lane(n, _) => match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::B2f), width: 1, .. } => true,
            NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 32, width: 1, src: [m, l, Val::Const(0)] } => {
                f.bool32(m) && f.alu_of(l).is_none() && f.input_lane(l).is_some()
            }
            /* or the 16-bit select of the lane by a product's mixed masks
             * ([`Fs::mix_product`]), or by a chain of struct members'
             * checks ([`member_chain`]) */
            NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 16, width: 1, .. } => {
                f.mix_select(v) || ((member_chain(f) || mat4_chain(f)) && f.chain_of(v).is_some())
            }
            /* or the walk's `b2f(inot(m))` folded into the select, a
             * `bvec == false` of De Morgan's `inot(ior(..))`
             * (deqp_audit_m1_cexpr_greaterthan_ivec2_vs: `LSHIFT_OR.i32`
             * of the two words, `MUX.v2i16 r0, 0x3C000000.h11, 0x0, r0^.h00`) */
            NirNode {
                kind: Kind::Alu(Alu::Bcsel),
                bits: 32,
                width: 1,
                src: [m, Val::Const(0), Val::Const(F32_ONE)],
            } => f.bool32(m),
            _ => false,
        },
        _ => false,
    };
    /* or a flattened `if`'s select of two constants on a 16-bit `&&`
     * ([`Fs::and16`], gm2_nbshrf_1's `s` of `vec4(s, s, s, 1.0)`:
     * `MUX.v2i16 r0, 0x3C000000.h11, 0x38000000.h11, r0^.h00`). One such
     * select in the colour: two (`vec4(o0, o1, ..)` of one `if`) are a
     * pair of selects no reference draws on this route, refused */
    let and_select = |v: Val| match (v, f.alu_of(v)) {
        (Val::Lane(n, _), Some((Alu::Bcsel, [m, Val::Const(_), Val::Const(_)]))) => {
            f.nir.nodes[n as usize].bits == 16 && matches!(f.alu_of(m), Some((Alu::Iand, _))) && f.mask16(m)
        }
        _ => false,
    };
    let first = c.iter().copied().find(|&v| and_select(v));
    if c.iter().any(|&v| and_select(v) && Some(v) != first) {
        return false;
    }
    let b2f = |v: Val| b2f(v) || and_select(v);
    if !c.iter().all(|&v| matches!(v, Val::Const(_)) || b2f(v)) || !c.iter().any(|&v| b2f(v)) {
        return false;
    }
    let live = |k: usize| f.live[k / 64] >> (k % 64) & 1 != 0;
    /* an fp32 operand of an fp32 compare (the walk's compare arm: an
     * integer's float, an fp16 lane widened), read by such compares alone
     * (deqp_intval_reslib_int_vs: `S32_TO_F32`, `F16_TO_F32`, then
     * `FCMP_OR.f32`) */
    let cmp_operand = |k: usize| {
        let mut readers = (0..f.nir.n).filter(|&j| live(j)).filter(|&j| {
            let nd = f.nir.nodes[j];
            matches!(nd.kind, Kind::Alu(_)) && nd.src.iter().any(|s| matches!(*s, Val::Lane(n, _) if n as usize == k))
        });
        readers.clone().next().is_some()
            && readers.all(|j| matches!(f.nir.nodes[j], NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 32, .. }))
    };
    /* or an integer's float narrowed where a mediump variable takes it
     * ([`Fs::narrow_stored`]), read by that narrowing alone: dEQP's
     * `out0 = float(in0)` before `isOk(out0, ref_out0, 0.05)` of
     * conversions.*_fragment (deqp_fcfp16_int_to_float: `S32_TO_F32`,
     * `FADD.f32 r0.h0`, then the `FADD.v2f16` and `FCMP_OR.v2f16.ge` of the
     * check). Or the `ftrunc` such a float of an fp16 value's integer is
     * when a constructor's temporary takes it, and that `ftrunc`'s
     * `f2f32` ([`Fs::int_float`]; deqp_fcfp16_vcomb_int_ivec2_int_vec4:
     * `F16_TO_F32`, `FROUND.f32.rtz`, `FADD.f32 r1.h0`) */
    let readers = |k: usize| {
        (0..f.nir.n).filter(|&j| live(j)).filter(move |&j| {
            let nd = f.nir.nodes[j];
            matches!(nd.kind, Kind::Alu(_)) && nd.src.iter().any(|s| matches!(*s, Val::Lane(n, _) if n as usize == k))
        })
    };
    let narrowed_int = |k: usize| {
        matches!(f.nir.nodes[k], NirNode { kind: Kind::Alu(_), bits: 32, width: 1, .. })
            && f.int_float(Val::Lane(k as u16, 0))
            && readers(k).next().is_some()
            && readers(k)
                .all(|j| matches!(f.nir.nodes[j], NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, .. }))
    };
    let trunc_operand = |k: usize| {
        readers(k).next().is_some()
            && readers(k).all(|j| matches!(f.nir.nodes[j].kind, Kind::Alu(Alu::Ftrunc)) && narrowed_int(j))
    };
    (0..f.nir.n).filter(|&k| live(k)).all(|k| match f.nir.nodes[k] {
        NirNode { kind: Kind::Preload { .. } | Kind::Uniform { .. }, .. } => true,
        NirNode { kind: Kind::Input { loc, .. }, bits: 32, .. } => (loc as usize) < MAX_VARYINGS,
        NirNode { kind: Kind::Alu(Alu::I2f | Alu::U2f | Alu::F2f32 | Alu::Ftrunc), bits: 32, .. } => {
            cmp_operand(k) || narrowed_int(k) || trunc_operand(k)
        }
        /* dEQP's `ivecN(floor(a + 0.5)) == b` ([`swz_ivec`]) */
        NirNode { kind: Kind::Alu(Alu::Ffloor), bits: 16, src, .. } => swz_ivec::floor16(f, k, src),
        NirNode { kind: Kind::Alu(op), bits: 32, .. } => {
            op.is_int()
                || matches!(op, Alu::B2f | Alu::Bcsel)
                /* or fp32 arithmetic on a mediump varying's lane a highp
                 * local took ([`Fs::hp_root`], deqp_mixcol_hp_param's
                 * `FADD.f32 r1, r0, r0`) */
                || (f.hp_root != 0 && float32_op(op) && f.hp32(Val::Lane(k as u16, 0), 0))
        }
        NirNode { kind: Kind::Alu(op), bits: 16, .. } => {
            matches!(
                op,
                Alu::Fadd
                    | Alu::Fmul
                    | Alu::Ffma
                    | Alu::Fneg
                    | Alu::Fabs
                    | Alu::Fmin
                    | Alu::Fmax
                    | Alu::Fcmp(_)
                    | Alu::Icmp(_)
                    | Alu::Ior
                    | Alu::Iand
                    | Alu::Ixor
                    | Alu::Inot
                    | Alu::B2f
                    | Alu::Bcsel
                    | Alu::F2f16
                    | Alu::Vec2
            )
        }
        _ => false,
    }) && f.nlook == 0
        && f.discards == 0
        && f.nir.nifs == 0
        && f.nir.nloops == 0
}

/// The mediump shader `f` stores to a mediump variable an fp32 sum of an
/// integer's float and fp16 uniforms widened (`F16_TO_F32 r, uN.wM.h0`,
/// [`Fs::widen_any`]), narrowed at the store ([`Fs::narrow_stored`]),
/// beside fp16 lanes of one-lane operations on varying lanes: dEQP's
/// `float(s[0].c) + s[1].b[2].a - s[1].b[1].a` of a struct local
/// (deqp_mixprec2_struct_nested, deqp_mixcol_int_uniform_struct: the
/// `S32_TO_F32`, two `FADD.f32` and `FADD.f32 r1.h0` beside `FMA.v2f16` of
/// the varying's converted lanes). Mesa loads the varying at fp32 and
/// converts the lanes the fp16 operations read (`nir_lower_mediump_io`,
/// [`convert_inputs16`]); the program is a highp shader's over them
/// ([`select_highp`]). No look-up, branch, loop or discard.
pub fn int_sum_colour16(f: &Fs<'_>) -> bool {
    if f.prec.highp || f.nlook != 0 || f.discards != 0 || f.nir.nifs != 0 || f.nir.nloops != 0 {
        return false;
    }
    let Some(c) = f.colour else { return false };
    let node = |v: Val| match v {
        Val::Lane(n, _) => Some(f.nir.nodes[n as usize]),
        _ => None,
    };
    let sum32 = |v: Val| {
        matches!(node(v), Some(NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src })
        if matches!(f.alu_of(src[0]), Some((Alu::Fadd, _))) && f.fp32_lane(src[0]))
    };
    let lane16 = |v: Val| matches!(node(v), Some(NirNode { kind: Kind::Alu(op), bits: 16, .. }) if !op.is_int());
    if !c.iter().all(|&v| matches!(v, Val::Const(_)) || lane16(v)) || !c.iter().any(|&v| sum32(v)) {
        return false;
    }
    let live = |k: usize| f.live[k / 64] >> (k % 64) & 1 != 0;
    (0..f.nir.n).filter(|&k| live(k)).all(|k| match f.nir.nodes[k] {
        NirNode { kind: Kind::Preload { .. } | Kind::Uniform { .. }, .. } => true,
        NirNode { kind: Kind::Input { loc, .. }, bits: 32, .. } => (loc as usize) < MAX_VARYINGS,
        NirNode { kind: Kind::Alu(op), bits: 32, src, .. } => {
            op.is_int()
                || matches!(op, Alu::I2f | Alu::U2f | Alu::Fadd | Alu::Fneg)
                || (op == Alu::F2f32
                    && matches!(node(src[0]), Some(NirNode { kind: Kind::Uniform { .. }, bits: 16, .. })))
        }
        NirNode { kind: Kind::Alu(op), bits: 16, .. } => {
            matches!(op, Alu::F2f16 | Alu::Fadd | Alu::Fmul | Alu::Ffma | Alu::Fneg)
        }
        _ => false,
    })
}

/// The mediump shader `f` computes its colour from integers: the operator
/// suite's `vec4(res) * scale + bias` over `res = in0 op in1` of
/// `int(v_in0.z)` and the like (deqp_intval_opfs_add_int_mediump,
/// opfs_mul_ivec4_highp, opfs_sub_assign_ivec2_lowp, opfs_div_int_mediump).
/// The integers and their floats are 32-bit (lower_precision lowers no
/// integer, nor a conversion from one); each is narrowed where it is
/// stored to the mediump `color` ([`Fs::narrowed`]), and the colour's
/// arithmetic is two-lane fp16 operations over `vec2`s of those halves and
/// constants ([`Fs::alu16`]), each colour lane one of theirs or a
/// constant. No fp16 operation reads a varying's lane (that is the pair
/// graph's shape, [`select`]); no look-up, branch or discard. Mesa's
/// program is a highp shader's over these ([`select_highp`]: the integer
/// rows, `FADD.f32 .h0` narrowings, `MKVEC.v2i16` / `U16_TO_U32` pairs and
/// `FMA.v2f16`).
pub fn int_colour16(f: &Fs<'_>) -> bool {
    if f.prec.highp {
        return false;
    }
    /* or of `asin` and `acos` lanes ([`asincos::asin_colour`]) */
    if asincos::asin_colour::asin_colour16(f) {
        return true;
    }
    let Some(c) = f.colour else { return false };
    let reads16 = int_colour16_inputs(f);
    /* (or, beside fp16 products of varying lanes, a one-lane fp16
     * operation [`vectorize16`] pairs: deqp_fs16const_scalar_conversion_
     * fragment_40's `vec4(.., f) * vec4(..) - b * a`) */
    let pair_lane = |v: Val| match v {
        Val::Lane(n, _) => matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(op), bits: 16, width, .. }
            if width == 2 || (reads16 && !op.is_int())),
        _ => false,
    };
    /* or a lane of a highp varying's island narrowed where `color` took
     * it and stored as it is (the harness without its scale:
     * deqp_arith_op_binary_div_fs_highp's `color.x = res; gl_FragColor =
     * color`, `FADD.f32 r0.h0`, then `U16_TO_U32 r0, r0^.h0`) */
    /* (not of a value the link moved into the vertex shader, motion.rs:
     * deqp_mixprec3_hp2_sum's `in0 + in1`, whose vertex program has no
     * matching reference on this route) */
    let lone = |v: Val| match v {
        Val::Lane(n, _) => {
            matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src }
            if f.hp32(src[0], 0) && f.nmoved == 0)
        }
        _ => false,
    };
    if !c.iter().all(|&v| matches!(v, Val::Const(_)) || pair_lane(v) || lone(v))
        || !c.iter().any(|&v| pair_lane(v) || lone(v))
    {
        return false;
    }
    let live = |k: usize| f.live[k / 64] >> (k % 64) & 1 != 0;
    let narrowed_int = (0..f.nir.n).any(|k| {
        live(k)
            && matches!(f.nir.nodes[k], NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src }
                if f.int_float(src[0]) || f.hp32(src[0], 0))
    });
    /* or from a highp varying's island ([`Fs::hp32`]), narrowed the same
     * way where `color` takes it (deqp_fclane_op_pair_yz) */
    let island = (0..f.nir.n).any(|k| live(k) && f.hp32_float(Val::Lane(k as u16, 0)));
    /* and a highp `sign` of it, its compares' `b2f`s ([`sign32`]) */
    let sign = (0..f.nir.n).any(|k| live(k) && f.sign32_lane(Val::Lane(k as u16, 0)));
    let arith = |op: Alu| {
        matches!(op, Alu::I2f | Alu::U2f | Alu::Frcp | Alu::Fmul | Alu::Fadd | Alu::Ffma | Alu::Bcsel)
            || (island && float32_op(op))
            || (sign && op == Alu::B2f)
            || (island && matches!(op, Alu::Fsin | Alu::Fcos | Alu::Flog2))
    };
    narrowed_int
        && (0..f.nir.n).filter(|&k| live(k)).all(|k| match f.nir.nodes[k] {
            NirNode { kind: Kind::Preload { .. } | Kind::Uniform { .. }, .. } => true,
            NirNode { kind: Kind::Input { loc, .. }, bits: 32, .. } => (loc as usize) < MAX_VARYINGS,
            /* a computed fp16 lane widened for a highp helper's call
             * ([`super::mod_floor::helper_argument`]) */
            NirNode { kind: Kind::Alu(Alu::F2f32), bits: 32, .. } if super::mod_floor::helper_argument(f, k) => true,
            NirNode { kind: Kind::Alu(op), bits: 32, .. } => op.is_int() || arith(op),
            /* fp16 compares of varying lanes and their `b2f`s added to
             * varying lanes (dEQP's `sequence` operator, [`b2f_sum16`]) */
            NirNode { kind: Kind::Alu(Alu::Fcmp(_) | Alu::B2f), bits: 16, .. } if reads16 && b2f_sum16(f) => true,
            NirNode { kind: Kind::Alu(op), bits: 16, src, .. } => {
                /* but the narrowing of a highp varying's own lane a mediump
                 * variable took (deqp_mixcol_ck_scale_highp's `color.yz =
                 * res` of `res = +in0`: `FADD.f32 r0.h0, r3^, 0x0.neg`), or
                 * of the value the link moved into the vertex shader
                 * (motion.rs; dEQP's `degrees(in0)`, `in0 += in1` and
                 * `++in0` of a highp float under `color * 0.25 + 0.5`:
                 * `LD_VAR_BUF_IMM.f32`, `FADD.f32 r0.h0, r0^, 0x0.neg`,
                 * `U16_TO_U32`, `FMA.v2f16`; deqp_fclane3_rnd_add_assign_
                 * highp_float, deqp_c1_fcolnode_*) */
                matches!(op, Alu::F2f16 | Alu::Vec2 | Alu::Fadd | Alu::Fmul | Alu::Ffma | Alu::Fneg)
                    && (src[..op.arity()].iter().all(|&v| f.input_lane(v).is_none())
                        || (reads16 && op != Alu::F2f16 && op != Alu::Vec2)
                        || (op == Alu::F2f16 && f.hp_lane(src[0])))
            }
            _ => false,
        })
        && f.nlook == 0
        && f.discards == 0
        && f.nir.nifs == 0
        && f.nir.nloops == 0
}

/// An [`int_colour16`] shader whose fp16 arithmetic also reads varying
/// lanes (`b * a` of a `mediump vec4 b` beside the narrowed `float(g)`,
/// deqp_fs16const_scalar_conversion_fragment_40): Mesa converts the lanes
/// read (`nir_lower_mediump_io`, `V2F32_TO_V2F16`) and pairs the one-lane
/// operations (`nir_opt_vectorize`), as [`convert_inputs16`] and
/// [`vectorize16`] do (mod.rs). A pair of two narrowed lanes and one of
/// varying products meet in one `FMA.v2f16`.
pub fn int_colour16_inputs(f: &Fs<'_>) -> bool {
    let live = |k: usize| f.live[k / 64] >> (k % 64) & 1 != 0;
    !f.prec.highp
        && (0..f.nir.n).any(|k| {
            live(k)
                && matches!(f.nir.nodes[k], NirNode { kind: Kind::Alu(Alu::Fmul | Alu::Fadd | Alu::Ffma), bits: 16, width: 1, src }
                    if src[..2].iter().any(|&v| f.input_lane(v).is_some()))
        })
}

/// The route of [`int_colour16_inputs`] once its lanes are converted
/// ([`convert_inputs16`]): an integer's float narrowed beside them.
pub(super) fn int_inputs16(f: &Fs<'_>) -> bool {
    let live = |k: usize| f.live[k / 64] >> (k % 64) & 1 != 0;
    f.inputs16
        && !f.prec.highp
        && (0..f.nir.n).any(|k| {
            live(k)
                && matches!(f.nir.nodes[k], NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src }
                    if f.int_float(src[0]))
        })
}

/// The compares `lanes` (lane order) of an `all` / `any` of an equality in
/// `lower_reduction`'s order ([`walk_nodes`]'s Bany/Ball arm): before merge
/// `accs[0]` the last two lanes' (the last first), before each later merge
/// the next lane down. Each compare that is a node of the graph is taken
/// out of the order and put back there; any other lane (a constant, a
/// folded value) is left alone.
pub(super) fn reduction_order(f: &mut Fs<'_>, lanes: &[Val], accs: &[Val]) -> Result<(), MaliError> {
    let defect = MaliError::Defect(Defect::IrIndex);
    let n = lanes.len();
    let node = |v: Val| match v {
        Val::Lane(x, 0) => Some(x),
        _ => None,
    };
    for (k, acc) in accs.iter().enumerate() {
        let before: &[usize] = if k == 0 { &[n - 1, n - 2] } else { &[n - 2 - k] };
        let a = node(*acc).ok_or(defect)?;
        for &i in before {
            let Some(e) = node(lanes[i]) else { continue };
            /* (or a bool word's `inot`, `ieq(b, false)`: deqp_intval4_uapi_bvec4_fs's
             * `== bvec4(false, true, true, false)`, x's `.not` read last) */
            if !matches!(f.nir.nodes[e as usize].kind, Kind::Alu(Alu::Icmp(_) | Alu::Fcmp(_) | Alu::Inot)) {
                continue;
            }
            let Some(from) = f.nir.order[..f.nir.len].iter().position(|&x| x == e) else { continue };
            f.nir.order.copy_within(from + 1..f.nir.len, from);
            let to = f.nir.order[..f.nir.len - 1].iter().position(|&x| x == a).ok_or(defect)?;
            f.nir.order.copy_within(to..f.nir.len - 1, to + 1);
            f.nir.order[to] = e;
            /* the `i2i32` that widens a 16-bit compare for the 32-bit
             * merge ([`Fs::mask_op`]) follows it, right after it */
            let widen = (0..f.nir.len).map(|j| f.nir.order[j]).find(|&w| {
                matches!(f.nir.nodes[w as usize], NirNode { kind: Kind::Alu(Alu::I2i32), src: [Val::Lane(s, 0), ..], .. } if s == e)
            });
            if let Some(w) = widen {
                let from = f.nir.order[..f.nir.len].iter().position(|&x| x == w).ok_or(defect)?;
                if from < to {
                    f.nir.order.copy_within(from + 1..=to, from);
                    f.nir.order[to] = w;
                }
            }
        }
    }
    Ok(())
}

/// `nir_opt_constant_folding` of one lane of a 16-bit `fmul` or `fadd` of
/// two constants (`p`, `q` fp16 halves, [`Fs::alu16`]'s operands): the
/// result rounded to fp16, as the walk holds a constant (its fp32 bits,
/// [`super::super::select::f16_bits`]).
pub(super) fn fold16(a: AluOp, p: Val, q: Val) -> Result<u32, MaliError> {
    let (Val::Const(p), Val::Const(q)) = (p, q) else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let h = |b: u32| f32::from_bits(super::super::select::f16_bits(b as u16));
    let r = if a == AluOp::Fmul { h(p) * h(q) } else { h(p) + h(q) };
    f16_rtne(r.to_bits()).map(super::super::select::f16_bits).ok_or(MaliError::Fp16Inexact)
}

/// `nir_lower_mediump_io`'s conversion of each varying lane a mediump
/// shader's fp16 operations read, made explicit for [`select_highp`]
/// (nir_lower_mediump.c: the `f2fmp` right after the load, `nir_opt_move`
/// keeping the load just before it): the lanes of one aligned pair both
/// read are one conversion of two lanes (`nir_opt_vectorize` pairs the two
/// `f2f16`, `V2F32_TO_V2F16 r0, r0^, r1^`), a lane read alone its own
/// (`FADD.f32 r1.h0, r2^, 0x0.neg`), in lane order after the load
/// (deqp_intval_reslib_bvec_fs: x and y paired, z alone;
/// deqp_intval_opfs_equal_bvec2: `v_in0`'s y and w each alone, `v_in1`'s x
/// and y paired). The fp16 readers then read the conversion's lanes, which
/// [`vectorize16`] pairs by ([`lane_key`]). An integer's conversion of a
/// lane (`f2i32`, [`Fs::int_lane`]) keeps reading the word as loaded.
///
/// Lanes the link laid out as one ([`layout`]: Mesa's `deduplicate_outputs`
/// makes the fragment shader read the first of equal lanes) are one load,
/// so their conversions are one (`nir_opt_cse`): a varying whose lanes read
/// are all that one lane has one conversion of it alone, which every reader
/// reads (deqp_varylink_swz_xx: `out0 = in0.xx`, then `FADD.f32 r0.h0, r0^,
/// 0x0.neg` and the subtraction's `r0^.h00`). Equal lanes beside another
/// lane read are the distinct lanes' conversions, each merged lane read
/// from its first lane's (deqp_varylink2_swz_mixed: `out0 = in0.grg`, one
/// `.v2` load, `V2F32_TO_V2F16 r0, r0^, r1^`, lane 2 read as lane 0;
/// deqp_varylink2_mediump_vec4_abba: the pair of the two distinct lanes
/// converted, the merged lanes read from it); the distinct lanes pair by
/// their place in the slot the link compacted
/// (deqp_varylink2_mediump_vec4_yyw, _vec3_bbg, _vec4_aaag). Equal lanes of two varyings have no reference:
/// refused by name.
///
/// A matrix column's conversion (`matrix`: bit `l` for each fragment
/// varying location that is a matrix's column, mod.rs `matrix_inputs`)
/// stands right before its first fp16 reader, not after the load: the
/// GLSL front end's `lower_precision` converts the column where the
/// expression reads it (deqp_varylink2_mat2: the load, column 0's
/// `V2F32_TO_V2F16` and subtraction, then column 1's).
pub fn convert_inputs16(f: &mut Fs<'_>, matrix: u32) -> Result<(), MaliError> {
    let defect = MaliError::Defect(Defect::IrIndex);
    f.inputs16 = true;
    /* the lanes read: bit c of word (input node) */
    let mut read = [0u8; MAX_NODES];
    /* and a 16-bit phi's ([`Fs::phi`], a guard's join of [`read16`]) */
    let arity = |f: &Fs<'_>, k: Kind| match k {
        Kind::Alu(op) => Some(op.arity()),
        Kind::Phi if f.read16 => Some(2),
        _ => None,
    };
    for id in 0..f.nir.n {
        let nd = f.nir.nodes[id];
        let Some(arity) = arity(f, nd.kind) else { continue };
        if nd.bits != 16 || !f.read(Val::Lane(id as u16, 0)) {
            continue;
        }
        for &v in &nd.src[..arity] {
            if let Some((loc, c)) = f.input_lane(v) {
                if (loc as usize) < MAX_VARYINGS {
                    let Val::Lane(n, _) = v else { return Err(defect) };
                    read[n as usize] |= 1 << (c & 3);
                }
            }
        }
    }
    /* the lanes read, as laid out: (slot, lane), the input node, its lane
     * there, the lane's conversion */
    let mut places = [((0u8, 0u8), 0usize, 0u8, Val::Undef); 4 * MAX_VARYINGS];
    let mut nplaces = 0;
    /* a lane already converted with a lane of another load the link packed
     * into the same slot beside it: (input node, lane, its conversion) */
    let mut ext = [(usize::MAX, 0u8, Val::Undef); 4 * MAX_VARYINGS];
    let mut next = 0;
    for n in 0..f.nir.n {
        if read[n] == 0 {
            continue;
        }
        let Kind::Input { loc, .. } = f.nir.nodes[n].kind else { return Err(defect) };
        let of = *f.lane_of.get(loc as usize).ok_or(defect)?;
        let column = |l: u8| matrix & 1u32.checked_shl(u32::from(l)).unwrap_or(0) != 0;
        /* the lanes read that the link laid out as an earlier lane read
         * of this load, and that lane (`from`); and those laid out as a
         * lane of an earlier column of a matrix, read from that column's
         * conversion (`other`: deqp_varylink2_int_to_mat2's `mat2(in0)` of
         * an int, whose diagonal the link merges, one `.f32` load) */
        let mut merged = 0u8;
        /* the earlier lane read of the same place, for each merged lane */
        let mut from = [0usize; 4];
        let mut first_at = [None::<(u8, u8)>; 4];
        let mut other = [Val::Undef; 4];
        for c in (0..4).filter(|&c| read[n] & 1 << c != 0) {
            let Some(at) = of[c] else { continue };
            first_at[c] = Some(at);
            match places[..nplaces].iter().find(|x| x.0 == at) {
                Some(&(_, m, ..)) if m == n => {
                    merged |= 1 << c;
                    from[c] = (0..c).find(|&d| first_at[d] == Some(at)).ok_or(defect)?;
                }
                Some(&(_, m, _, v))
                    if column(loc)
                        && v != Val::Undef
                        && matches!(f.nir.nodes[m].kind, Kind::Input { loc: l, .. } if column(l)) =>
                {
                    other[c] = v;
                }
                Some(_) => return Err(MaliError::VaryingDuplicate),
                None => {
                    *places.get_mut(nplaces).ok_or(defect)? = (at, n, c as u8, Val::Undef);
                    nplaces += 1;
                }
            }
        }
        /* the lanes converted (one per place), each merged one read in place
         * of the earlier lane of its place (deqp_varylink2_swz_mixed:
         * `in0.grg`, lanes 0 and 1 converted as a pair, lane 2 read from
         * lane 0's conversion; deqp_varylink2_mediump_vec4_abba, `in0.abba`:
         * lanes 0 and 1 one pair, 3 and 2 read from them) */
        for &(m, c, v) in &ext[..next] {
            if m == n {
                other[c as usize & 3] = v;
            }
        }
        let elsewhere = (0..4).filter(|&c| other[c] != Val::Undef).fold(0u8, |b, c| b | 1 << c);
        let lanes = read[n] & !merged & !elsewhere;
        let mut at = f.origin[n];
        /* in the order right after the load, lane by lane: a node's place
         * among those of one key is its place in the order; a matrix
         * column's right before its first fp16 reader, at its key, unless
         * a global took the column whole ([`Fs::var_to_global`]: Mesa's
         * loads and `f2f16`s all stand at that copy, deqp_irdef_mat3_linkage) */
        let mut after = f.nir.order[..f.nir.len].iter().position(|&x| x as usize == n).ok_or(defect)? + 1;
        let to_global = f.var_to_global & 1u32.checked_shl(u32::from(loc)).unwrap_or(0) != 0;
        let column_pairs = !to_global && matrix & 1u32.checked_shl(u32::from(loc)).unwrap_or(0) != 0;
        if column_pairs {
            let reads_n = |id: u16| {
                let nd = f.nir.nodes[id as usize];
                matches!(nd.kind, Kind::Alu(op) if nd.bits == 16
                    && nd.src[..op.arity()].iter().any(|s| matches!(*s, Val::Lane(x, _) if x as usize == n)))
            };
            if let Some(k) = (after..f.nir.len).find(|&k| reads_n(f.nir.order[k])) {
                after = k;
                at = f.origin[f.nir.order[k] as usize];
            }
        }
        let mut conv = [Val::Undef; 4];
        /* the lane paired with lane `c`: the next one when both are read
         * and `c` is even; with a lane merged, the one at the next place of
         * the slot when `c`'s place is even (the link compacts the slot:
         * deqp_varylink2_mediump_vec4_yyw's `in0.yyw` stores y and w as
         * `VAR0.xy`, which Mesa converts as one pair, `V2F32_TO_V2F16 r0,
         * r0^, r1^`) */
        let partner = |c: usize| -> Option<usize> {
            /* a varying whose first lane the link packed last in the slot
             * before, converted beside that slot's lane already (`beside`,
             * below): its next two lanes are a pair of its own slot, which
             * Mesa converts as one (gm2_bumph_1's `v_t` after `v_uv` and
             * `v_n`: `V2F32_TO_V2F16 r3, r6^, r7^` of n.z and t.x, then
             * `V2F32_TO_V2F16 r6, r8^, r9^` of t.y and t.z) */
            if merged == 0 && c == 1 && elsewhere == 1 && lanes & 6 == 6 {
                if let (Some((slot, l)), Some(hi)) = (of[1], of[2]) {
                    if l % 2 == 0 && hi == (slot, l + 1) {
                        return Some(2);
                    }
                }
            }
            if merged == 0 {
                /* a vec3's y and z once its x went beside the lane before
                 * it in the slot: the link packed the varying across two
                 * slots' pairs, and Mesa converts the loaded vector's
                 * aligned pairs (gm2_terrtex_4: `v_b` at lanes 1..3 of the
                 * second slot, `V2F32_TO_V2F16 r3, r8^, r9^` of `(v_t.z,
                 * v_b.x)`, then `V2F32_TO_V2F16 r4, r10^, r11^`) */
                if c == 1 && elsewhere & 1 != 0 && lanes & 6 == 6 {
                    if let (Some((s, l)), Some(hi)) = (of[1], of[2]) {
                        if l % 2 == 0 && hi == (s, l + 1) {
                            return Some(2);
                        }
                    }
                }
            }
            if merged == 0 && (c + 1 >= 4 || of[c].is_none() || of[c + 1].is_none()) {
                return (c.is_multiple_of(2) && lanes & 3 << c == 3 << c).then_some(c + 1);
            }
            let (slot, l) = of[c]?;
            if l % 2 != 0 {
                return None;
            }
            (c + 1..4).find(|&d| lanes & 1 << d != 0 && of[d] == Some((slot, l + 1)))
        };
        let mut done = 0u8;
        let mut c = 0;
        while c < 4 {
            if lanes & 1 << c == 0 || done & 1 << c != 0 {
                c += 1;
                continue;
            }
            let pair = partner(c);
            /* a lane alone in its load beside a lane of another load the
             * link packed into the same slot (dEQP's scalar varyings
             * `v_in0`, `v_in1`: one `.v2` load, `V2F32_TO_V2F16 r0, r0^,
             * r1^`, deqp_fsintres_vcomb_int_bool_bvec2): the two are one
             * conversion. Each load's `f2fmp` stands right after it and
             * `nir_opt_vectorize` keeps the first one's lane low, whichever
             * lane of the slot that is (deqp_fsopform_bm_conv_float_int_vec2:
             * `v_in1`, the slot's y, loaded first for `int(v_in1 * 1.0025)`,
             * `V2F32_TO_V2F16 r0, r1^, r0^`; deqp_audit_f1_conv_vec3_float
             * _to_mat2_fs: `in0` at y..w read before `in1` at x, the same) */
            let place = |x: usize| f.nir.order[..f.nir.len].iter().position(|&o| o as usize == x);
            let beside = if pair.is_none() && merged == 0 {
                of[c].and_then(|(slot, l)| {
                    (0..f.nir.n).filter(|&m| m != n && read[m] != 0).find_map(|m| {
                        let Kind::Input { loc: lm, .. } = f.nir.nodes[m].kind else { return None };
                        let om = f.lane_of.get(lm as usize)?;
                        let d = (0..4).find(|&d| read[m] & 1 << d != 0 && om[d] == Some((slot, l ^ 1)))?;
                        let taken = ext[..next].iter().any(|x| x.0 == m && x.1 == d as u8)
                            || places[..nplaces].iter().any(|x| x.1 == m);
                        (!taken).then_some((m, d as u8, place(n)? < place(m)?))
                    })
                })
            } else {
                None
            };
            let (src, width) = match (pair, beside) {
                (Some(d), _) => ([Val::Lane(n as u16, c as u8), Val::Lane(n as u16, d as u8), Val::Undef], 2),
                (None, Some((m, d, true))) => ([Val::Lane(n as u16, c as u8), Val::Lane(m as u16, d), Val::Undef], 2),
                (None, Some((m, d, false))) => ([Val::Lane(m as u16, d), Val::Lane(n as u16, c as u8), Val::Undef], 2),
                (None, None) => ([Val::Lane(n as u16, c as u8), Val::Undef, Val::Undef], 1),
            };
            let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src, bits: 16, width };
            /* a matrix column no global took ([`Fs::var_to_global`]): each
             * conversion right before the first operation that reads its
             * lanes (with the nodes of that operation's IR instruction),
             * GLSL's `f2fmp` of each read that `nir_opt_vectorize` paired
             * (deqp_irdef_mat3_datatypes' `a[0][0] + a[0][1] + a[0][2]`:
             * `V2F32_TO_V2F16` of x and y, their `FADD.v2f16`, then that of
             * z and w before the sum reads z) */
            if column_pairs {
                let lane_of_pair = |s: Val| match s {
                    Val::Lane(x, l) => x as usize == n && (l as usize == c || pair == Some(l as usize)),
                    _ => false,
                };
                let reads = |id: u16| {
                    let nd = f.nir.nodes[id as usize];
                    matches!(nd.kind, Kind::Alu(op) if nd.bits == 16 && op != Alu::F2f16
                        && nd.src[..op.arity()].iter().any(|&s| lane_of_pair(s)))
                };
                if let Some(mut k) = (after..f.nir.len).find(|&k| reads(f.nir.order[k])) {
                    let origin = |k: usize| f.origin[f.nir.order[k] as usize];
                    while k > after && origin(k - 1) == origin(k) {
                        k -= 1;
                    }
                    after = k;
                    at = origin(k);
                }
            }
            let id = match f.nir.nodes[..f.nir.n].iter().position(|x| *x == nd) {
                Some(i) => i as u16,
                None => {
                    let id = f.nir.insert_before(after, nd)?;
                    f.nir.block[id as usize] = f.nir.block[n];
                    f.origin[id as usize] = at;
                    after += 1;
                    id
                }
            };
            conv[c] = Val::Lane(id, 0);
            if let Some((m, d, low)) = beside {
                conv[c] = Val::Lane(id, u8::from(!low));
                *ext.get_mut(next).ok_or(defect)? = (m, d, Val::Lane(id, u8::from(low)));
                next += 1;
            }
            done |= 1 << c;
            if let Some(d) = pair {
                conv[d] = Val::Lane(id, 1);
                done |= 1 << d;
            }
            c += 1;
        }
        for c in (0..4).filter(|&c| merged & 1 << c != 0) {
            conv[c] = conv[from[c]];
        }
        for c in (0..4).filter(|&c| elsewhere & 1 << c != 0) {
            conv[c] = other[c];
        }
        for p in places[..nplaces].iter_mut().filter(|p| p.1 == n) {
            p.3 = conv[p.2 as usize & 3];
        }
        for id in 0..f.nir.n {
            let nd = f.nir.nodes[id];
            let Some(arity) = arity(f, nd.kind) else { continue };
            if nd.bits != 16 || nd.kind == Kind::Alu(Alu::F2f16) {
                continue;
            }
            for s in 0..arity {
                if let Val::Lane(m, c) = f.nir.nodes[id].src[s] {
                    if m as usize == n && conv[c as usize & 3] != Val::Undef {
                        f.nir.nodes[id].src[s] = conv[c as usize & 3];
                    }
                }
            }
        }
    }
    Ok(())
}

/// The mediump shader `f` converted varying lanes for its fp16 operations
/// ([`convert_inputs16`]): their lanes pair as a ladder's ([`vectorize16`])
/// and the compares move to their readers ([`nir::move_compares`]). Not
/// the pairs [`vectorise_int_sources`] converts for a colour of masks,
/// whose route stays as it is (intbig_case42, intloop_int_compare).
pub fn inputs16(f: &Fs<'_>) -> bool {
    f.inputs16
}

/// The 32-bit compare `c` a mediump colour's select reads, emitted where
/// the select's conversion stands when [`select_highp`] left it for there.
pub(super) fn store_cmp(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    lv: &Leaves,
    val: &mut [Option<Src>],
    rows: &mut u128,
    c: usize,
) -> Result<(), MaliError> {
    let nd = f.nir.nodes[c];
    let (Kind::Alu(op @ (Alu::Icmp(_) | Alu::Fcmp(_))), 32) = (nd.kind, nd.bits) else { return Ok(()) };
    if val.get(c).copied().flatten().is_some() {
        return Ok(());
    }
    let s = [src32(f, lv, val, nd.src[0])?, src32(f, lv, val, nd.src[1])?];
    let r = row(p, rows, Row { op, bits: 32, width: 1 }, &s)?;
    *val.get_mut(c).ok_or(MaliError::Defect(Defect::IrIndex))? = Some(Src::ssa(r));
    Ok(())
}
