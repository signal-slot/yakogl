// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The selection's words, loads and sources, and the 16-bit predicates of
//! the shader.

use super::*;

/// One word of a highp shader's colour, two fp32 lanes as fp16 halves
/// (the conversion `pan_nir_lower_fs_outputs` and `nir_lower_mediump_io`
/// leave at the store, each lane an `f2f16` that `nir_opt_vectorize`
/// pairs when both lanes are components of one value in one aligned pair,
/// `bi_vectorize_filter`'s width 2 on v10, bifrost_nir.c:154-160 and
/// nir_opt_vectorize.c:159-175).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Word {
    /// Two constant halves (NIR folds the conversion).
    Const(u32),
    /// Two lanes of one load in one aligned pair (lanes `2h` and `2h + 1`
    /// of a varying's load, or components `2h` and `2h + 1` of a uniform
    /// load, read from the FAU), converted together (`V2F32_TO_V2F16`,
    /// bifrost_compile.c:2771-2777).
    Pair(Val, Val),
    /// Word `h` of look-up `j`'s fp16 result.
    Tex(u8, u8),
    /// That word with its halves swapped (gm2_texswz_4's `.wzyx`).
    TexSwapped(u8, u8),
    /// Each lane converted alone (`FADD.f32` to a low half,
    /// `bi_f32_to_f16_to`, bifrost_compile.c:257-273), then `MKVEC.v2i16`
    /// of the two halves (`bi_make_vec_to`, :837-847), the second a lane
    /// or a constant half.
    Lanes(Val, Val),
}

/// The load a lane of a highp shader is a lane of, if it is one: (a
/// uniform load, its index, the lane), the index a varying's load's
/// ([`index`]) or the uniform node's, the lane the one the pairing goes
/// by (a varying's place in its compacted load, a uniform's component).
pub(super) fn load_lane(f: &Fs<'_>, v: Val) -> Result<Option<(bool, u16, u8)>, MaliError> {
    let Val::Lane(n, c) = v else { return Ok(None) };
    Ok(match f.nir.nodes[n as usize].kind {
        Kind::Input { loc, .. } if f.nir.nodes[n as usize].bits == 32 => {
            let (k, l) = index(f, loc, c)?;
            Some((false, u16::from(k), l))
        }
        Kind::Uniform { .. } => {
            let (low, at) = uniform_vector(f, n);
            Some((true, low, at + c))
        }
        _ => None,
    })
}

/// The load uniform node `n` is part of after `nir_opt_load_store_vectorize`
/// (bifrost_nir.c:298-310) and its first lane's place in it. Mesa's loads
/// are at their words of the stage's packed block (select.rs
/// [`UboLayout`], a highp shader's, [`Fs::ubo`]: an unused uniform takes
/// no word). The live loads of `n`'s block are walked in word order
/// (`vectorize_sorted_entries`, nir_opt_load_store_vectorize.c:1674-1711),
/// each run's low load taking the next while `mem_vectorize_cb`
/// (bifrost_nir.c:182-199) allows: no hole, at most four 32-bit lanes,
/// their bytes within the alignment of the low load's constant offset
/// (`calc_alignment`, :723-753: the largest power of two dividing it; 0
/// divides by all). So two scalar uniforms at words 0 and 1 are one vec2
/// load (algfold_negneg.expect.json, `uniform float u_x, u_q, u_a, u_b`
/// with `u_x` unused: `V2F32_TO_V2F16 r0, u2.w0, u2.w1`), at words 1 and
/// 2 two loads. A load outside the layout (a mediump shader's: no
/// [`Fs::ubo`]) stays alone.
pub(super) fn uniform_vector(f: &Fs<'_>, n: u16) -> (u16, u8) {
    let at = |id: usize| match f.nir.nodes[id].kind {
        Kind::Uniform { dword, comps } if f.nir.live[id] && f.nir.block[id] == f.nir.block[n as usize] => {
            f.ubo.word(dword).map(|w| (w, comps))
        }
        _ => None,
    };
    let Some((word, _)) = at(n as usize) else { return (n, 0) };
    /* the run: its low load, word and lanes so far */
    let mut run = (n, word, 0u16);
    let mut prev: Option<u16> = None;
    loop {
        let next = (0..f.nir.n)
            .filter_map(|id| at(id).map(|(w, c)| (id as u16, w, c)))
            .filter(|&(_, w, _)| prev.is_none_or(|p| w > p))
            .min_by_key(|&(_, w, _)| w);
        let Some((id, w, c)) = next else { return (n, 0) };
        let total = run.2 + u16::from(c);
        let align = if run.1 == 0 { u16::MAX } else { 1 << run.1.trailing_zeros() };
        if run.2 == 0 || w != run.1 + run.2 || total > 4 || total > align {
            run = (id, w, u16::from(c));
        } else {
            run.2 = total;
        }
        if w == word {
            return (run.0, (w - run.1) as u8);
        }
        prev = Some(w);
    }
}

