// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The two-lane nodes ([`Pairs`]) and their leaves.

use super::*;

/// A two-lane leaf of the colour (the `P` forms): a converted pair of
/// load `k` from lane `h` (`swz` H01, or H10 swapped), one converted lane
/// in both halves, a converted lane and a constant half (`vec2`), a
/// constant pair, or word `w` of the fp16 uniform block.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Leaf {
    Half {
        k: u8,
        h: u8,
        swz: Swz,
    },
    Splat {
        k: u8,
        c: u8,
    },
    Mk {
        k: u8,
        c: u8,
        half: u16,
        /// The constant is the low half: `MKVEC.v2i16 <half>.h0, x.h0`
        /// (deqp_colourpair_ck_lane_highpcolour's `MKVEC.v2i16 r1, 0x0.h0,
        /// r0.h0`).
        first: bool,
    },
    /// Lane `c` of load `k` and lane `d` of load `e`, not one aligned pair,
    /// each converted alone, as a word: `MKVEC.v2i16 x.h0, y.h0`
    /// (varyconst_78_matvary.expect.json: `FADD.f32 r0.h0, r0^, 0x0.neg`,
    /// `FADD.f32 r1.h0, r3^, 0x0.neg`, then `MKVEC.v2i16 r0, r0^.h0,
    /// r1^.h0` of a `.v4` load's lanes 0 and 3).
    Lanes {
        k: u8,
        c: u8,
        e: u8,
        d: u8,
    },
    Const(u32),
    /// Word `base + comp` of the fp16 uniform block (`base` the first word
    /// of the uniform's load, which the FAU push counts from), its two
    /// halves (`H01`) or one of them in both lanes (`H00`, `H11`: a float
    /// uniform, vtl_fs's `u2.w0.h00`).
    Uniform {
        base: u16,
        comp: u8,
        swz: Swz,
    },
    /// Word `h` of look-up `j`'s fp16 result ([`Fs::look_ups`]): texels
    /// `2h` and `2h + 1`.
    Tex(u8, u8),
    /// That word with its halves swapped (texels `2h + 1`, `2h`), an
    /// output word only: `MOV.i32` of the word `.h10`, which opt.rs makes
    /// `IADD.v2u16 r0, r0^.h10, 0x0` (gm2_texswz_3's `.yx`).
    TexSwapped(u8, u8),
    /// Word `h` of the uniform array element read at a run-time index
    /// (`LD_PKA.i64`'s two words, uniidx_i).
    Ubo(u8),
    /// Component `c` of that element alone, its half of word `c / 2` in
    /// both lanes (a one-lane operation's source, [`coord_lane`]).
    UboLane(u8),
    /// Read `k` of a float array at a run-time index ([`Fs::ubo_idx`]):
    /// `LD_PKA.i16`'s half, one lane ([`Pairs::scalar`]).
    UboHalf(u8),
    /// Word `h` of read `k` of a vec2, vec3 or vec4 array read more than once
    /// ([`Fs::ubo_word`]): the loaded register, a lane pair (or a vec3's z
    /// alone, [`Pairs::scalar`]).
    UboWord(u8, u8),
    /// One 16-bit lane and 0.0 as a word: `MKVEC.v2i16 x, #0`, which
    /// bi_lower_mkvec_swz makes `U16_TO_U32 x` (case108_uniidx's red and
    /// green): node `x` a lane alone ([`Pairs::scalar`]).
    Zext(PairId),
    /// Node `x`, a lane alone ([`lane_tree`]), and a constant half other
    /// than 0.0 as a word: `MKVEC.v2i16 x.h0, <half>.h0` (texmore_2's
    /// `MKVEC.v2i16 r1, r1^.h0, u3.w0.h0`, the 1.0 of the alpha).
    Lane {
        x: PairId,
        half: u16,
        /// The constant is the low half: `MKVEC.v2i16 <half>.h0, x`
        /// (deqp_colourpair_rnd_fs_uniform_tz_ck's `MKVEC.v2i16 r1,
        /// u3.w1.h0, r1^.h0` of `vec2(1.0, a)`, `a` a uniform).
        first: bool,
    },
    /// Texel `c` of look-up `j`'s fp16 result alone: its half of word
    /// `c / 2` in both lanes (a one-lane operation's source, `%35^.h00` in
    /// texmore_2.stderr).
    TexLane(u8, u8),
    /// gl_FragCoord's x and y narrowed to fp16, in order, as one word
    /// (`MKVEC.v2i16 x.h0, y.h0`; [`Fs::frag_coord16`], [`frag16`]).
    Frag,
    /// Lane `c` (0 x, 1 y) of the narrowed position alone, its own
    /// register (`FADD.f32 r3.h0, r3^, 0x0.neg`; [`frag16_lanes`]): a
    /// derivative's operand, or the scaled operand's (fsarith_138_deriv).
    FragLane(u8),
    /// Nodes `x` and `y`, each a lane alone, as a word: `MKVEC.v2i16
    /// x.h0, y.h0` (cflow_74_ifoutput's `MKVEC.v2i16 r0, r1^.h0, r0^.h0`
    /// of the red and green selects of constants).
    Pack {
        x: PairId,
        y: PairId,
    },
    /// Lanes `2h` and `2h + 1` of load `k` as the load's fp32 words, not
    /// converted: the operand of a two-lane `exp2` ([`exp2_rows`], whose
    /// two results one `V2F32_TO_V2F16` narrows; gm2_fsmisc_5).
    Raw {
        k: u8,
        h: u8,
    },
    /// Lane `c` of load `k` as the load's fp32 word, not converted: the
    /// operand of `sin`, `cos` or `log2` of a varying's lane
    /// ([`transc_rows`] without its widening; deqp_arith_op_angle_sin_fs
    /// _mediump).
    RawLane {
        k: u8,
        c: u8,
    },
    /// Lanes `c` and `d` of load `k` as the load's fp32 words, not
    /// converted: the operand of a `sin`, `cos` or `log2` of two lanes of a
    /// vector that [`vector_mates`] paired, each lane's expansion in turn
    /// and the two results narrowed together (deqp_arithres_fsvec_cos_vec3's
    /// `cos(v_in0.zxy)`: the kernels of `v_in0.x` and `v_in0.y`, then
    /// `V2F32_TO_V2F16 r0, r0^, r1^`).
    RawPair {
        k: u8,
        c: u8,
        d: u8,
    },
    /// Lane `c` of load `k` as the load's fp32 word, not converted: an
    /// operand of the fp32 compare of two varyings' lanes whose `b2f16`
    /// a colour lane takes ([`lane_tree`]; deqp_fsint_step_float_lowp's
    /// `FCMP_OR.f32.ge.m1 r0, r4^, r2^, 0x0`, then `MUX.v2i16 r0, 0x0,
    /// 0x3C000000.h11, r0^.h00`).
    Word {
        k: u8,
        c: u8,
    },
    /// Half `h` of node `x`, an operation of two lanes, read by an operation
    /// of one ([`lane_tree`]; gm2_fsarith_1's `r2.h11` of the matrix
    /// product's x and y pair in the dot product).
    Part {
        x: PairId,
        h: u8,
    },
    /// Words `comp` and `comp + 1` of the fp32 uniform load at word `base`
    /// (a float uniform Mesa keeps fp32 in a mediump shader,
    /// [`super::super::FsPrecision::fp32_uniforms`]), narrowed together:
    /// fshighp_color's `V2F32_TO_V2F16 r0, u2.w0, u2.w1`.
    Wide {
        base: u16,
        comp: u8,
    },
    /// Two fp32 uniform words, word `c0` of the load at `b0` and word `c1`
    /// of the load at `b1`, narrowed together in that order: the pair
    /// `nir_opt_vectorize` makes of two `f2f16` of one load whose
    /// components fall in one aligned pair, the first converted first
    /// ([`wide_mate`]; deqp_newtext_texlanes_struct_sampler_nested's
    /// `V2F32_TO_V2F16 r1, u2.w1, u2.w0` of `s.b.b.x` and `s.a`). Its lanes
    /// are read through [`Leaf::Part`].
    WidePair {
        b0: u16,
        c0: u8,
        b1: u16,
        c1: u8,
    },
    /// Word `comp` of that load alone, narrowed into a low half (a lane
    /// of one-lane arithmetic): vsstruct_partial's `FADD.f32 r1.h0, u2.w0,
    /// 0x0.neg` of the struct member `val.b`.
    WideLane {
        base: u16,
        comp: u8,
    },
    /// Words `comp` and `comp + 1` of an int uniform's load at word `base`
    /// (an ivec's lanes), each converted (`i2f32`: lower_precision lowers
    /// no conversion from an int) and the two narrowed together at the
    /// colour's store: deqp_unitype_fsivec4's `vec4(fTest).xy`, `S32_TO_F32
    /// r1, u2.w0`, `S32_TO_F32 r2, u2.w1`, `V2F32_TO_V2F16 r1, r1, r2^`.
    IntWide {
        base: u16,
        comp: u8,
    },
    /// Lane `c` of load `k`, converted alone, then word `comp` of an int
    /// uniform's load at word `base`, converted (`i2f32`) and narrowed
    /// alone, as a word of the colour: deqp_fclane_struct_fields's
    /// `vec4(s.a, s.b.x, s.b.y, s.c)` of an `int c` member, `FADD.f32 r1.h0,
    /// r2^, 0x0.neg` of the lane at the store, `S32_TO_F32 r2, u2.w0` and
    /// `FADD.f32 r2.h0, r2^, 0x0.neg` after the store's conversions, then
    /// `MKVEC.v2i16 r1, r1^.h0, r2^.h0` past ATEST (which reads `r2.h0`).
    MkInt {
        k: u8,
        c: u8,
        base: u16,
        comp: u8,
        /// The int is the sum of that word and this one (its load's first
        /// word and component), added before the conversion; the sum's
        /// narrowing then stands before the lane's and the word before
        /// ATEST: deqp_fclres_struct_local_int's `vec4(s.a, s.b.b, s.b.a +
        /// s.c)`, `IADD.s32 r1, u2.w0, u2.w1`, `S32_TO_F32 r1, r1^`,
        /// `FADD.f32 r1.h0, r1^, 0x0.neg`, `FADD.f32 r2.h0, r2^, 0x0.neg`,
        /// `MKVEC.v2i16 r2, r2^.h0, r1.h0`, then `ATEST .. r1^.h0`.
        add: Option<(u16, u8)>,
    },
    /// Word `comp` of the fp32 uniform load at word `base` narrowed alone,
    /// then word `icomp` of an int uniform's load at word `ibase`, converted
    /// (`i2f32`) and narrowed alone, as the colour's second word:
    /// deqp_fsunif_struct_basic's `vec4(s.a, s.b.x, s.b.y, s.c)` of a
    /// uniform struct, `S32_TO_F32 r0, u3.w1`, `FADD.f32 r0.h0, r0^,
    /// 0x0.neg`, `FADD.f32 r1.h0, u3.w0, 0x0.neg`, then `MKVEC.v2i16 r1,
    /// r1^.h0, r0.h0` before ATEST (which reads `r0.h0`).
    WideInt {
        base: u16,
        comp: u8,
        ibase: u16,
        icomp: u8,
    },
    /// Word `comp` of an int uniform's load at word `base`, converted
    /// (`i2f32`) and narrowed alone, in both halves of a colour word:
    /// deqp_unifmp_interaction_88's `vec4(a, 0, b, a).gbar` of a `uniform
    /// mediump int a`, `S32_TO_F32 r0, u2.w0`, `FADD.f32 r0.h0, r0^,
    /// 0x0.neg`, ATEST reading `r0.h0`, then `IADD.v2u16 r1, r0^.h00, 0x0`.
    IntSplat {
        base: u16,
        comp: u8,
    },
    /// Word `comp` of an int uniform's load at word `base`, converted
    /// (`i2f32`) and narrowed alone into a low half, a lane of a packed
    /// word beside a texel (deqp_newtext_texlanes_struct_sampler_nested's
    /// `vec4(t.rgb, s.c)`: `S32_TO_F32 r2, u3.w1`, `FADD.f32 r2.h0, r2,
    /// 0x0.neg`, ATEST reading `r2.h0`, then `MKVEC.v2i16 r1, r1^.h0,
    /// r2^.h0`).
    IntLane {
        base: u16,
        comp: u8,
    },
    /// Word `comp` of that load in an fp32 operation with constants,
    /// highp as its operand is, narrowed alone at the colour's store
    /// ([`Fs::wide32`]): deqp_unitype_depthrange_fs's `diff * 0.5 + 0.5`,
    /// `FMA.f32 r0, u3.w0, 0x38000000.h1, 0x38000000.h1` before the
    /// store's narrowings, `FADD.f32 r0.h0, r0^, 0x0.neg` after them.
    Wide32 {
        base: u16,
        comp: u8,
        op: Alu,
        k: [u32; 2],
    },
    /// Word `comp` of an int uniform's load at word `base`, converted
    /// (`i2f32`), times the constant `k` (the constant first when its bool
    /// is true) or alone, then `exp2` at fp32, narrowed alone
    /// ([`exp2_wide32`]): the fp32 operations where the expression stands,
    /// before the store's narrowings, as [`Leaf::Wide32`]'s
    /// (deqp_fexp2w32_exp_int_lane: `S32_TO_F32 r0, u2.w0`, `FMA.f32 r0,
    /// r0^, u2.w1, 0x0.neg`, the `FEXP.f32` expansion, then the varying's
    /// `FADD.f32 r1.h0` and this one's `FADD.f32 r0.h0`).
    Exp32 {
        base: u16,
        comp: u8,
        k: Option<(u32, bool)>,
    },
}

