// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Derivative, coordinate and cube lanes, and the late rules over the
//! pairs.

use super::*;

/// Lane `v`, a product by -2.0, is `reflect`'s `-2.0 * dot(N, I)`: read
/// only as the first source of an `ffma` (`reflect` is `I - 2.0 * dot(N,
/// I) * N`, which the front end lowers to `ffma(-2.0 * d, N, I)`). Mesa makes
/// `2.0 * d` `fadd(d, d)` (nir_opt_algebraic.py:274) and the negation a
/// modifier of each reader, whatever `d`'s operands are (gm2_l6refl_1,
/// `I` a negation with a constant under it: `FADD.v2f16 r5, r5^.h00,
/// r5^.h00`, then `FMA.v2f16 r2, r5.neg.h00, r3.h00, r2^.h00`), as
/// [`vec_tree`]'s forms have it (fsvec_reflect_mediump).
pub(super) fn reflect_scale(f: &Fs<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    let mut read = false;
    for (u, _) in f.nir.uses(n) {
        let nd = f.nir.nodes[u as usize];
        if nd.kind != Kind::Alu(Alu::Ffma) || nd.src[0] != v {
            return false;
        }
        read = true;
    }
    read
}

/// Lane `v` is the `fneg` that `fmul(fneg(a), b)`'s rule makes of a vector
/// product (nir_opt_algebraic.py:2387, [`Fs::op`]): an `fneg` of an `fmul`
/// of the same IR instruction, both lanes of a vector operation. Mesa's
/// replacement is a vector `fmul`, then a vector `fneg`, each split by
/// `nir_lower_alu_width` afterwards: every pair's product stands before
/// every pair's negation (gm2_cprod_1's `normalize(-vp.xyz)`: the xy and z
/// `FMA.v2f16` by the `FRSQ.f16`, then the two `FADD.v2f16 .neg`), as
/// `sqrt`'s `frcp` after both pairs' `frsq` ([`lane_tree`]).
pub(super) fn late_neg(f: &Fs<'_>, v: Val) -> bool {
    match (v, f.alu_of(v)) {
        (Val::Lane(n, _), Some((Alu::Fneg, [s @ Val::Lane(m, _), ..]))) => {
            matches!(f.alu_of(s), Some((Alu::Fmul, _)))
                && f.key(s) == f.key(v)
                && f.is_vector_node(n)
                && f.is_vector_node(m)
        }
        _ => false,
    }
}

/// Node `p` of one lane ([`lane_tree`]), one node for one value
/// (`nir_opt_cse`): `normalize`'s `frsq` read by the x,y pair's product and
/// by z's (fsvec_normalize_mediump: one `FRSQ.f16`), its tree's leaves and
/// operations made once.
pub(super) fn lone_node(pr: &mut Pairs, p: P, place: (u32, u8)) -> Result<PairId, MaliError> {
    if let Some(i) = (0..pr.n).find(|&i| pr.scalar[i] && pr.nodes[i] == p) {
        return Ok(PairId::new(i));
    }
    let x = pr.push(p, place)?;
    pr.scalar[x.ix()] = true;
    Ok(x)
}

/// A derivative's operand `v` ([`lane_tree`]'s `Fddx` / `Fddy` arm) as
/// nodes of one lane, the forms fsarith_138_deriv draws (docs/notes/
/// mali-derivatives.md 2): a varying's lane, read from its converted pair
/// (`V2F32_TO_V2F16 r0, r0^, r1^`, both lanes of the aligned pair
/// converted together: [`Leaf::Half`] through the lane's own half, which
/// [`op`] widens for the `CLPER` or the product reads as `r0.h11`); a lane
/// of the narrowed position alone ([`Leaf::FragLane`], `FADD.f32 r3.h0`);
/// or, with `scaled`, `dFdy`'s product of one of those with the y-flip's
/// narrowed lane (`FMA.v2f16 r1, r1^.h00, r2.h00, 0x0.neg`), the narrowing
/// `f2f16(T.x)` one node for the shader (`FADD.f32 r2.h0, u2.w0, 0x0.neg`,
/// `nir_opt_cse`). A uniform's component, a texel, a constant or any
/// computed lane has no reference ([`MaliError::FsOperandForm`]).
pub(super) fn deriv_operand(
    f: &Fs<'_>,
    pr: &mut Pairs,
    v: Val,
    pair: u8,
    ubo: &UboLayout,
    scaled: bool,
) -> Result<PairId, MaliError> {
    let place = (f.key(v), pair);
    let wpos16 = |f: &Fs<'_>, t: Val| match t {
        Val::Lane(n, 0) => matches!(
            f.nir.nodes[n as usize],
            NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 1, src: [Val::Lane(u, 0), ..] }
                if matches!(f.nir.nodes[u as usize].kind, Kind::Uniform { dword: FB_WPOS_Y_TRANSFORM, .. })
        ),
        _ => false,
    };
    let p = match (f.alu_of(v), f.input_lane(v), f.frag16_lane(v)) {
        /* the narrowed position's lane (its `f2f16` node, [`Fs::frag_coord16`]) */
        (_, _, Some(c)) => P::Leaf(Leaf::FragLane(c)),
        (Some((Alu::Fmul, [a, t, _])), ..) if scaled && wpos16(f, t) => {
            let x = deriv_operand(f, pr, a, pair, ubo, false)?;
            /* the narrowed `T.x`, once: the fp32 state word (its own row of
             * the block, select.rs `UboLayout::fs16`) through `(F2f16, 16, 1)` */
            let base = ubo.word(FB_WPOS_Y_TRANSFORM).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let leaf = Leaf::Uniform { base, comp: 0, swz: Swz::H01 };
            let made = (0..pr.n).find(|&i| match pr.nodes[i] {
                P::Op(Alu::F2f16, [l, ..]) => pr.nodes[l.ix()] == P::Leaf(leaf),
                _ => false,
            });
            let s = match made {
                Some(i) => PairId::new(i),
                None => {
                    let l = pr.push(P::Leaf(leaf), (f.key(t), pair))?;
                    pr.scalar[l.ix()] = true;
                    let s = pr.push(P::Op(Alu::F2f16, [l, PairId::NONE, PairId::NONE]), (f.key(t), pair))?;
                    pr.scalar[s.ix()] = true;
                    s
                }
            };
            P::Op(Alu::Fmul, [x, s, PairId::NONE])
        }
        (None, Some((loc, c)), _) if (loc as usize) < MAX_VARYINGS => {
            let (k, c) = index(f, loc, c)?;
            /* the lane's aligned pair, both lanes of the load and both
             * read (a lane converted alone, as `dFdy(v.y)` of a varying
             * whose x the colour does not read, has no reference here:
             * [`pair_read`]) */
            if (c | 1) >= f.varyings[k as usize].comps || !pair_read(f, k, c) {
                return Err(MaliError::FsOperandForm);
            }
            P::Leaf(Leaf::Half { k, h: c / 2, swz: if c % 2 == 0 { Swz::H00 } else { Swz::H11 } })
        }
        _ => return Err(MaliError::FsOperandForm),
    };
    let x = pr.push(p, place)?;
    pr.scalar[x.ix()] = true;
    Ok(x)
}