/// `nir_opt_move` with `nir_move_load_input` (bifrost_nir.c:375-381,
/// nir_opt_move.c:46-118) over [`select_highp`]'s events, for the loads
/// read in their own block: walked backwards, each load moves to just
/// before its first user there; a load already right before it stays and
/// keeps its own index, so a later one that shares the user goes after it
/// (the [`super::super::nir`] `opt_move` of the vertex stage). So the loads of an
/// `ffma(a, b, c)` whose `c` stood right before it come `c, a, b`
/// (measured: varyorder_rev.expect.json, `v_b`, `v_uv`, `v_a` for `v_a *
/// vec4(v_uv, 1.0, 1.0) + v_b`). A phi is no user (:93-94); a load no
/// instruction of its block reads is the tail's (`TAIL_LOAD`).
/// Slot `slot` of the compacted layout holds a lane of a matrix varying
/// ([`Fs::mat_col`]: a varying declared once per column).
pub(super) fn matrix_slot(f: &Fs<'_>, slot: u8) -> bool {
    (0..MAX_VARYINGS.min(31)).any(|l| {
        (f.mat_col >> l & 1 != 0 || f.mat_col >> (l + 1) & 1 != 0)
            && f.lane_of[l].iter().flatten().any(|&(s, _)| s == slot)
    })
}

