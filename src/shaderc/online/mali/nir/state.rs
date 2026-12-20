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
//! The vertex shader's NIR ([`Nir`]) and its constructor.

use super::*;

/// A program as Mesa's NIR has it: the nodes (ids stable) and their order.
/// Its tables of nodes, and the larger ones of `if` regions and varying
/// lanes, are in the scratch arena: a `Nir` (and the fragment walk's `Fs`
/// holding one) moves by value through the frames of a compile
/// (tests/mali_locals.rs bounds the stack of a compile).
pub struct Nir<'s> {
    pub nodes: &'s mut [NirNode],
    pub n: usize,
    /// Node ids in program order; `len` of them.
    pub order: &'s mut [u16],
    pub len: usize,
    pub live: &'s mut [bool],
    pub prods: u32,
    /// The walk is in the shader's own code (not the viewport transform).
    pub(super) user: bool,
    /// The nodes below this id are the shader's own code's.
    pub(super) user_end: usize,
    /// The generic varyings, in Mesa's layout order, at their offsets in
    /// the (compacted) layout.
    pub varyings: [VaryingAt; MAX_VARYINGS],
    pub nvar: usize,
    /// Each varying's components stored (`varyings`' order): all of them,
    /// or the fragment shader's reads for a program's vertex shader.
    pub masks: [u8; MAX_VARYINGS],
    /// Each stored component's 32-bit word in the varying buffer
    /// (`varyings`' order; [`fill`]): the next words from its varying's
    /// offset, unless a convergent lane laid out before an interpolated one
    /// moves after it (deqp_varylink2_vec_uniform's `g` at word 3).
    pub lane_words: [[u8; 4]; MAX_VARYINGS],
    /// Each node's basic block (`nir_instr::block`); the entry block is 0.
    /// The order lists a block's nodes together, blocks in layout order
    /// (the then side, the else side, then the join; `emit_cf_list`).
    pub block: &'s mut [u8],
    /// The block the walk adds nodes to.
    pub cur: u8,
    pub nblocks: u8,
    /// Each block's immediate dominator (the block an `if`'s sides and join
    /// are entered from): what `nir_opt_cse` may reuse across blocks.
    pub dom: [u8; MAX_BLOCKS],
    pub ifs: &'s mut [IfRegion; MAX_IFS],
    pub nifs: usize,
    pub loops: [LoopRegion; MAX_LOOPS],
    pub nloops: usize,
    /// The regions closed so far ([`IfRegion::seq`]).
    pub nseq: u8,
    /// A vertex shader's varying lanes that are constants ([`build`]): the
    /// ones Mesa's link propagates into the fragment shader.
    pub consts: super::super::link::VaryingConsts,
    /// A constant source of the operation being built differs between the
    /// lanes of its IR vector (nir_fs.rs `alu32`: femtovg-shaped
    /// `vec3(1.0, 2.0, 3.0) * u`). NIR's rules on one value (`fmul(a,
    /// 1.0)`, `fmul(a, 0.0)`, `fmul(a, -1.0)`, `fadd(a, 0.0)`) match the
    /// vector constant whole (nir_search.c `match_value`: a constant in a
    /// pattern must equal every lane read), so they do not fire on its
    /// lanes here; [`Nir::alu`] records it per node ([`Nir::nonuniform`]).
    pub(in super::super) nonuniform_const: bool,
    /// Each node built under [`Nir::nonuniform_const`]: its constant
    /// source is one lane of a vector constant, and so are the constants
    /// folded from it (the reassociation nir_fs.rs `alu32` makes).
    pub nonuniform: &'s mut [bool],
    /// Each fp16 uniform lane's uniform (its first dword; `u16::MAX` for
    /// any other node): a mediump shader's components of one uniform are
    /// one `load_ubo` in NIR, however many lane nodes the walk makes of
    /// them (nir_fs.rs; [`Nir::load_read_above`]).
    pub(in super::super) uniform_load: &'s mut [u16],
    /// The vertex walk models Mesa's IR where it numbers the attribute
    /// locations ([`build`]): a lane's fold that only the back end's
    /// scalarisation lets NIR make ([`vs_fmul`]) is not made.
    pub(super) numbering_walk: bool,
    /// The nodes of the pass counters of the kept vertex loops with jumps
    /// ([`vs_kj_exit`]: each one's phi, its step and its compare with 0),
    /// `ncap` of them: the scheduler places Mesa's instructions as if they
    /// were not there (sched.rs `schedule_capped`, [`super::super::bir::Prog::cap`]).
    pub cap_nodes: [u16; 3 * MAX_LOOPS],
    pub ncap: u8,
    /// The same nodes of the kept vertex loops without jumps
    /// ([`vs_kept_head`]), `ncap_head` of them: the pre-RA scheduler takes
    /// them as Mesa's (their blocks match Mesa's schedule so), the iterator
    /// pass looks through them (sched.rs `iterator_schedule`,
    /// [`super::super::bir::Prog::cap_words`]).
    pub cap_head: [u16; 3 * MAX_LOOPS],
    pub ncap_head: u8,
    /// The walk made such a fold ([`vs_fmul`]).
    pub(super) late_fold: bool,
    /// The locals, one bit each, an `if` whose condition the walk folds
    /// leaves constant where its dropped side computes them
    /// ([`vs_if_end`]; refused in [`build`] with [`vs_if_over_gl`]).
    pub(super) dead_cf_const: [u64; MAX_LOCALS / 64],
    /// The nodes whose arithmetic is exact, one flag per node id: those an
    /// invariant output's value reads ([`Nir::mark_exact`], [`build`]); no
    /// late fusion of them ([`fuse`]).
    pub(super) exact: &'s mut [bool],
    /// The IR value being built is one an invariant output reads
    /// ([`invariant_values`]): the inexact rules of [`Nir::alu`] are not
    /// applied to it.
    pub(super) exact_build: bool,
    /// The IR value being built is exact ([`Nir::exact_build`]) and of
    /// `Prec::Medium`: Mesa narrows its products to 16 bits, which the fp32
    /// walk does not, so its constant products stay refused
    /// (deqp_vscprod_inv_cse2_mediump).
    pub(super) exact_medium: bool,
    /// The vertex shader has a tree Mesa computes at 16 bits (a value of
    /// `Prec::Medium`, [`alu_sized::vs_medium_tree`]): lower_precision
    /// narrows it before NIR's folds, so the fp32 fold of a constant times a
    /// product with a constant ([`Nir::alu`]) is refused where the product
    /// is mediump or reads a 16-bit value ([`Nir::medium_value`]): Mesa's
    /// is not fp32 there (deqp_vscprod_degrees_mediump_vec3,
    /// deqp_vscprod_rnd_expr24). A highp product of highp values folds.
    pub(super) medium_build: bool,
    /// The IR value being built is mediump or reads a mediump source
    /// ([`medium_src`]): its constant products are not folded at fp32
    /// ([`Nir::alu`]'s `fmul(#a, fmul(b, #c))`).
    pub(super) medium_value: bool,
    /// The vertex shader halves a scalar mediump local by a constant again
    /// and again (`coords = coords * 0.5` in a loop, [`vs_chain16_ok`]):
    /// Mesa computes the chain at 16 bits and folds each constant times a
    /// product with a constant there ([`vs_chain16`]).
    pub(super) chain16: bool,
    /// The vertex shader halves a mediump vector local's swizzled lanes by a
    /// constant again and again (`coords = coords.yzwx * 0.5` in a loop,
    /// [`vs_vchain16_ok`]): Mesa computes the chain at 16 bits on the
    /// narrowed pairs it started from, each pass's constant folded
    /// ([`vs_vchain16`]).
    pub(super) chain16v: bool,
    /// [`vs_vchain16`] built an operation of this shader.
    pub(super) vchain_built: bool,
    /// The IR values no output of the vertex shader reads, one flag per
    /// value ([`vs_ir_dead`]; all false until the walk sets them): their
    /// precision class decides nothing ([`vs_class_of`]).
    pub(super) ir_dead: &'s mut [bool],
    /// The attribute locations Mesa numbers, one bit each
    /// ([`Nir::attribute_record`]); set by [`build`].
    pub counted: u64,
    /// The attribute locations the values of the shader's output lanes
    /// read, every lane as if the fragment shader read it, one bit each;
    /// set by the walk that makes the late folds ([`build`]).
    pub(super) output_inputs: u64,
    /// The attribute locations the value of each varying lane reads (lane
    /// `c` of location `l` at `4 * l + c`), one bit each; set by the
    /// numbering walk ([`build`]).
    pub(super) lane_inputs: &'s mut [u64; 4 * MAX_VARYINGS],
    /// The reads a shader alone is built for when it stores a constant
    /// lane: its lanes less the constant ones ([`walk`]). The numbering
    /// walk stores the same lanes ([`build`]).
    pub(super) own_reads: Option<([(u8, u8); MAX_VARYINGS], usize)>,
    /// The expression products of float compares the walk made
    /// ([`ExprProd`]), each at the node of its root ([`ExprRec`]), and the
    /// worklist model a statement chain of them is joined by
    /// ([`vs_model_tree`]). Every statement's tree reads all the products
    /// of the chain so far, so a product's record stays while its root
    /// does ([`Nir::slot`] drops it): a list of the latest 64 lost
    /// `uniform_api.random.79`'s first `compare_mat3` products at its 45th
    /// statement. Empty but in the vertex walk ([`walk`]).
    pub(super) exprs: &'s mut [ExprRec],
    /// The root of the product [`vs_note_expr`] noted last, or `u16::MAX`.
    pub(super) last_expr: u16,
    /// The walk read a struct's mediump matrix member ([`member16`]).
    pub(super) members16: bool,
    /// Bit n: node n is the load of a struct's mediump `float` / `vecN`
    /// member, by its declaration ([`vs_is_member32`]). This bitset and the
    /// two below are in the scratch arena with the node table, not in the
    /// struct: a `Nir` (and the fragment walk's `Fs` holding one) moves by
    /// value through the frames of a compile, and three inline bitsets of
    /// [`MAX_NODES`] bits were a copy each in those frames
    /// (docs/notes/mali-fs-arith.md 5.8).
    pub(super) member_f16: &'s mut [u64],
    /// Bit n: node n is the load of a column of a struct's mediump matrix
    /// member (also in `member_f16`), whose rebuilt 16-bit pairs stand
    /// together ([`rebuild_together`]).
    pub(super) member_mat: &'s mut [u64],
    /* Bit n: node n is a 32-bit product the vertex walk built for an
     * operation the front end classed mediump (one Mesa computes at 16
     * bits, in a form this walk has no fp16 arm for): not a highp value a
     * mediump local narrows ([`vs_stored_sum`]). */
    pub(super) medium32: &'s mut [u64],
    /// The nodes [`vs_model_mixed`] made for each statement chain's last
    /// value: [`MAX_BOOL_NODES`] a chain, by its place in the walk's
    /// chains.
    pub(super) chain_emit: &'s mut [u16],
    pub(super) model: super::super::andtree::Model<'s>,
}