/// Lane `v` of a mediump shader's computed texture coordinate as nodes of
/// one lane ([`TexCoord::Computed`]): the form case 121 draws, a product of
/// a component of the run-time indexed element and a constant (`c.w *
/// 0.5`, case121.expect.json's `FMA.v2f16 r2, r1.h11, 0x38000000.h11,
/// 0x0.neg`, each source its own half in both lanes). Any other form has no
/// reference ([`MaliError::TexCoord`]).
pub(super) fn coord_lane(f: &Fs<'_>, pr: &mut Pairs, v: Val) -> Result<PairId, MaliError> {
    let place = (f.key(v), 0);
    let p = match (f.alu_of(v), f.ubo_lane(v), v) {
        (Some((Alu::Fmul, s)), ..) => {
            let x = coord_lane(f, pr, s[0])?;
            let y = coord_lane(f, pr, s[1])?;
            P::Op(Alu::Fmul, [x, y, PairId::NONE])
        }
        (None, Some(c), _) => P::Leaf(Leaf::UboLane(c)),
        /* a product with 2.0 is the late rules' `fadd(a, a)`: no reference */
        (None, None, Val::Const(F32_TWO)) => return Err(MaliError::AlgebraicForm),
        (None, None, Val::Const(c)) => P::Leaf(Leaf::Const(u32::from(f16_rtne(c).ok_or(MaliError::Fp16Inexact)?))),
        _ => return Err(MaliError::TexCoord),
    };
    let x = pr.push(p, place)?;
    pr.scalar[x.ix()] = true;
    Ok(x)
}

/// `v` is a one-lane tree [`coord_lane`] takes: products of uniform lanes
/// and constants fp16 holds, none of them 2.0.
pub(super) fn coord_lane_form(f: &Fs<'_>, v: Val) -> bool {
    match (f.alu_of(v), f.ubo_lane(v), v) {
        (Some((Alu::Fmul, s)), ..) => coord_lane_form(f, s[0]) && coord_lane_form(f, s[1]),
        (None, Some(_), _) => true,
        (None, None, Val::Const(c)) => c != F32_TWO && f16_rtne(c).is_some(),
        _ => false,
    }
}

/// The z lane of a mediump cube direction ([`select`]): an fp32 constant
/// ([`cube_lane`]), or a node of one lane read through the swizzle of its
/// half.
#[derive(Clone, Copy)]
pub(super) enum CubeLane {
    F32(u32),
    Node(PairId, Swz),
}

/// A lane of a mediump cube direction the cube ops read raw ([`select`]):
/// an fp32 constant (the link's, varyconst_101_cubebias's `0x3F800000`),
/// or lane `c` of the varying at location `loc`, the load's word. The
/// scalar lanes of [`cube_scalar_lane`] are fp32 rows of their own, made
/// at the look-up: an int uniform's word converted (`S32_TO_F32 r0,
/// u2.w0`), `float(int(v))` of a varying's lane (`FROUND.f32.rtz` of the
/// load's word), or an fp16 node's half widened (`F16_TO_F32 r0,
/// u2.w0.h0` of a mediump uniform). `Wide` is an fp32 sum or product of
/// such lanes ([`cube_wide_lane`]), rows on the loads' words.
#[derive(Clone, Copy)]
pub(super) enum RawLane {
    F32(u32),
    Input(u8, u8),
    Int { base: u16, comp: u8 },
    Trunc(u8, u8),
    Node(PairId, Swz),
    Wide(Val),
}

impl RawLane {
    /// The varying lane whose load word this lane reads: `(loc, c)`.
    pub(super) fn load_lane(self) -> Option<(u8, u8)> {
        match self {
            RawLane::Input(loc, c) | RawLane::Trunc(loc, c) => Some((loc, c)),
            _ => None,
        }
    }
}

/// Lane `c` of load `k` is a lane of a `vec3` or `vec4` varying. Its
/// `f2fmp` is one conversion of the variable's lanes, which NIR splits
/// into scalars in lane order, so a pair of it and a single float's lane
/// below it keeps the even lane low whichever lane a tree reads first
/// (deqp_texcube_arith_51's `d` and `h.x` packed as x, y: `V2F32_TO_V2F16
/// r1, r2^, r3^`, then `MKVEC.v2i16 r3, r1.h1, r2.h0` of `h.xy` before
/// `MKVEC.v2i16 r1, r0.h0, r1^.h0` of `d`; deqp_texcube_arith_52).
pub(super) fn wide_varying_lane(f: &Fs<'_>, k: usize, c: u8) -> bool {
    let Some(v) = f.varyings[..f.nvar].get(k) else { return false };
    (0..MAX_VARYINGS)
        .any(|l| f.var_comps[l] >= 3 && f.lane_of[l].iter().flatten().any(|&(s, lane)| s == v.location && lane == c))
}

/// The key of the first live read of the variable whose lane `c` of load
/// `k` is (a matrix's columns are one variable: its first column's), where
/// lower_precision's `f2fmp` of it stands; `u32::MAX` for no variable.
pub(super) fn lane_first_read(f: &Fs<'_>, k: usize, c: u8) -> u32 {
    let Some(v) = f.varyings[..f.nvar].get(k) else { return u32::MAX };
    let Some(l) =
        (0..MAX_VARYINGS).find(|&l| f.lane_of[l].iter().flatten().any(|&(s, lane)| s == v.location && lane == c))
    else {
        return u32::MAX;
    };
    let base = f.mat_base(l as u8);
    (0..MAX_VARYINGS).filter(|&x| f.mat_base(x as u8) == base).map(|x| f.var_live_key[x]).min().unwrap_or(u32::MAX)
}