pub(super) fn move_loads(f: &Fs<'_>, events: &mut [(u8, u32, u8, u16)], scratch: &Arena<'_>) -> Result<(), MaliError> {
    /* [`select_highp`]'s event kinds */
    const LOAD: u8 = 1;
    const TEX: u8 = 2;
    const NODE: u8 = 4;
    const COND: u8 = 5;
    let n = events.len();
    let index = scratch.alloc_filled(n, 0u32).map_err(|_| MaliError::OutOfScratch)?;
    let reads = |e: (u8, u32, u8, u16), k: u16| -> Result<bool, MaliError> {
        match e.2 {
            TEX => {
                /* its varying's load, or a load lane its computed
                 * coordinate is ([`TexCoord::Computed`]) */
                let Some(t) = f.look_ups().get(e.3 as usize) else { return Ok(false) };
                let src = f.nir.nodes[t.node as usize].src;
                for v in &src[..2] {
                    if load_lane(f, *v)?.is_some_and(|(u, j, _)| !u && j == k) {
                        return Ok(true);
                    }
                }
                Ok(t.load.map(u16::from) == Some(k))
            }
            NODE | COND => {
                let id = f.nir.order[e.3 as usize];
                let nd = f.nir.nodes[id as usize];
                /* a look-up among the nodes ([`multi16`]) at its varying */
                if nd.kind == Kind::Tex && multi16(f) {
                    let t = f.look_up_of(id).map(|j| f.look_ups[j]);
                    return Ok(t.is_some_and(|t| t.load.map(u16::from) == Some(k)));
                }
                let Kind::Alu(op) = nd.kind else { return Ok(false) };
                /* a two-lane `f2f16` reads both sources, as [`select_highp`]
                 * selects it (`V2F32_TO_V2F16`): its second load moves
                 * before it too (deqp_irindex_load_mat3) */
                let arity = if op == Alu::F2f16 && nd.width == 2 { 2 } else { op.arity() };
                for v in &nd.src[..arity] {
                    if load_lane(f, *v)?.is_some_and(|(u, j, _)| !u && j == k) {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    };
    let mut next = 1u32;
    let mut pos = n;
    while pos > 0 {
        pos -= 1;
        index[pos] = next;
        next += 1;
        let e = events[pos];
        if e.2 != LOAD {
            continue;
        }
        /* the first user: the earliest one after it in its block (the
         * indices fall along the events, so it has the largest) */
        let mut first = None;
        for (q, &u) in events.iter().enumerate().skip(pos + 1) {
            if u.0 != e.0 {
                break;
            }
            if reads(u, e.3)? {
                first = Some(q);
                break;
            }
        }
        let Some(mut at) = first else { continue };
        let fi = index[at];
        while at > pos + 1 && index[at - 1] == fi {
            at -= 1;
        }
        if at == pos + 1 {
            continue;
        }
        /* out of `pos`, in before `at` */
        events[pos..at].rotate_left(1);
        index[pos..at].rotate_left(1);
        index[at - 1] = fi;
    }
    Ok(())
}

/// The half a constant folded into the colour is: `f2f16` of the fp32
/// value as NIR folds it, `_mesa_float_to_half` (select.rs [`f16_mesa`]:
/// to nearest, a tie to even, a zero of the value's sign under fp16's
/// least subnormal, an infinity past its greatest value). A `const highp`
/// tree GLSL folds at fp32 meets the mediump colour so
/// (deqp_colour_rtne_mul_mat4_fs, the FAU words `3a523f48 3c00211f`), and
/// so does a constant the link moves out of the vertex shader
/// (deqp_colour_rtne_sub_mat3_vs, its red -2^-25 the half 0x8000).
pub(super) fn const_half(bits: u32) -> Result<u16, MaliError> {
    super::super::select::f16_mesa(bits).ok_or(MaliError::Fp16Inexact)
}

/// The word of two constant lanes, the first the low half
/// ([`const_half`]).
pub(super) fn const_word(x: u32, y: u32) -> Result<u32, MaliError> {
    Ok(u32::from(const_half(x)?) | u32::from(const_half(y)?) << 16)
}

/// The colour word of lanes `a` and `b` (a pair of the colour).
pub(super) fn word_of(f: &Fs<'_>, a: Val, b: Val) -> Result<Word, MaliError> {
    let half = const_half;
    /* the fp16 look-up's words are the colour's; an fp32 texel is a lane
     * like any other ([`Fs::look_up`]) */
    let f16 = |v: Val| f.texel(v).is_some_and(|(j, _)| f.tex_f16(j));
    if f16(a) || f16(b) {
        return match (f.texel(a), f.texel(b)) {
            (Some((t, i)), Some((u, j))) if t == u && i % 2 == 0 && j == i + 1 => Ok(Word::Tex(t as u8, i / 2)),
            (Some((t, i)), Some((u, j))) if t == u && j % 2 == 0 && i == j + 1 && f16(a) => {
                Ok(Word::TexSwapped(t as u8, j / 2))
            }
            /* the texels of two 2D array look-ups: their halves made one
             * word (case 42's `vec4(t.rgb, f.a)`, `MKVEC.v2i16 r3^.h0,
             * r1.h0`) */
            (Some((t, _)), Some((u, _))) if f.look_ups[t].array && f.look_ups[u].array => Ok(Word::Lanes(a, b)),
            _ => Err(MaliError::TexLanes),
        };
    }
    Ok(match (a, b) {
        (Val::Const(x), Val::Const(y)) => Word::Const(const_word(x, y)?),
        /* a mediump colour of masks ([`mask_colour`]): a constant, then a
         * select's half, `MKVEC.v2i16 u2.w1.h0, r0^.h0` with the constant
         * a FAU word (intbig_case72.expect.json, red the folded loop) */
        (Val::Const(_), _) if !f.prec.highp => Word::Lanes(a, b),
        (Val::Const(_), _) => return Err(MaliError::ColourPair),
        /* a lane and 0.0: `MKVEC.v2i16 x, #0`, which bi_lower_mkvec_swz makes
         * `U16_TO_U32 x` (opt.rs; every s4_* reference draws it) */
        (_, Val::Const(y)) if half(y)? == 0 => Word::Lanes(a, b),
        /* one conversion of a lane twice: its half in both lanes of the
         * word, `MKVEC.v2i16 x.h0, x.h0` (varyconst_185_kindcost_fmul:
         * `IADD.v2u16 r1, r0.h00, 0x0`, opt.rs `lower_mkvec_swz`) */
        _ if a == b => Word::Lanes(a, b),
        _ => match (load_lane(f, a)?, load_lane(f, b)?) {
            (Some((u, k, x)), Some((u1, k1, y))) if u == u1 && k == k1 => {
                if x % 2 == 0 && y == x + 1 {
                    Word::Pair(a, b)
                } else if x / 2 == y / 2 && !u {
                    /* one aligned pair of a varying's load the other way
                     * round: vectorised too, the sources in the colour's
                     * order (gm2_fclane_1's `vec4(vd.g, vd.r, ..)`:
                     * `V2F32_TO_V2F16.discard r0, r1^, r0^`) */
                    Word::Pair(a, b)
                } else if x / 2 == y / 2 {
                    /* a uniform's pair the other way round: not drawn by a
                     * reference */
                    return Err(MaliError::ColourForm);
                } else {
                    Word::Lanes(a, b)
                }
            }
            _ => Word::Lanes(a, b),
        },
    })
}

/// The fp32 source of lane `v` of a highp shader: a constant, a load's
/// lane, a uniform's word of the FAU (`bi_opt_push_ubo`'s move, which
/// copy propagation folds into the reader), an operation's result.
pub(super) fn src32(f: &Fs<'_>, lv: &Leaves, val: &[Option<Src>], v: Val) -> Result<Src, MaliError> {
    let defect = MaliError::Defect(Defect::IrIndex);
    match v {
        Val::Const(c) => Ok(Src::of(Idx::Const(c))),
        Val::Lane(n, c) => match f.nir.nodes[n as usize].kind {
            Kind::Input { loc, .. } => {
                let (k, l) = index(f, loc, c)?;
                lv.raw[k as usize][l as usize & 3].map(Src::ssa).ok_or(defect)
            }
            /* a 16-bit value's half: the low one of a scalar (a narrowing's
             * `FADD.f32 rN.h0`, a compare's mask), lane `c`'s of a vector of
             * two ([`Fs::alu16`]); a vector's user that reads it whole sets
             * `.h01` ([`select_highp`]) */
            Kind::Alu(_) if f.nir.nodes[n as usize].bits == 16 => {
                let s = val.get(n as usize).copied().flatten().ok_or(defect)?;
                Ok(s.swz(if f.nir.nodes[n as usize].width == 2 && c == 1 { Swz::H11 } else { Swz::H00 }))
            }
            /* a phi of fp16 values holds its value in the low half (a
             * texel's copy, a sum; [`kept16`]) */
            Kind::Phi if f.nir.nodes[n as usize].bits == 16 => {
                let h = if f.nir.nodes[n as usize].width == 2 && c == 1 { Swz::H11 } else { Swz::H00 };
                Ok(val.get(n as usize).copied().flatten().ok_or(defect)?.swz(h))
            }
            Kind::Alu(_) | Kind::Phi => val.get(n as usize).copied().flatten().ok_or(defect),
            /* a vec4 array read's loaded lane, a float array read's loaded
             * word (`select_highp`'s `UBO`) */
            Kind::UniformIdx { comps: 4, .. } if f.nir.nodes[n as usize].bits == 32 => {
                let k = f.ubo_idx[..f.nubo].iter().position(|&u| u == n).ok_or(defect)?;
                lv.ubo_lanes[k][c as usize & 3].map(Src::ssa).ok_or(defect)
            }
            Kind::UniformIdx { .. } if f.nir.nodes[n as usize].bits == 32 => {
                val.get(n as usize).copied().flatten().ok_or(defect)
            }
            /* an fp16 uniform's half (a mediump shader's colour of masks,
             * [`mask_colour`]: case 72's `F16_TO_S32.rtz r0, u2.w0.h0`), as
             * the pair path reads it ([`Leaf::Uniform`]) */
            Kind::Uniform { dword, .. } if f.nir.nodes[n as usize].bits == 16 => {
                let (w, half, base) = lv.ubo.half(dword).ok_or(MaliError::FsUniform)?;
                /* a pair of lanes ([`vectorise_int_sources`]) is one word */
                if f.nir.nodes[n as usize].width == 2 && half != 0 {
                    return Err(MaliError::FsUniform);
                }
                let swz = if half == 0 { Swz::H00 } else { Swz::H11 };
                Ok(Src::of(Idx::Ubo { base, comp: (w - base) as u8 }).swz(swz))
            }
            Kind::Uniform { dword, .. } => {
                let base = lv.ubo.word(dword).ok_or(defect)?;
                Ok(Src::of(Idx::Ubo { base, comp: c }))
            }
            /* a preloaded word ([`Kind::Preload`]), its `MOV.i32` made by
             * select.rs `preloads` */
            Kind::Preload { reg } => Ok(Src::of(Idx::Reg(reg))),
            /* the preloaded position's half (`bi_preload`, select.rs
             * `preloads`): x low, y high */
            Kind::PixelCoord => {
                Ok(Src::of(Idx::Reg(super::super::ra::POSITION_XY)).swz(if c == 0 { Swz::H00 } else { Swz::H11 }))
            }
            /* a texel of the fp32 look-up: its own word ([`tex`]) */
            Kind::Tex if f.nir.nodes[n as usize].bits == 32 => {
                let j = f.look_up_of(n).ok_or(defect)?;
                lv.tex.get(j).and_then(|w| w[c as usize & 3]).map(Src::ssa).ok_or(defect)
            }
            /* an fp16 texel: its half of the register the write mask packs
             * it in ([`tex_mask`]; a 2D array look-up's, case 42, and a
             * look-up's under an `if` Mesa keeps, cflow_148_texbranch) */
            Kind::Tex if f.look_up_of(n).is_some_and(|j| f.tex_f16(j)) => {
                let j = f.look_up_of(n).ok_or(defect)?;
                let mask = tex_mask(&f.look_ups[j], true);
                let at = (mask & ((1u8 << c) - 1)).count_ones() as usize;
                let w = lv.tex.get(j).and_then(|w| w[(at / 2) & 3]).ok_or(defect)?;
                Ok(Src::ssa(w).swz(if at.is_multiple_of(2) { Swz::H00 } else { Swz::H11 }))
            }
            /* a descriptor word ([`tex_desc`]): the first eight bytes'
             * two, by the size query's place; a 16-bit field's own value */
            Kind::TexDesc { byte: 0, .. } => {
                let k = f.size_of(n).ok_or(defect)?;
                lv.desc.get(k).and_then(|d| d[c as usize & 1]).map(Src::ssa).ok_or(defect)
            }
            Kind::TexDesc { .. } => val.get(n as usize).copied().flatten().ok_or(defect),
            _ => Err(MaliError::MixedPrecision),
        },
        /* the halves of a pair's source ([`vectorize16`]): an fp16 value's
         * word, or a uniform's word of the fp16 block */
        Val::Pair(n, swz) => match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Uniform { dword, .. }, bits: 16, .. } => {
                let (w, _, base) = lv.ubo.half(dword).ok_or(MaliError::FsUniform)?;
                Ok(Src::of(Idx::Ubo { base, comp: (w - base) as u8 }).swz(swz))
            }
            NirNode { kind: Kind::Alu(_), bits: 16, .. } => {
                val.get(n as usize).copied().flatten().map(|s| s.swz(swz)).ok_or(defect)
            }
            /* a 16-bit `vec2` phi a kept loop carries, read whole by a
             * paired select (deqp_loops_undef_vec2_direct_fs's `MUX.v2i16
             * r1, r1^, r0.h00, r3^`) */
            NirNode { kind: Kind::Phi, bits: 16, width: 2, .. } => {
                val.get(n as usize).copied().flatten().map(|s| s.swz(swz)).ok_or(defect)
            }
            /* a paired select's 32-bit integer mask, its low half in both
             * lanes ([`lane_key`]: `MUX.v2i16 .., r9.h00`) */
            NirNode { kind: Kind::Alu(Alu::Icmp(_)), bits: 32, width: 1, .. } if read16(f) => {
                val.get(n as usize).copied().flatten().map(|s| s.swz(swz)).ok_or(defect)
            }
            _ => Err(defect),
        },
        _ => Err(defect),
    }
}

/// The mediump shader `f` computes its colour from 32-bit integer masks and
/// constants alone (facing.frag: selects on gl_FrontFacing): no fp16 value,
/// no load. NIR then holds what a highp shader's holds, the selects of
/// constants narrowed at the store (`f2f16(bcsel(c, a, b))` folded to a
/// 16-bit select, nir_opt_constant_folding.c), so the program is
/// [`select_highp`]'s (builtin_49.expect.json).
///
/// The masks may also be integer compares of uniforms (case 72: `int(u_in.x)
/// == 2`, `F16_TO_S32` of the uniform's fp16 half) or a bool uniform's word
/// itself (case 112): uniform words read by the selects, no load either,
/// the colour still constants and selects of constants
/// (tools/mali/testdata/intbig_case72.expect.json and intbig_case112.expect.json).
///
/// The integers may also be `F16_TO_S32` of fp16 products of varying lanes
/// (int_compare's `int(3.0 * v_color.r)` and `.g`), when those pair
/// ([`int_source_pairs`]).
///
/// Or the colour is fp32 values of integers narrowed at the store (case
/// 79: `float(q.x) / 4.0`, the quotients of `nir_lower_idiv`'s sequence,
/// [`Fs::idiv`]), the integers `F16_TO_S32` of fp16 uniform lanes (`u_d.xy
/// * 10.0` and `abs(u_d.zw)` in pairs, `abs` of one such lane alone).
pub fn mask_colour(f: &Fs<'_>) -> bool {
    let int = |op: Alu| matches!(op, Alu::Icmp(_) | Alu::B2f | Alu::Bcsel | Alu::F2i32 | Alu::F2i | Alu::Inot);
    let nodes = &f.nir.nodes[..f.nir.n];
    let fp32 = |v: &Val| f.fp32_lane(*v);
    let lane = |v: &Val| match *v {
        Val::Const(_) => true,
        Val::Lane(n, _) => matches!(nodes[n as usize], NirNode { kind: Kind::Alu(op), bits: 32, .. } if int(op)),
        _ => false,
    };
    let pairs = int_source_pairs(f);
    let paired = |id: usize| {
        pairs.iter().flatten().flatten().any(|&(a, b)| a as usize == id || b as usize == id) || lone_abs(f, id)
    };
    /* the integer arithmetic of a division, and its fp32 results */
    let arith = |op: Alu| {
        op.is_int() || matches!(op, Alu::I2f | Alu::U2f | Alu::Frcp | Alu::Fmul | Alu::Fadd | Alu::Ftrunc | Alu::F2f32)
    };
    let divides = f.colour.is_some_and(|c| c.iter().any(fp32));
    let masks = masks16(f);
    /* and an fp16 uniform lane's product by a constant beside them
     * ([`super::instr_alu::uniform_const16`]) */
    let lane16 = |v: &Val| divides && super::instr_alu::uniform_const16(f, *v);
    f.colour.is_some_and(|c| {
        c.iter().all(|v| lane(v) || fp32(v) || lane16(v)) && !c.iter().all(|v| matches!(v, Val::Const(_)))
    }) && pairs.is_some()
        && nodes.iter().enumerate().all(|(id, nd)| match nd.kind {
            Kind::Preload { .. } | Kind::Uniform { .. } => true,
            Kind::Input { loc, .. } => (loc as usize) < MAX_VARYINGS && nd.bits == 32,
            Kind::Alu(Alu::Fcmp(_) | Alu::Ior | Alu::Iand) if nd.bits == 16 && masks => true,
            /* a look-up those fp32 values read, at fp32 ([`Fs::tex32`]):
             * lower_precision lowers no operation reading an integer's
             * float, so the texture's result is read at 32 bits
             * (deqp_sweep226_negapi_uni: `TEX_SINGLE .. .32.2d`, then
             * `FADD.f32 r0, r0^, r4^`) */
            Kind::Tex => divides && nd.bits == 32,
            Kind::Alu(op) => {
                (nd.bits == 32 && (int(op) || (divides && arith(op))))
                    || paired(id)
                    || (divides && super::instr_alu::uniform_const16(f, Val::Lane(id as u16, 0)))
            }
            _ => false,
        })
}

/// The compile's run of `nir_move_comparisons` past a 16-bit `iand` of a
/// 16-bit compare `a` and a 32-bit one `b` ([`Fs::and16`], BOOL_AND):
/// `pan_nir_lower_bool_to_bitsize` has put `i2i16(b)` right before the
/// `iand` by then, so `b`'s first user is that conversion and `b` stays
/// where the link's run put it, before `a` ([`nir::move_compares`]: the
/// link's run swaps the two, the compile's would swap them back). The two
/// runs above model no conversion: their `a, b, iand` is made `b, a,
/// iand` (gm2_nbshrf_1: `FCMP_OR.f32.lt.m1` before `FCMP_OR.v2f16.lt.m1`,
/// then the `LSHIFT_AND.v2i16`). A 32-bit compare of two ints in that
/// place ([`Fs::mask_op`]) is the same (deqp_intval5_mask1632's `(v.x >
/// 0.0) && (i < 1)`: `ICMP_OR.s32.lt.m1`, then `FCMP_OR.v2f16.lt.m1`).
pub(super) fn resized_and_order(f: &mut Fs<'_>) {
    for k in 2..f.nir.len {
        let n = f.nir.order[k] as usize;
        /* the `inot` of a `bvec == bvec(false)` a mixed product pairs
         * ([`Fs::mix_and`]) stands right before its `iand`, a compare the
         * pass moved to that `iand` before it (constructed
         * `multiple_basic_array` of initial values: `ICMP_OR.u32.eq.m1 r1,
         * r1^, 0x0, 0x0`, `LSHIFT_OR.i32 r3, 0x0, 0x0.b00, r3^.not`, then
         * `LSHIFT_AND.i32`) */
        if let NirNode { kind: Kind::Alu(Alu::Iand), bits: 32, src: [Val::Lane(a, _), Val::Lane(b, _), _], .. } =
            f.nir.nodes[n]
        {
            let not = matches!(f.nir.nodes[a as usize], NirNode { kind: Kind::Alu(Alu::Inot), src: [Val::Lane(m, _), ..], .. }
                if f.nir.nodes[m as usize].kind == Kind::Alu(Alu::Ior));
            let cmp = matches!(f.nir.nodes[b as usize].kind, Kind::Alu(Alu::Icmp(_)));
            if f.nmix_chain > 0 && not && cmp && f.nir.order[k - 2] == a && f.nir.order[k - 1] == b {
                f.nir.order.swap(k - 2, k - 1);
            }
        }
        let NirNode { kind: Kind::Alu(Alu::Iand), bits: 16, src: [Val::Lane(a, _), Val::Lane(b, _), _], .. } =
            f.nir.nodes[n]
        else {
            continue;
        };
        let cmp = |x: u16, bits: u8| matches!(f.nir.nodes[x as usize], NirNode { kind: Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_)), bits: w, .. } if w == bits);
        if cmp(a, 16) && cmp(b, 32) && f.nir.order[k - 2] == a && f.nir.order[k - 1] == b {
            f.nir.order.swap(k - 2, k - 1);
        }
    }
}