/// A pair node's name: its index in [`Pairs::nodes`]. A type of its own, so
/// that a node is not taken for a load, a look-up, a colour word, a walk
/// node or an IR instruction (the other small integers of the selection),
/// and so that no cast narrows one (docs/notes/mali-pair-graph-wide.md
/// section 4).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) struct PairId(u16);

impl PairId {
    /// The source an operation does not have (`P::Op(op, [x, y, NONE])`).
    /// Node 0 is a real node: [`Alu::arity`] says which sources count.
    pub(super) const NONE: PairId = PairId(0);

    /// Node `i` of the graph (`i < pr.n`).
    pub(super) fn new(i: usize) -> PairId {
        debug_assert!(i < MAX_PAIRS);
        PairId(i as u16)
    }

    /// The node's index in the per-node tables.
    pub(super) fn ix(self) -> usize {
        usize::from(self.0)
    }
}

/// The index reaches every node the cap allows.
const _: () = assert!(MAX_PAIRS <= u16::MAX as usize + 1);

/// The pair nodes: an operation of two lanes, or a leaf.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum P {
    Leaf(Leaf),
    Op(Alu, [PairId; 3]),
}

/// The pair graph of the colour, beside the walk's nodes.
pub(super) struct Pairs<'s> {
    pub(super) nodes: &'s mut [P],
    pub(super) place: &'s mut [(u32, u8)],
    /// A node of one lane, which `nir_opt_vectorize` paired with nothing
    /// (a lane and a constant): its operation reads each source's low half
    /// (`.h00`, `bi_emit_alu` of a one-component 16-bit op).
    pub(super) scalar: &'s mut [bool],
    pub(super) n: usize,
    /// The pairs of vector operations' lanes [`lane_tree`] made (`nir_opt_cse`
    /// of the pair): (low lane, high lane, node).
    pub(super) cache: [(Val, Val, PairId); 16],
    pub(super) ncache: usize,
    /// The pairs whose [`vectorise`] is under way ([`pair_node`]), outermost
    /// first: one asked for again is a cycle.
    pub(super) open: [(Val, Val); 16],
    pub(super) nopen: usize,
    /// The colour lane the next [`lane_tree`] call stands for (taken by
    /// it): the lane of a vector operation it is ([`Fs::pair_lane`]).
    pub(super) hint: Option<usize>,
    /// The next [`lane_tree`] call (taken by it) stands for a lane that is
    /// both lanes of a source ([`vectorise`]'s splat of a vector operation
    /// on a look-up's texels, gm2_texswz_7).
    pub(super) splat: bool,
    /// Per node, the pair of scalar operations `nir_opt_vectorize` makes it
    /// one of, (low, high) ([`mates`]).
    pub(super) mate: [Option<(u16, u16)>; MAX_NODES],
    /// Per node, a lane of a vector operation whose lanes [`vector_mates`]
    /// paired itself: with its mate ([`Pairs::mate`]), or with none.
    pub(super) apart: [bool; MAX_NODES],
    /// Per pair node, the `vec2` of two such lanes ([`vectorise`]'s
    /// `vector_mated_apart` arm).
    pub(super) packed_apart: &'s mut [bool],
    /// Per pair node, the IR instruction (plus one) of an operation on a
    /// lane of a `vec3` instruction on a matrix varying's column
    /// ([`column_origin`]), else 0: [`select`] orders the nodes of one key
    /// by it before their lane pair.
    pub(super) org: &'s mut [u16],
    /// Per pair node, the `vec2` of an fp16 uniform's half and a constant
    /// made as an operation's operand ([`vectorise`]'s arm of
    /// deqp_fsunires_inter_75): [`select`] takes it only where a reference
    /// draws it.
    pub(super) half_const: &'s mut [bool],
    /// Per pair node, the `vec2` of an fp16 uniform's half and a varying's
    /// or a computed lane made as an operation's operand, in either order.
    pub(super) half_lane: &'s mut [bool],
    /// Per pair node, `sin`, `cos` or `log2` of two fp16 uniforms' halves,
    /// two lanes of one vector operation (`P::Op(op, [x, y, 0])`, the
    /// second source the high lane's; [`vectorise`]'s arm of
    /// fsarith_77_vtransc): each half widened, each expanded at fp32, then
    /// one narrowing of the two ([`op`]).
    pub(super) transc_pair: &'s mut [bool],
    /// Per pair node, a row that is not fp16 lanes, made by
    /// [`early_return::chain_node`] and selected by
    /// [`early_return::wide_row`].
    pub(super) wide32: &'s mut [bool],
    /// The lanes of the early-return chains built
    /// ([`early_return::chain_node`]): (the outer select, its node).
    pub(super) ret: [(Val, PairId); 3 * early_return::MAX_RET_CHAINS],
    pub(super) nret: usize,
    /// Per pair node, a 32-bit value of one lane ([`ret_chain`]): the
    /// widening of an fp16 lane (`F16_TO_F32`), of a 16-bit mask
    /// (`S16_TO_S32`), or the select of two such on such a mask
    /// (`CSEL.u32.eq`). Read whole, by another such node or by its
    /// narrowing (`P::Op(Alu::F2f16, ..)`: `FADD.f32 r.h0, r, 0x0.neg`).
    pub(super) fp32: &'s mut [bool],
    /// The lanes of the return chains made ([`ret_chain`]): (the chain's
    /// outer select, its node).
    pub(super) chain: [(Val, PairId); 8],
    pub(super) nchain: usize,
}