/// Lane `v` of a mediump cube direction is an fp32 sum or product that
/// lower_precision left unlowered, its leaves constants, varying lanes and
/// `float(int(v))` of a varying's lane ([`cube_scalar_lane`]) or, in
/// `int_ok`, an int uniform's float: Mesa computes it on the loads' fp32
/// words (deqp_texcube_arith_allf11's `vec3(-2.0, true, int(c)).gbr + b`:
/// `FROUND.f32.rtz r0, r0^`, `FADD_IMM.f32 r1, r1^, #0x3F800000`, `FADD.f32
/// r0, r0^, r2^`, `FADD_IMM.f32 r2, r3^, #0xC0000000`). A widened fp16
/// value in it has no reference.
pub(super) fn cube_wide_lane(f: &Fs<'_>, v: Val, int_ok: bool) -> bool {
    fn walk(f: &Fs<'_>, v: Val, int_ok: bool, depth: u8) -> bool {
        match cube_scalar_lane(f, v) {
            Some(ScalarLane::Const | ScalarLane::Input(..) | ScalarLane::Trunc(..)) => return depth > 0,
            Some(ScalarLane::Int(_)) => return depth > 0 && int_ok,
            Some(ScalarLane::Uniform(_)) => return false,
            None => {}
        }
        let Val::Lane(n, _) = v else { return false };
        let nd = f.nir.nodes[n as usize];
        /* a negated varying lane as an operand, the row's `.neg`
         * (deqp_tc5_rnd_135's `vec3(-2, -5.25, m) - l`) */
        if let (Kind::Alu(Alu::Fneg), 32, true) = (nd.kind, nd.bits, depth > 0) {
            return matches!(cube_scalar_lane(f, nd.src[0]), Some(ScalarLane::Input(..)));
        }
        matches!(nd.kind, Kind::Alu(Alu::Fadd | Alu::Fmul))
            && nd.bits == 32
            && depth < 4
            && nd.src[..2].iter().all(|&s| walk(f, s, int_ok, depth + 1))
    }
    walk(f, v, int_ok, 0)
}

/// The varying lanes an fp32 lane ([`cube_wide_lane`]) reads as the loads'
/// words, `(location, lane)`, into `out` from `n`; the count after.
pub(super) fn cube_wide_reads(f: &Fs<'_>, v: Val, out: &mut [(u8, u8); 8], n: usize) -> usize {
    match cube_scalar_lane(f, v) {
        Some(ScalarLane::Input(loc, c) | ScalarLane::Trunc(loc, c)) if n < out.len() => {
            out[n] = (loc, c);
            n + 1
        }
        Some(_) => n,
        None => match f.alu_of(v) {
            Some((Alu::Fadd | Alu::Fmul, [a, b, _])) => {
                let n = cube_wide_reads(f, a, out, n);
                cube_wide_reads(f, b, out, n)
            }
            Some((Alu::Fneg, [a, ..])) => cube_wide_reads(f, a, out, n),
            _ => n,
        },
    }
}

/// The kind of a lane of a mediump cube direction of scalar lanes
/// ([`cube_scalar_lane`]).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ScalarLane {
    /// A constant.
    Const,
    /// A varying's lane, read as the load's word.
    Input(u8, u8),
    /// The float of an int uniform's word (`S32_TO_F32`).
    Int(u16),
    /// `float(int(v))` of a varying's lane (`FROUND.f32.rtz`).
    Trunc(u8, u8),
    /// A mediump uniform's component (`F16_TO_F32` of its half).
    Uniform(u16),
}

/// Lane `v` of a mediump cube direction whose lanes are each a value of
/// its own that the cube ops read at fp32, with no fp16 arithmetic
/// between (`shaders.random.texture.fragment`'s `vec3(d, c, int(b))`,
/// deqp_texcoord_rnd_int_lane; `vec3(e, d, c)` of a constant, an int
/// uniform and a float uniform, deqp_texlook_rnd_cube0). A texture argument
/// stays as it is (`visit_enter(ir_texture *)`, lower_precision.cpp:785-790),
/// so Mesa keeps every such lane fp32: an int's `i2f32` is `S32_TO_F32` of
/// the uniform word, `i2f32(f2i32(v))` is `ftrunc` (`FROUND.f32.rtz` of the
/// load's word), a varying's lane the load's word, a constant a cube row's
/// operand, and only a mediump uniform's lane is an fp16 value, widened by
/// its `f2f32` (Mesa 26.2.1's G610 drm-shim: deqp_tc5_rnd_3, _39, _149,
/// deqp_texcube_lane_2, _82). None: any other lane.
pub(super) fn cube_scalar_lane(f: &Fs<'_>, v: Val) -> Option<ScalarLane> {
    if let Val::Const(_) = v {
        return Some(ScalarLane::Const);
    }
    if let Some(d) = f.int_uniform_float(v) {
        return Some(ScalarLane::Int(d));
    }
    let varying = |v: Val| f.input_lane(v).filter(|&(loc, _)| (loc as usize) < MAX_VARYINGS);
    match f.alu_of(v) {
        None if f.uniform_dword(v).is_some() => f.uniform_dword(v).map(ScalarLane::Uniform),
        None => varying(v).map(|(loc, c)| ScalarLane::Input(loc, c)),
        Some((Alu::I2f, [i, ..])) => match f.alu_of(i) {
            Some((Alu::F2i, [x, ..])) if f.alu_of(x).is_none() => varying(x).map(|(loc, c)| ScalarLane::Trunc(loc, c)),
            _ => None,
        },
        Some((Alu::Ftrunc, [x, ..])) if f.alu_of(x).is_none() => varying(x).map(|(loc, c)| ScalarLane::Trunc(loc, c)),
        _ => None,
    }
}

/// A mediump cube direction ([`select`]): x and y one fp16 pair and z a
/// lane alone (case41), or three raw lanes (varyconst_101_cubebias), each
/// lane of those a value of its own ([`RawLane`], [`cube_scalar_lane`]).
#[derive(Clone, Copy)]
pub(super) enum CubeDir {
    Pair(PairId, CubeLane),
    Raw([RawLane; 3]),
    /// A cube face ([`cube_face`]): one constant lane, the two others
    /// halves of one fp16 pair, or one of them the negation of its half
    /// alone.
    Face([CubeLane; 3]),
    /// x and y one fp16 pair, z an fp32 operation of two raw varying
    /// lanes, the loads' words ([`bias_pair`]'s form).
    PairWide(PairId, Alu, [(u8, u8); 2]),
}

impl CubeLane {
    pub(super) fn node(self) -> Option<PairId> {
        match self {
            CubeLane::Node(x, _) => Some(x),
            CubeLane::F32(_) => None,
        }
    }
}