/// An expression product of fp16 compares ([`vs_chain_step`]: `compare_vec4`'s
/// `compare_float(a.x, b.x) * ..`, `compare_mat4`'s product of those): the
/// root of its `fmax` tree and its factors' conditions in order, each a
/// compare's own (its `fabs` still to make) or another such product's.
#[derive(Clone, Copy)]
pub(super) struct ExprProd {
    pub(super) root: u16,
    pub(super) n: u8,
    pub(super) leaf: [Mask; 4],
}

impl ExprProd {
    pub(super) const NONE: ExprProd = ExprProd { root: u16::MAX, n: 0, leaf: [Mask::Pos(Val::Undef); 4] };
}

/// An [`ExprProd`] as [`Nir::exprs`] keeps it, at its root's node: its
/// factors are fp16 compares of one constant `c`, each of a node's lane
/// (`x`, the node above the lane's byte), with its `fabs` still to make
/// where bit k of `fabs` is set. 20 bytes a node, not an `ExprProd`'s 52:
/// a vertex walk's arena has no room for a table of those.
#[derive(Clone, Copy)]
pub(super) struct ExprRec {
    x: [u32; 4],
    c: u16,
    n: u8,
    fabs: u8,
}

impl ExprRec {
    pub(super) const NONE: ExprRec = ExprRec { x: [0; 4], c: 0, n: 0, fabs: 0 };