/// A colour of booleans ([`bool_colour`]): the `inot` of a bool uniform's
/// word (a `bool == false` of dEQP's uniform check) stands right before
/// the one `iand` that reads it. The walk made it at the compare and
/// [`Fs::bool_product`] reused it, but Mesa's rules make it anew where
/// they pair it, so the pressure scheduler meets each pair's leaves
/// together and keeps the order (deqp_fsunif5_struct_in_array_fs:
/// `LSHIFT_OR.i32 r2, 0x0, 0x0.b00, u5.w0.not`, then `LSHIFT_AND.i32 r1,
/// r1^, 0x0.b00, r2^` after the bvec4's four words).
pub(super) fn word_not_order(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let len = f.nir.len;
    /* an `iand` of two `inot`s is Mesa's `inot(ior(a, b))` (De Morgan,
     * nir_opt_algebraic.py:1783): every member compared with `false`
     * (deqp_fsunif5_array_in_struct_initial, one `ior` chain of the words
     * and a select with its sides swapped), not built here. Only where
     * the bool member words apart were the refusal before (the programs
     * that compiled with the `iand`s of `inot`s still do) */
    let inot = |v: Val| matches!(v, Val::Lane(x, _) if matches!(f.nir.nodes[x as usize].kind, Kind::Alu(Alu::Inot)));
    if f.bool_words_apart
        && f.nir.order[..len].iter().any(|&id| {
        matches!(f.nir.nodes[id as usize], NirNode { kind: Kind::Alu(Alu::Iand), bits: 32, src: [a, b, _], .. } if inot(a) && inot(b))
    }) {
        return Err(MaliError::FsUniform);
    }
    let mut k = 0;
    while k < len {
        let n = f.nir.order[k];
        let NirNode { kind: Kind::Alu(Alu::Inot), bits: 32, src: [Val::Lane(w, _), ..], .. } = f.nir.nodes[n as usize]
        else {
            k += 1;
            continue;
        };
        if !matches!(f.nir.nodes[w as usize].kind, Kind::Uniform { .. }) {
            k += 1;
            continue;
        }
        let reads = |id: u16| f.nir.nodes[id as usize].src.iter().any(|v| matches!(*v, Val::Lane(x, _) if x == n));
        let mut readers = f.nir.order[k + 1..len].iter().filter(|&&id| reads(id));
        let (Some(&r), None) = (readers.next(), readers.next()) else {
            k += 1;
            continue;
        };
        if !matches!(f.nir.nodes[r as usize], NirNode { kind: Kind::Alu(Alu::Iand), bits: 32, .. }) {
            k += 1;
            continue;
        }
        let Some(at) = f.nir.order[..len].iter().position(|&x| x == r) else { break };
        f.origin[n as usize] = f.origin[r as usize];
        /* (two such `inot`s of one `iand` stand together before it) */
        let between = |id: u16| {
            matches!(f.nir.nodes[id as usize], NirNode { kind: Kind::Alu(Alu::Inot), src: [Val::Lane(w, _), ..], .. }
                if matches!(f.nir.nodes[w as usize].kind, Kind::Uniform { .. }))
                && f.nir.nodes[r as usize].src.iter().any(|v| matches!(*v, Val::Lane(x, _) if x == id))
        };
        if at > k + 1 && !f.nir.order[k + 1..at].iter().all(|&id| between(id)) {
            f.nir.order.copy_within(k + 1..at, k);
            f.nir.order[at - 1] = n;
        } else {
            k += 1;
        }
    }
    Ok(())
}