/// Lane `v` of a mediump cube direction alone: a component of an fp16
/// uniform (its half of the word, `u2.w1.h0` in case41.expect.json), a
/// constant (its fp16 value, which NIR folds `f2f32(f2fmp(c))` to), or a
/// one-lane tree ([`coord_lane`]).
pub(super) fn cube_lane(f: &Fs<'_>, pr: &mut Pairs, v: Val, ubo: &UboLayout) -> Result<CubeLane, MaliError> {
    if let Val::Const(c) = v {
        let h = f16_rtne(c).ok_or(MaliError::Fp16Inexact)?;
        return Ok(CubeLane::F32(super::super::fau::half_to_float(h)));
    }
    if let (None, Some(d)) = (f.alu_of(v), f.uniform_dword(v)) {
        let (w, half, base) = ubo.half(d).ok_or(MaliError::FsUniform)?;
        let x = pr.push(P::Leaf(Leaf::Uniform { base, comp: (w - base) as u8, swz: Swz::H01 }), (f.key(v), 0))?;
        pr.scalar[x.ix()] = true;
        return Ok(CubeLane::Node(x, if half == 0 { Swz::H00 } else { Swz::H11 }));
    }
    Ok(CubeLane::Node(coord_lane(f, pr, v)?, Swz::H00))
}

/// A lane of a mediump 2D look-up's computed coordinate that the look-up
/// reads as an fp32 word ([`coord_2d_raw`]): a constant, lane `c` of the
/// varying at location `loc` (the load's word), or an int uniform's word
/// converted (`S32_TO_F32`).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum CoordLane {
    F32(u32),
    Input(u8, u8),
    Int { base: u16, comp: u8 },
}

/// The two lanes of a mediump 2D look-up's computed coordinate that the
/// look-up reads as fp32 words with no fp16 value between ([`select`]):
/// each a constant, a varying's lane read raw ([`bias_lane`]) or the float
/// of an int uniform. A texture argument stays as it is
/// (`visit_enter(ir_texture *)`, lower_precision.cpp:785-790), so a `vec2`
/// of such lanes is the loads' words, the constants themselves and the
/// conversion's fp32 value, moved into the staging registers
/// (deqp_fmaloc_tc_2d_scalar's `vec2(true, b)`: `MOV.i32 r2, 0x3F800000`,
/// `MOV.i32 r3, r0^`; deqp_tex2dc_rnd_part_bias_fp16's `d.yz`, lanes 1 and
/// 2 of a `.v3` load; deqp_tex2dc_rnd_consts_bias_fp16's two FAU words;
/// deqp_tex2dc_rnd_int_lane's `vec2(e, d)` of an int uniform `d`:
/// `S32_TO_F32 r0, u2.w0`, `MOV.i32 r3, r0^`). Measured the same on Mesa
/// 26.2.1's drm-shim, with no reference kept: one lane in both, a `vec2`
/// varying's lanes swapped, two int uniforms, two float varyings. None: a
/// lane is computed otherwise, and the coordinate is a pair
/// ([`vectorise`]).
pub(super) fn coord_2d_raw(f: &Fs<'_>, src: [Val; 3], ubo: &UboLayout) -> Option<[CoordLane; 2]> {
    let raw = |v: Val| match v {
        Val::Const(c) => Some(CoordLane::F32(c)),
        _ if f.int_uniform_float(v).is_some() => {
            let w = ubo.word(f.int_uniform_float(v)?)?;
            let (base, _) = ubo.load_of(w)?;
            Some(CoordLane::Int { base, comp: (w - base) as u8 })
        }
        _ if f.alu_of(v).is_some() => None,
        _ => bias_lane(f, v).map(|(loc, c)| CoordLane::Input(loc, c)),
    };
    Some([raw(src[0])?, raw(src[1])?])
}

/// `build_cube_desc` ([`nir::Nir::cube_desc`]) of an fp32 direction as
/// rows, in the builder's order (case41.expect.json: `CUBEFACE1`,
/// `CUBEFACE2_V9`, `CUBE_SSEL`, `CUBE_TSEL`, `FRCP`, the `FMA`s,
/// `MUX.i32.bit`): the staging words S and T.
pub(super) fn cube_rows(p: &mut Prog<'_>, rows: &mut u128, d: [Src; 3]) -> Result<[Src; 2], MaliError> {
    let mut r = |op: Alu, s: &[Src]| -> Result<Src, MaliError> {
        Ok(Src::ssa(row(p, rows, Row { op, bits: 32, width: 1 }, s)?))
    };
    let half = Src::of(Idx::Const(F32_HALF));
    let [x, y, z] = d;
    let max = r(Alu::Cubeface1, &[x, y, z])?;
    let face = r(Alu::Cubeface2, &[x, y, z])?;
    let s = r(Alu::CubeSsel, &[z, x, face])?;
    let t = r(Alu::CubeTsel, &[y, z, face])?;
    let rcp = r(Alu::Frcp, &[max])?;
    let k = r(Alu::Fmul, &[half, rcp])?;
    let s = r(Alu::Ffma, &[s, k, half])?;
    let s = r(Alu::Fclamp(clamp::ZERO_ONE), &[s])?;
    let t = r(Alu::Ffma, &[t, k, half])?;
    let t = r(Alu::Fclamp(clamp::ZERO_ONE), &[t])?;
    Ok([r(Alu::BitfieldSelect, &[Src::of(Idx::Const(nir::CUBE_S_MASK)), s, face])?, t])
}

/// Node `x` is the negation of a varying's lanes (an aligned pair, a
/// `vec2` of two lanes, a lane alone), or a sum of two such nodes: a
/// column pair of `-matrix`, and the columns' reduction ([`select`]'s
/// gate). A word of the colour made of such a lane and a constant is its
/// lane's.
pub(super) fn negated_lane_sum(pr: &Pairs, x: PairId, depth: u8) -> bool {
    let lanes =
        |y: PairId| matches!(pr.nodes[y.ix()], P::Leaf(Leaf::Half { .. } | Leaf::Lanes { .. } | Leaf::Splat { .. }));
    match pr.nodes[x.ix()] {
        P::Op(Alu::Fneg, [y, ..]) => lanes(y),
        P::Op(Alu::Fadd, [a, b, _]) if depth < 8 => {
            negated_lane_sum(pr, a, depth + 1) && negated_lane_sum(pr, b, depth + 1)
        }
        P::Leaf(Leaf::Part { x, .. } | Leaf::Lane { x, .. } | Leaf::Zext(x)) if depth < 8 => {
            negated_lane_sum(pr, x, depth + 1)
        }
        _ => false,
    }
}

/// Node `x` is the sum of a word of the fp16 uniform block and a lane alone
/// (or that lane negated), or a sum of two such sums: a column of `matrix
/// uniform + float`, and the columns' reduction ([`select`]'s gate).
pub(super) fn uniform_lane_sum(pr: &Pairs, x: PairId, depth: u8) -> bool {
    let lane = |y: PairId| match pr.nodes[y.ix()] {
        P::Leaf(Leaf::Splat { .. }) => true,
        P::Op(Alu::Fneg, [z, ..]) => matches!(pr.nodes[z.ix()], P::Leaf(Leaf::Splat { .. })),
        _ => false,
    };
    match pr.nodes[x.ix()] {
        P::Op(Alu::Fadd, [a, b, _]) if matches!(pr.nodes[a.ix()], P::Leaf(Leaf::Uniform { .. })) => lane(b),
        P::Op(Alu::Fadd, [a, b, _]) if depth < 8 => {
            uniform_lane_sum(pr, a, depth + 1) && uniform_lane_sum(pr, b, depth + 1)
        }
        P::Leaf(Leaf::Part { x, .. }) if depth < 8 => uniform_lane_sum(pr, x, depth + 1),
        _ => false,
    }
}