    /// The record of `e`, or None where a factor is not a compare of a
    /// node's lane against the first factor's constant.
    pub(super) fn of(e: &ExprProd) -> Option<ExprRec> {
        let n = usize::from(e.n);
        let mut r = ExprRec { n: e.n, ..ExprRec::NONE };
        for (k, m) in e.leaf.get(..n)?.iter().enumerate() {
            let Mask::Cmp16(Val::Lane(node, lane), fabs, c) = *m else { return None };
            if k > 0 && c != r.c {
                return None;
            }
            r.c = c;
            r.x[k] = u32::from(node) << 8 | u32::from(lane);
            r.fabs |= u8::from(fabs) << k;
        }
        (n > 0).then_some(r)
    }

    /// The product whose root is `root`, if one is kept.
    pub(super) fn prod(&self, root: u16) -> Option<ExprProd> {
        let mut e = ExprProd { root, n: self.n, ..ExprProd::NONE };
        for k in 0..usize::from(self.n) {
            let x = Val::Lane((self.x[k] >> 8) as u16, self.x[k] as u8);
            e.leaf[k] = Mask::Cmp16(x, self.fabs & 1 << k != 0, self.c);
        }
        (self.n > 0).then_some(e)
    }
}

impl<'s> Nir<'s> {
    pub(in super::super) fn new(scratch: &Arena<'s>) -> Result<Nir<'s>, MaliError> {
        let oom = |_| MaliError::OutOfScratch;
        let oom_len = |_| MaliError::OutOfScratch;
        let none = NirNode { kind: Kind::Alu(Alu::Fadd), src: [Val::Undef; 3], bits: 32, width: 1 };
        Ok(Nir {
            nodes: scratch.alloc_filled(MAX_NODES, none).map_err(oom)?,
            n: 0,
            order: scratch.alloc_filled(MAX_NODES, 0u16).map_err(oom)?,
            len: 0,
            live: scratch.alloc_filled(MAX_NODES, false).map_err(oom)?,
            prods: 0,
            user: true,
            user_end: 0,
            varyings: [VaryingAt { location: 0, comps: 0, offset: 0 }; MAX_VARYINGS],
            nvar: 0,
            masks: [0; MAX_VARYINGS],
            lane_words: [[0; 4]; MAX_VARYINGS],
            block: scratch.alloc_filled(MAX_NODES, 0u8).map_err(oom)?,
            cur: 0,
            nblocks: 1,
            dom: [0; MAX_BLOCKS],
            ifs: scratch.alloc_filled(MAX_IFS, IfRegion::NONE).map_err(oom)?.try_into().map_err(oom_len)?,
            nifs: 0,
            loops: [LoopRegion::NONE; MAX_LOOPS],
            nloops: 0,
            nseq: 0,
            consts: super::super::link::VaryingConsts::NONE,
            nonuniform_const: false,
            nonuniform: scratch.alloc_filled(MAX_NODES, false).map_err(oom)?,
            uniform_load: scratch.alloc_filled(MAX_NODES, u16::MAX).map_err(oom)?,
            numbering_walk: false,
            cap_nodes: [0; 3 * MAX_LOOPS],
            ncap: 0,
            cap_head: [0; 3 * MAX_LOOPS],
            ncap_head: 0,
            late_fold: false,
            dead_cf_const: [0; MAX_LOCALS / 64],
            exact: scratch.alloc_filled(MAX_NODES, false).map_err(oom)?,
            exact_build: false,
            exact_medium: false,
            medium_build: false,
            medium_value: false,
            chain16: false,
            chain16v: false,
            vchain_built: false,
            ir_dead: scratch.alloc_filled(MAX_VALUES, false).map_err(oom)?,
            counted: 0,
            output_inputs: 0,
            lane_inputs: scratch.alloc_filled(4 * MAX_VARYINGS, 0u64).map_err(oom)?.try_into().map_err(oom_len)?,
            own_reads: None,
            exprs: &mut [],
            last_expr: u16::MAX,
            members16: false,
            member_f16: scratch.alloc_filled(MAX_NODES / 64, 0u64).map_err(oom)?,
            member_mat: scratch.alloc_filled(MAX_NODES / 64, 0u64).map_err(oom)?,
            medium32: scratch.alloc_filled(MAX_NODES / 64, 0u64).map_err(oom)?,
            chain_emit: scratch.alloc_filled(MAX_MASK_CHAINS * MAX_BOOL_NODES, 0u16).map_err(oom)?,
            model: super::super::andtree::Model::new(scratch)?,
        })
    }
}