/// The mediump shader `f` reduces fp16 compares' masks with `any` or `all`
/// ([`Fs::mask_op`]): 16-bit `ior` / `iand` nodes, which [`select_highp`]
/// selects as `LSHIFT_OR.v2i16` / `LSHIFT_AND.v2i16` after the compares
/// pair (intbool_76_boolany).
pub fn masks16(f: &Fs<'_>) -> bool {
    !f.prec.highp
        && f.nir.nodes[..f.nir.n]
            .iter()
            .any(|nd| matches!(nd, NirNode { kind: Kind::Alu(Alu::Ior | Alu::Iand), bits: 16, .. }))
}

/// The mediump shader `f` makes a 2D array look-up ([`TexLookup::array`]):
/// its coordinates are fp32 and integer values of fp16 ones (case 42's
/// `F16_TO_F32` of `uv`, `F32_TO_S32` of `uv.x * float(sz.x)`), NIR's at
/// 32 bits as a highp shader's, so the program is [`select_highp`]'s, the
/// fp16 values read by those conversions in pairs ([`int_source_pairs`]),
/// the colour the look-ups' fp16 texels.
pub fn array_look_ups(f: &Fs<'_>) -> bool {
    !f.prec.highp && f.live_look_ups().any(|(_, t)| t.array)
}