/// `bifrost_nir_lower_algebraic_late` (bifrost_nir_algebraic.py:31) after
/// the fusion: a product with 2.0 in both halves is `fadd(a, a)`.
pub(super) fn late_rules(pr: &mut Pairs, roots: [PairId; 2]) {
    let mut live = [false; MAX_PAIRS];
    for r in roots {
        mark(pr, r, &mut live);
    }
    for i in 0..pr.n {
        if !live[i] {
            continue;
        }
        if let P::Op(Alu::Fmul, [a, b, _]) = pr.nodes[i] {
            /* a pair's 2.0 in both halves, a lane alone's in its low one
             * ([`lane_tree`]) */
            let two = |x: PairId| {
                let k = if pr.scalar[x.ix()] { F16X2_TWO & 0xffff } else { F16X2_TWO };
                pr.nodes[x.ix()] == P::Leaf(Leaf::Const(k))
            };
            if two(b) {
                pr.nodes[i] = P::Op(Alu::Fadd, [a, a, PairId::NONE]);
            } else if two(a) {
                pr.nodes[i] = P::Op(Alu::Fadd, [b, b, PairId::NONE]);
            }
        }
    }
}

/// The nodes a tree uses; a product the fusion took is not one of them.
/// Pair `x` is operations on gl_FragCoord's narrowed x and y
/// ([`Leaf::Frag`]) and constants alone, one of them the position: the
/// two-lane computed coordinate a reference draws (gm2_ideas_1).
pub(super) fn frag_coord_tree(pr: &Pairs, x: PairId) -> bool {
    fn walk(pr: &Pairs, x: PairId, depth: u8, frag: &mut bool) -> bool {
        match pr.nodes[x.ix()] {
            P::Leaf(Leaf::Frag) => {
                *frag = true;
                true
            }
            P::Leaf(Leaf::Const(_)) => true,
            P::Op(op, s) if depth < 8 => s.iter().take(op.arity()).all(|&y| walk(pr, y, depth + 1, frag)),
            _ => false,
        }
    }
    let mut frag = false;
    walk(pr, x, 0, &mut frag) && frag
}

/// Pair `x` is `FMA.v2f16` of a varying's converted lanes 0 and 1
/// ([`Leaf::Half`] of the load's first pair) by a splat constant plus a
/// splat constant: the two-lane computed coordinate of a vec4 varying that
/// gm2_nbshrf_4 draws (`texture2D(m, sc.st * 0.5 + 0.5)`: `LD_VAR_BUF_IMM
/// ... .v4`, `V2F32_TO_V2F16 r0, r0^, r1^`, `FMA.v2f16 r0, r0^,
/// 0x38000000.h11, 0x38000000.h11`, then `F16_TO_F32` of each half and the
/// two moves to the staging words; docs/notes/mali-tex-coords.md, section
/// TEX_COORD2). A sum alone, a product alone, a constant pair of two
/// values, a uniform, a negation or lanes 2 and 3 have no reference, nor
/// has the colour reading another lane of the same load (`* sc.z`).
pub(super) fn varying_coord_tree(pr: &Pairs, x: PairId) -> bool {
    let splat = |y: PairId| matches!(pr.nodes[y.ix()], P::Leaf(Leaf::Const(c)) if c >> 16 == c & 0xffff);
    let P::Op(Alu::Ffma, [a, b, c]) = pr.nodes[x.ix()] else { return false };
    let P::Leaf(Leaf::Half { k, h: 0, swz: Swz::H01 }) = pr.nodes[a.ix()] else { return false };
    /* the load's one reader is the coordinate's pair */
    let reads_k = |n: &P| match *n {
        P::Leaf(
            Leaf::Half { k: j, .. }
            | Leaf::Splat { k: j, .. }
            | Leaf::Mk { k: j, .. }
            | Leaf::Raw { k: j, .. }
            | Leaf::RawLane { k: j, .. }
            | Leaf::RawPair { k: j, .. }
            | Leaf::MkInt { k: j, .. },
        ) => j == k,
        P::Leaf(Leaf::Lanes { k: j, e, .. }) => j == k || e == k,
        _ => false,
    };
    /* the colour reading the same converted pair, and lane 2 as a word
     * with a constant, are the coordinate's pair kept live past the
     * look-up and the lane narrowed apart: the link's one varying for
     * `v_color = vec4(a_coords.xyz, 1.0)` and `v_coords = a_coords`
     * (deqp_irx_disc_static_loop_texture: `V2F32_TO_V2F16 r0, r0^, r1^`,
     * `FADD.f32 r1.h0, r2^, 0x0.neg`, `FMA.v2f16 r2, r0, ..`, then
     * `MKVEC.v2i16 r1, r1^.h0, u3.w0.h0` and `BLEND @r0:r1`) */
    let shared = |n: &P| {
        matches!(*n, P::Leaf(Leaf::Half { k: j, h: 0, swz: Swz::H01 }) if j == k)
            || matches!(*n, P::Leaf(Leaf::Mk { k: j, c: 2, .. }) if j == k)
    };
    let others = pr.nodes[..pr.n].iter().enumerate().any(|(i, n)| i != a.ix() && reads_k(n) && !shared(n));
    /* or the narrowed fp32 uniform words of a struct, the factor a `vec2`
     * of [`wide_lane`]s, the addend a half of their [`Leaf::WidePair`]
     * (deqp_newtext_texlanes_struct_sampler_nested's `v_coords.xy * s.b.b +
     * s.a`: `FMA.v2f16 r0, r0^, r2^, r1^.h11`) */
    let wide_part = |y: PairId| {
        matches!(pr.nodes[y.ix()], P::Leaf(Leaf::Part { x, .. })
            if matches!(pr.nodes[x.ix()], P::Leaf(Leaf::WidePair { .. })))
    };
    let wide = |y: PairId| wide_part(y) || matches!(pr.nodes[y.ix()], P::Leaf(Leaf::WideLane { .. }));
    let factor = |y: PairId| splat(y) || matches!(pr.nodes[y.ix()], P::Leaf(Leaf::Pack { x, y }) if wide(x) && wide(y));
    factor(b) && (splat(c) || wide_part(c)) && !others
}