/// The pair graph's nodes ([`MAX_PAIR_NODES`]).
pub const MAX_PAIRS: usize = MAX_PAIR_NODES;

impl<'s> Pairs<'s> {
    /// The empty graph. Its per-node tables are in the scratch arena, not
    /// on the stack: [`MAX_PAIRS`] of each, which [`select`]'s frame would
    /// otherwise hold (docs/notes/mali-pair-graph-wide.md section 3).
    pub(super) fn new(scratch: &Arena<'s>) -> Result<Pairs<'s>, MaliError> {
        fn table<'s, T: Copy>(scratch: &Arena<'s>, v: T) -> Result<&'s mut [T], MaliError> {
            scratch.alloc_filled(MAX_PAIRS, v).map_err(|_| MaliError::OutOfScratch)
        }
        Ok(Pairs {
            nodes: table(scratch, P::Leaf(Leaf::Const(0)))?,
            place: table(scratch, (0, 0))?,
            scalar: table(scratch, false)?,
            n: 0,
            cache: [(Val::Undef, Val::Undef, PairId::NONE); 16],
            ncache: 0,
            open: [(Val::Undef, Val::Undef); 16],
            nopen: 0,
            hint: None,
            splat: false,
            mate: [None; MAX_NODES],
            apart: [false; MAX_NODES],
            packed_apart: table(scratch, false)?,
            org: table(scratch, 0)?,
            half_const: table(scratch, false)?,
            half_lane: table(scratch, false)?,
            transc_pair: table(scratch, false)?,
            wide32: table(scratch, false)?,
            ret: [(Val::Undef, PairId::NONE); 3 * early_return::MAX_RET_CHAINS],
            nret: 0,
            fp32: table(scratch, false)?,
            chain: [(Val::Undef, PairId::NONE); 8],
            nchain: 0,
        })
    }

    pub(super) fn push(&mut self, p: P, place: (u32, u8)) -> Result<PairId, MaliError> {
        if self.n >= MAX_PAIRS {
            return Err(MaliError::FragmentTooLarge);
        }
        self.nodes[self.n] = p;
        self.place[self.n] = place;
        self.scalar[self.n] = false;
        self.fp32[self.n] = false;
        self.n += 1;
        Ok(PairId::new(self.n - 1))
    }

    pub(super) fn form(&self, x: PairId) -> Form {
        match self.nodes[x.ix()] {
            P::Leaf(Leaf::Half { swz: Swz::H10, .. }) => Form::HalfSwapped,
            P::Leaf(Leaf::Half { .. }) => Form::Half,
            P::Leaf(Leaf::Splat { .. }) => Form::Splat,
            P::Leaf(
                Leaf::Mk { .. }
                | Leaf::Lanes { .. }
                | Leaf::MkInt { .. }
                | Leaf::WideInt { .. }
                | Leaf::IntSplat { .. },
            ) => Form::Mk,
            P::Leaf(Leaf::IntLane { .. }) => Form::Splat,
            P::Leaf(Leaf::Uniform { .. }) => Form::Uniform,
            P::Leaf(Leaf::Tex(..) | Leaf::TexLane(..) | Leaf::TexSwapped(..)) => Form::Tex,
            P::Leaf(Leaf::Ubo(_) | Leaf::UboLane(_) | Leaf::UboHalf(_) | Leaf::UboWord(..)) => Form::Ubo,
            /* `MKVEC.v2i16 x, #0`: a lane and a constant half */
            P::Leaf(Leaf::Zext(_) | Leaf::Lane { .. } | Leaf::Pack { .. }) => Form::Mk,
            /* `MKVEC.v2i16 x, y` of the position's two halves, or one of
             * them alone */
            P::Leaf(Leaf::Frag | Leaf::FragLane(_)) => Form::Mk,
            /* read by its `exp2` alone, whose sources are not noted */
            P::Leaf(Leaf::Raw { .. } | Leaf::RawLane { .. } | Leaf::RawPair { .. }) => Form::Half,
            /* read by its fp32 compare alone ([`op`]) */
            P::Leaf(Leaf::Word { .. }) => Form::Half,
            P::Leaf(Leaf::Part { .. }) => Form::Half,
            /* a conversion's value, as a varying pair's */
            P::Leaf(Leaf::Wide { .. } | Leaf::IntWide { .. } | Leaf::WidePair { .. }) => Form::Half,
            P::Leaf(Leaf::WideLane { .. } | Leaf::Wide32 { .. } | Leaf::Exp32 { .. }) => Form::Splat,
            P::Leaf(Leaf::Const(_)) => Form::Const,
            P::Op(Alu::Fneg, _) => Form::Neg,
            P::Op(Alu::Fabs, _) => Form::Abs,
            P::Op(..) => Form::Op,
        }
    }

    /// The productions of the tree under `x` (`at`: where it stands).
    pub(super) fn note(&self, x: PairId, at: Place, prods: &mut u128) {
        /* a constant then a load's lane as a product's second factor: the
         * constant-first `MKVEC` alone (deqp_colourpair_rnd_fs_ck_product:
         * `MKVEC.v2i16 r3, u2.w0.h0, r0.h0`, then `FMA.v2f16 r1, r1^, r3^,
         * 0x0.neg`); the lane-first one there has no reference (`Mk` at
         * `MulB` stays out of [`ADMITTED`]: deqp_arith_op_binary_mul_assign_fs_mediump) */
        /* the same second in the fused product of a constant pair
         * (deqp_intval3_rsg_swizzle12_fs: `MKVEC.v2i16 r0, u2.w1.h0, r0^.h0`,
         * then `FMA.v2f16 r0, u3.w0, r0^, u3.w1`) */
        let mk_first = matches!(self.nodes[x.ix()], P::Leaf(Leaf::Mk { first: true, .. }));
        if !(mk_first && matches!(at, Place::MulB | Place::FmaB)) {
            *prods |= prod(self.form(x), at);
        }
        /* a one-lane tree's own forms are [`lone_tree`]'s, checked there
         * (one read by a two-lane operation: [`vectorise`]) */
        if self.scalar[x.ix()] {
            return;
        }
        if let P::Op(op, s) = self.nodes[x.ix()] {
            let places: &[Place] = match op {
                Alu::Fadd => &[Place::AddA, Place::AddB],
                Alu::Fmul => &[Place::MulA, Place::MulB],
                Alu::Ffma => &[Place::FmaA, Place::FmaB, Place::FmaC],
                Alu::Fneg => &[Place::NegSrc],
                /* a select's sources are the forms [`vectorise`] admits */
                Alu::Bcsel | Alu::Fcmp(_) => &[],
                /* read at fp32 by its expansion ([`transc_rows`]) */
                Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2 | Alu::Fpow => &[],
                /* a derivative's operand and the narrowing of the y-flip's
                 * lane take the forms [`deriv_operand`] builds, no other */
                Alu::Fddx | Alu::Fddy | Alu::F2f16 => &[],
                _ => &[Place::AbsSrc],
            };
            for (k, p) in places.iter().enumerate() {
                self.note(s[k], *p, prods);
            }
        }
    }
}