/// The mediump shader `f` unrolled a loop by the local array it reads
/// under a run-time bound ([`read_trips`]): its passes' guards are regions
/// of the graph that [`select_highp`] flattens, its fp16 lanes then paired
/// ([`vectorize16`]), its varying lanes converted first
/// ([`convert_inputs16`]).
pub fn read16(f: &Fs<'_>) -> bool {
    !f.prec.highp && f.read16
}

/// The mediump shader `f` unrolled a loop whose test and run-time `break`
/// are one terminator (`complex_unroll_single_terminator`, [`walk_guard`],
/// [`merged_bound`]): the guards are regions of the graph, which
/// [`select_highp`] flattens as it does a highp shader's
/// (cflow_71_deadloop), its fp16 lanes then paired ([`vectorize16`]).
pub fn guarded16(f: &Fs<'_>) -> bool {
    !f.prec.highp && f.nir.ifs[..f.nir.nifs].iter().any(|r| r.single)
}

/// The mediump ES 3.00 shader `f` reads the highp gl_FragCoord ([`Fs::fc32`]):
/// its island of fp32 operations, their narrowings and the fp16 vectors on
/// those are a highp shader's graph with fp16 islands the other way round,
/// so the program is [`select_highp`]'s (case 218 shadowcmp,
/// fsarith_218_shadowcmp.expect.json; docs/notes/mali-fragcoord-fp16-ops.md).
pub fn frag32(f: &Fs<'_>) -> bool {
    !f.prec.highp && (f.prec.frag_coord_highp || f.fc_copy) && f.frag_xy.is_some()
}