/// Pair `x` is a sum over one varying's load that nothing else reads, of
/// the forms `shaders.random.texture.fragment` draws (plan #387
/// mali-train-5c, step TC-TC3), each byte-equal to Mesa 26.2.1:
///
/// - a constant pair minus a `vec2` varying read whole ([`Leaf::Half`] of
///   its load's one pair): `vec2(false, true) - b`, deqp_texcoord_rnd_2d
///   _const_sub's `FADD.v2f16 r0, 0x3C000000, r0^.neg`;
/// - that pair plus itself: `vec2(2, 2) * l` after the late rule,
///   deqp_texcoord_rnd_2d_splat_mul's `FADD.v2f16 r0, r0^, r0^`;
/// - a float varying's lane and a constant as a word ([`Leaf::Mk`], the
///   lane first) plus a constant pair: `vec2(d, c) - vec2(false, b)` of
///   constants `c` and `b`, deqp_texcoord_rnd_2d_vec_sub's `FADD.f32 r0.h0,
///   r0^, 0x0.neg`, `MKVEC.v2i16 r0, r0^.h0, u2.w0.h0`, `FADD_IMM.v2f16 r0,
///   r0^, #0xBC008000`. Some(true): the word first in a sum is a
///   production outside [`ADMITTED`] ([`select`] admits it here alone).
///
/// Then `F16_TO_F32` of each half and the two moves, as
/// [`varying_coord_tree`]'s. A `vec2` varying plus a constant pair
/// (gm2_constfold_5's `FADD_IMM.v2f16`), a product by a constant other
/// than 2.0 and a uniform have no reference here; nor has a load the
/// colour reads too (deqp_texcoord_disc_texture).
pub(super) fn varying_coord_sum(pr: &Pairs, x: PairId) -> Option<bool> {
    let P::Op(Alu::Fadd, [a, b, _]) = pr.nodes[x.ix()] else { return None };
    let whole = |y: PairId| match pr.nodes[y.ix()] {
        P::Leaf(Leaf::Half { k, h: 0, swz: Swz::H01 }) => Some(k),
        _ => None,
    };
    let (k, mk) = match (pr.nodes[a.ix()], pr.nodes[b.ix()]) {
        (P::Leaf(Leaf::Const(_)), P::Op(Alu::Fneg, [y, ..])) => (whole(y)?, false),
        (P::Leaf(Leaf::Mk { k, first: false, .. }), P::Leaf(Leaf::Const(_))) => (k, true),
        _ if a == b => (whole(a)?, false),
        _ => return None,
    };
    /* the load's one reader is the coordinate's pair */
    let reads_k = |n: &P| match *n {
        P::Leaf(
            Leaf::Half { k: j, .. }
            | Leaf::Splat { k: j, .. }
            | Leaf::Mk { k: j, .. }
            | Leaf::Raw { k: j, .. }
            | Leaf::RawLane { k: j, .. }
            | Leaf::RawPair { k: j, .. }
            | Leaf::MkInt { k: j, .. },
        ) => j == k,
        P::Leaf(Leaf::Lanes { k: j, e, .. }) => j == k || e == k,
        _ => false,
    };
    (pr.nodes[..pr.n].iter().filter(|n| reads_k(n)).count() == 1).then_some(mk)
}

/// Pair `x` is one of the other two-lane coordinates
/// `shaders.random.texture.fragment` draws over varyings' converted pairs
/// (plan #494 fix-tex-2d-computed), each byte-equal to Mesa 26.2.1:
///
/// - the product of two aligned pairs, of two varyings in one load or of
///   one pair with itself: `g * f`, deqp_tex2dc_rnd_prod_bias_lane's
///   `FMA.v2f16 r0, r0^, r1^, 0x0.neg`; `b * b`,
///   deqp_texmisc_tk_rnd_bias_fragcolor's `FMA.v2f16 r0, r0^, r0^, 0x0.neg`;
/// - a float varying's lane and the constant zero as a word ([`Leaf::Mk`],
///   the lane first) times an aligned pair: `vec2(d, c) * b` of a false
///   `c`, deqp_tc5_rnd_148's `U16_TO_U32 r1, r2^.h0`, `FMA.v2f16 r0, r1^,
///   r0^, 0x0.neg`;
/// - a constant pair plus an aligned pair, the constant first (`vec2(b, e) + d`):
///   deqp_tex2dc_rnd_sum_bias_lane's `FADD_IMM.v2f16 r0, r0^, #0xC2003C00`.
///   The pair first (`d + vec2(k, j)`, gm2_constfold_5) has no reference
///   here.
///
/// Then `F16_TO_F32` of each half and the two moves, as
/// [`varying_coord_tree`]'s.
pub(super) fn varying_coord_rnd(pr: &Pairs, x: PairId) -> bool {
    let whole = |y: PairId| matches!(pr.nodes[y.ix()], P::Leaf(Leaf::Half { swz: Swz::H01, .. }));
    match pr.nodes[x.ix()] {
        P::Op(Alu::Fmul, [a, b, _]) => {
            (whole(a) || matches!(pr.nodes[a.ix()], P::Leaf(Leaf::Mk { first: false, half: 0, .. }))) && whole(b)
        }
        P::Op(Alu::Fadd, [a, b, _]) => matches!(pr.nodes[a.ix()], P::Leaf(Leaf::Const(_))) && whole(b),
        _ => false,
    }
}

/// Pair `x` is `vec2(b, k) - vec2(b, j)` of one float varying's lane `b`
/// and constants `k`, `j`, which [`vectorise`] holds as the first word
/// plus the second, its constant negated, times the pair `(-1.0, 1.0)`
/// (the front end folds the constant lane's negation and keeps the
/// varying lane's). Mesa negates the second word whole
/// (deqp_tex2dc_rnd_diff_bias_shared's `vec2(b, d) - vec2(b, c)`:
/// `MKVEC.v2i16 r2, r1.h0, u2.w0.h0` of `(b, 1.0)`, `MKVEC.v2i16 r1,
/// r1^.h0, u2.w1.h0` of `(b, -29.0)`, `FADD.v2f16 r1, r1^, r2^.neg`): the
/// product is rewritten to that negation, its constant's sign put back.
/// True when `x` was this form, the two words at places outside
/// [`ADMITTED`] ([`select`] admits them here alone). Two different lanes
/// (`vec2(c, k) - vec2(b, j)`) are one conversion whose order Mesa takes
/// from the first read: no reference, refused.
pub(super) fn varying_coord_diff(pr: &mut Pairs, x: PairId) -> bool {
    /* the pair (-1.0, 1.0), the low half first */
    const NEG_FIRST: u32 = 0x3C00_BC00;
    let P::Op(Alu::Fadd, [a, m, _]) = pr.nodes[x.ix()] else { return false };
    let P::Op(Alu::Fmul, [b, k, _]) = pr.nodes[m.ix()] else { return false };
    let mk = |y: PairId| match pr.nodes[y.ix()] {
        P::Leaf(Leaf::Mk { k, c, first: false, .. }) => Some((k, c)),
        _ => None,
    };
    if mk(a).is_none() || mk(a) != mk(b) || pr.nodes[k.ix()] != P::Leaf(Leaf::Const(NEG_FIRST)) {
        return false;
    }
    if let P::Leaf(Leaf::Mk { half, .. }) = &mut pr.nodes[b.ix()] {
        *half ^= 0x8000;
    }
    pr.nodes[m.ix()] = P::Op(Alu::Fneg, [b, PairId::NONE, PairId::NONE]);
    true
}

/// `v` is the reciprocal of a vector divide's divisor lane (`fdiv(v,
/// s.xxxx)` is `fmul(v, frcp(s))`, the `frcp` made by the wide IR
/// instruction): one lane, read in both halves by the pair's product
/// (`.h00`), not an operation of two lanes. A `normalize`'s or a
/// `reflect`'s form is [`vec_tree`]'s (docs/notes/mali-vec-div.md).
pub(super) fn splat_rcp(f: &Fs<'_>, v: Val) -> bool {
    matches!(f.alu_of(v), Some((Alu::Frcp, _))) && f.wide(v) && !vec_tree(f, v)
}

/// A product of two lanes by a divisor's reciprocal ([`splat_rcp`], in
/// either source `k` of both lanes' operations): the dividend `x` or `y`
/// beside it must be an aligned pair of one load's lanes in order (Mesa
/// vectorises the divide on the dividend's own lanes, gm2_nbshrf_3's
/// `r0^` of `sc.xy`). A swizzled dividend (deqp_fclres_div_vec3_lp's
/// `v_in0.zxy / v_in1.x`: Mesa divides the load's pairs in their order,
/// then swizzles the quotients with `MKVEC.v2i16`) or a computed one has
/// no lowering here.
pub(super) fn divided_pair(
    f: &Fs<'_>,
    pr: &Pairs,
    sa: [Val; 3],
    sb: [Val; 3],
    x: PairId,
    y: PairId,
) -> Result<(), MaliError> {
    let in_order = |n: PairId| matches!(pr.nodes[n.ix()], P::Leaf(Leaf::Half { h: 0, swz: Swz::H01, .. }));
    let in_order = |n: PairId| in_order(n) || halfswap_rest::uniform_dividend(pr, n);
    let in_order = |n: PairId| in_order(n) || halfswap::mated_dividend(f, pr, sa, sb, n);
    /* the reciprocal first and a sum second is the factored sum of a
     * matrix's columns over a float (`fadd(fmul(a, b), fmul(a, c))` is
     * `fmul(a, fadd(b, c))`, [`Fs::shared_factor`]): the columns' sums on
     * their pairs, then one product by the reciprocal's lane
     * (deqp_fcr4_mat3_float_div_lp: `FRCP.f16 r5, u2.w0.h00`, the sums,
     * `FMA.v2f16 r0, r5.h00, r0^, 0x0.neg`) */
    let factored = |n: PairId| f.mat_col != 0 && matches!(pr.nodes[n.ix()], P::Op(Alu::Fadd, _));
    for (k, other) in [(1, x), (0, y)] {
        if sa[k] == sb[k]
            && splat_rcp(f, sa[k])
            && !in_order(other)
            && !(k == 0 && factored(other))
            && !cf9b_divcols::divided_column(f, pr, k, other)
            && !mated_dividend(f, pr, sa, sb, k, other)
        {
            return Err(MaliError::ColourForm);
        }
    }
    Ok(())
}

/// CF9: the dividend `other` of [`divided_pair`] is a pair of one load's
/// lanes that [`vector_mates`] made of two quotients of a swizzled varying
/// (`sa` and `sb` the sources of the two products, `k` the reciprocal's
/// place in both). dEQP's operator harness reads `in0 = v_in0.yzwx`: of
/// `in0 / in1`'s four quotients the first and the last share the varying's
/// (x, y), out of lane order, and the middle two its (z, w), the load's
/// second pair. Mesa multiplies each of the load's pairs by the reciprocal's
/// lane and swizzles the quotients after
/// (deqp_cf9_divpair_div_vec4_float_mp: `FRCP.f16 r0, r0^.h00`, `FMA.v2f16
/// r1, r1^.h10, r0.h00, 0x0.neg`, `FMA.v2f16 r0, r2^, r0^.h00, 0x0.neg`,
/// then the colour's words `MKVEC.v2i16 r2, r0.h1, r1.h1` and `MKVEC.v2i16
/// r0, r1.h0, r0^.h0`). A pair no mate made stays refused.
fn mated_dividend(f: &Fs<'_>, pr: &Pairs, sa: [Val; 3], sb: [Val; 3], k: usize, other: PairId) -> bool {
    let Val::Lane(r, _) = sa[k] else { return false };
    let product = |s: [Val; 3]| f.nir.uses(r).map(|(u, _)| u).find(|&u| f.nir.nodes[u as usize].src == s);
    let (Some(a), Some(b)) = (product(sa), product(sb)) else { return false };
    matches!(pr.nodes[other.ix()], P::Leaf(Leaf::Half { swz: Swz::H01 | Swz::H10, .. }))
        && pr.apart.get(a as usize).copied().unwrap_or(false)
        && pr.mate.get(a as usize).copied().flatten() == Some((a, b))
}

/// Pair node `x` is a varying's first two lanes times the reciprocal of
/// one of its lanes (`p = sc / sc.w; texture2D(m, p.st)`, shadow fs cf4b,
/// gm2_nbshrf_3 and _5): `FRCP.f16` of the lane, then `FMA.v2f16 r0, r0^,
/// r1^.h00, 0x0.neg` of the pair (docs/notes/mali-vec-div.md).
pub(super) fn divided_coord_tree(pr: &Pairs, x: PairId) -> bool {
    let P::Op(Alu::Fmul, [a, r, _]) = pr.nodes[x.ix()] else { return false };
    let P::Leaf(Leaf::Half { k, h: 0, swz: Swz::H01 }) = pr.nodes[a.ix()] else { return false };
    let P::Op(Alu::Frcp, [w, ..]) = pr.nodes[r.ix()] else { return false };
    pr.scalar[r.ix()]
        && matches!(pr.nodes[w.ix()], P::Leaf(Leaf::Splat { k: j, .. } | Leaf::Half { k: j, .. }) if j == k)
}