/// In a kept loop's body `nodes` whose head test is node `k`: the index
/// of an `if (c) break;` (no else) that follows it with nothing but
/// instructions that store no local between them.
/// Or, with `true`, the index of `if (c0) { step; continue; } else {
/// ...; if (c3) break; }` (the else side's instructions, then that `if`).
pub(super) fn merged_break(m: &Module<'_>, nodes: &[Node], k: usize) -> Option<(usize, bool)> {
    let pure = |id: ir::InstrId| {
        !matches!(m.instr(id), Some(ir::Op::StoreLocal { .. } | ir::Op::StoreOutput { .. } | ir::Op::Discard))
    };
    for (j, n) in nodes.iter().enumerate().skip(k + 1) {
        match *n {
            Node::Instr(id) => {
                if !pure(id) {
                    return None;
                }
            }
            Node::If { then_, else_, .. } => {
                /* a `return` the same as the rest after the loop
                 * ([`loop_return::is_return_break`]) */
                if super::loop_return::is_return_break(m, nodes, j) {
                    return Some((j, false));
                }
                if else_.len == 0 && m.nodes_of(then_) == [Node::Break] {
                    return Some((j, false));
                }
                let e = m.nodes_of(else_);
                let brk = matches!(e.last(), Some(&Node::If { then_: t, else_: x, .. })
                    if x.len == 0 && m.nodes_of(t) == [Node::Break]);
                let instrs =
                    !e.is_empty() && e[..e.len() - 1].iter().all(|n| matches!(*n, Node::Instr(id) if pure(id)));
                let cont = m.nodes_of(then_).last() == Some(&Node::Continue);
                return (brk && instrs && cont).then_some((j, true));
            }
            _ => return None,
        }
    }
    None
}

/// Move the nodes made in `made` that stand before node `to` in
/// the order to just after it, standing where it does.
pub(super) fn sink_after(f: &mut Fs<'_>, made: core::ops::Range<usize>, to: u16) -> Result<(), MaliError> {
    let len = f.nir.len;
    let Some(pt) = f.nir.order[..len].iter().position(|&x| x == to) else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    let mut moved = [0u16; 8];
    let mut nm = 0;
    let mut w = 0;
    for r in 0..len {
        let x = f.nir.order[r];
        if r < pt
            && made.contains(&(x as usize))
            && x != to
            && nm < moved.len()
            && f.nir.nodes[x as usize].kind != Kind::Phi
        {
            moved[nm] = x;
            nm += 1;
            continue;
        }
        f.nir.order[w] = x;
        w += 1;
        if x == to {
            for &y in &moved[..nm] {
                f.nir.order[w] = y;
                w += 1;
            }
        }
    }
    let at = f.origin[to as usize];
    for &y in &moved[..nm] {
        f.origin[y as usize] = at;
    }
    Ok(())
}