pub(super) fn mark(pr: &Pairs, x: PairId, live: &mut [bool]) {
    if live[x.ix()] {
        return;
    }
    live[x.ix()] = true;
    match pr.nodes[x.ix()] {
        P::Op(op, s) => {
            for y in s.iter().take(op.arity()) {
                mark(pr, *y, live);
            }
        }
        P::Leaf(Leaf::Zext(y) | Leaf::Lane { x: y, .. } | Leaf::Part { x: y, .. }) => mark(pr, y, live),
        P::Leaf(Leaf::Pack { x, y }) => {
            mark(pr, x, live);
            mark(pr, y, live);
        }
        P::Leaf(_) => {}
    }
}

/// Where discard node `id` stands: its IR instruction's key, or, in an
/// unrolled loop, the loop's last instruction's plus the pass, as the
/// pass's nodes ([`Fs::key`]).
pub(super) fn disc_key(f: &Fs<'_>, id: usize) -> u32 {
    f.key(Val::Lane(id as u16, 0))
}

/// The dot products with a negated lane over a last lane's product that
/// is not negated ([`Fs::neg_dots`]) are in the one form drawn: the walk
/// made lane `i`'s `ffma(fneg(a), b, acc)`, which is Mesa's when the late
/// fusion (last instruction first) cannot fuse the last lane's product
/// into the chain's first `fadd`, because a later instruction reads it
/// and was fused before (`is_only_used_by_fadd`, nir_search_helpers.h:
/// the diffuse `dot(n, l)` after `dot(n, -l)`, gm2_l6dot_1; phong's after
/// `reflect(-l, n)`). With
/// no later reader Mesa fuses that product instead and pairs the negated
/// ones (gm2_cprod_2's `FMA.v2f16 r6, r4.h10, r0.h10, 0x0.neg`, then `FMA
/// .v2f16 r6, r5.h00, r1.h00, r6^.neg.h00`): not lowered, refused by name.
pub(super) fn dot_forms(f: &Fs<'_>) -> Result<(), MaliError> {
    for &(z, top) in &f.neg_dots[..f.n_neg_dots] {
        if !f.nir.uses(z).any(|(u, _)| u > top) {
            return Err(MaliError::FsOperandForm);
        }
    }
    Ok(())
}

/// The `FROUND.f32.rtz` rows of the `float(int(v))` leaves of a cube
/// direction's fp32 lanes ([`cube_wide_lane`]), in lane order, before any
/// of their sums: the constructor's conversions stand before the vector
/// operation (deqp_texcube_arith_allf11: `ftrunc %2.x`, then the three
/// `fadd`s). Each `(location, lane, row)` into `out`.
pub(super) fn wide_truncs(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    lv: &Leaves,
    rows: &mut u128,
    lanes: [RawLane; 3],
    out: &mut [Option<(u8, u8, Src)>; 4],
) -> Result<(), MaliError> {
    let mut reads = [(0u8, 0u8); 8];
    let mut n = 0;
    for l in lanes {
        if let RawLane::Wide(v) = l {
            n = wide_trunc_leaves(f, v, &mut reads, n);
        }
    }
    let mut j = 0;
    for &(loc, c) in &reads[..n] {
        if out[..j].iter().flatten().any(|t| (t.0, t.1) == (loc, c)) {
            continue;
        }
        let slot = out.get_mut(j).ok_or(MaliError::TexCoord)?;
        let (k, l) = index(f, loc, c)?;
        let w = lv.raw[k as usize][l as usize & 3].map(Src::ssa).ok_or(MaliError::Defect(Defect::IrIndex))?;
        let r = row(p, rows, Row { op: Alu::Ftrunc, bits: 32, width: 1 }, &[w])?;
        *slot = Some((loc, c, Src::ssa(r)));
        j += 1;
    }
    Ok(())
}

/// The `float(int(v))` leaves of an fp32 lane, `(location, lane)`, into
/// `out` from `n`; the count after.
fn wide_trunc_leaves(f: &Fs<'_>, v: Val, out: &mut [(u8, u8); 8], n: usize) -> usize {
    match cube_scalar_lane(f, v) {
        Some(ScalarLane::Trunc(loc, c)) if n < out.len() => {
            out[n] = (loc, c);
            n + 1
        }
        Some(_) => n,
        None => match f.alu_of(v) {
            Some((Alu::Fadd | Alu::Fmul, [a, b, _])) => {
                let n = wide_trunc_leaves(f, a, out, n);
                wide_trunc_leaves(f, b, out, n)
            }
            _ => n,
        },
    }
}

/// The rows of an fp32 lane of a cube direction ([`cube_wide_lane`]) on
/// the loads' words: its sums and products as they stand, a constant an
/// operand, `float(int(v))` its row of [`wide_truncs`]. Any other leaf (an
/// int uniform's float inside a sum) has no reference.
pub(super) fn wide_rows(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    lv: &Leaves,
    rows: &mut u128,
    truncs: &[Option<(u8, u8, Src)>; 4],
    v: Val,
) -> Result<Src, MaliError> {
    let word = |loc: u8, c: u8| -> Result<Src, MaliError> {
        let (k, l) = index(f, loc, c)?;
        lv.raw[k as usize][l as usize & 3].map(Src::ssa).ok_or(MaliError::Defect(Defect::IrIndex))
    };
    match (cube_scalar_lane(f, v), v) {
        (_, Val::Const(c)) => Ok(Src::of(Idx::Const(c))),
        (Some(ScalarLane::Input(loc, c)), _) => word(loc, c),
        (Some(ScalarLane::Trunc(loc, c)), _) => truncs
            .iter()
            .flatten()
            .find(|t| (t.0, t.1) == (loc, c))
            .map(|t| t.2)
            .ok_or(MaliError::Defect(Defect::IrIndex)),
        (Some(_), _) => Err(MaliError::TexCoord),
        (None, _) => match f.alu_of(v) {
            Some((op @ (Alu::Fadd | Alu::Fmul), [a, b, _])) => {
                let a = wide_rows(p, f, lv, rows, truncs, a)?;
                let b = wide_rows(p, f, lv, rows, truncs, b)?;
                Ok(Src::ssa(row(p, rows, Row { op, bits: 32, width: 1 }, &[a, b])?))
            }
            /* a negated varying lane: the load's word, negated in the row
             * that reads it ([`cube_wide_lane`]) */
            Some((Alu::Fneg, [a, ..])) if matches!(cube_scalar_lane(f, a), Some(ScalarLane::Input(..))) => {
                let a = wide_rows(p, f, lv, rows, truncs, a)?;
                Ok(Src { neg: !a.neg, ..a })
            }
            _ => Err(MaliError::TexCoord),
        },
    }
}
