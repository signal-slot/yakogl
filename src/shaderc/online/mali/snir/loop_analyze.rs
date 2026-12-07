// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2015 Thomas Helland
// SPDX-FileCopyrightText: 2016, 2018 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_loop_analyze.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_loop_analyze.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_range_analysis.c (nir_unsigned_upper_bound)
// Upstream-Copyright: Copyright (C) 2015 Thomas Helland (nir_loop_analyze.c)
// Upstream-Copyright: Copyright (C) 2016 Intel Corporation (nir_loop_analyze.h,
//    nir_opt_loop_unroll.c)
// Upstream-Copyright: Copyright (C) 2018 Intel Corporation (nir_range_analysis.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_loop_analyze_impl`: for each loop, its terminators (the top-level
//! `if`s that only break), its basic induction variables (a header phi
//! stepped by a constant or uniform `iadd`, `fadd`, `imul`, `fmul`,
//! `ishl`, `ishr` or `ushr`), the trip count each terminator gives (from a
//! constant limit, a `min`/`max` with a constant, or an array the loop
//! indexes), and the cost and force-unroll heuristics `nir_opt_loop_unroll`
//! reads. Loops are analysed inner first; `pass_flags` carry Mesa's memos
//! (`is_only_uniform_src`, then the constant-fold marks) in the same
//! order.
//!
//! Refused by name: a constant fold the fold tables do not have, the
//! upper bound of a phi (`nir_unsigned_upper_bound`'s phi query), and a
//! continue construct.

use super::super::MaliError;
use super::opt_loop::{block_cf_tree_prev, is_trivial_loop_if, loop_first_block};
use super::opt_sink::is_comparison;
use super::{
    fold, mode, op_is_vec, AluType, BlockId, CfId, CfKind, CfList, DefId, DerefType, InstrId, Kind, NirIntrinsic,
    NirOp, PassError, Shader, TexSrcType,
};
use crate::shaderc::online::arena::AVec;

const PASS: &str = "nir_loop_analyze";

type R<T> = Result<T, PassError>;

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

fn oos<E>(_: E) -> MaliError {
    MaliError::OutOfScratch
}

/// `IS_UNIFORM_TRUE`, `IS_UNIFORM_FALSE` (:29-31).
const IS_UNIFORM_TRUE: u8 = 1;
const IS_UNIFORM_FALSE: u8 = 2;

/// `nir_loop_options`: panfrost's (bifrost_compile.h:140-144).
pub const MAX_UNROLL_ITERATIONS: u32 = 32;
/// `force_indirect_unrolling` (bifrost_compile.h:142-143).
pub const INDIRECT_MASK: u32 = mode::SHADER_IN | mode::SHADER_OUT | mode::FUNCTION_TEMP;

/// A scalar: a def and one of its components (`nir_scalar`).
type Scalar = (DefId, u8);

/// `nir_loop_terminator` (nir.h:3664-3695). `removed` stands for
/// `list_del` from the loop's terminator list.
#[derive(Clone, Copy, Debug)]
pub struct Terminator {
    pub nif: CfId,
    pub conditional_instr: InstrId,
    /// The induction variable's initial value (`init_src`), `NONE` unset.
    pub init: DefId,
    pub break_block: BlockId,
    pub continue_from_block: BlockId,
    pub continue_from_then: bool,
    pub induction_rhs: bool,
    pub exact_trip_count_unknown: bool,
    pub removed: bool,
}

/// `nir_loop_induction_variable` (nir.h:3697-3709): `update` is the ALU
/// instruction and the index of its source that steps.
#[derive(Clone, Copy, Debug)]
struct Ivar {
    lp: CfId,
    basis: DefId,
    def: DefId,
    init: DefId,
    update: (InstrId, u32),
}

/// `nir_loop_info` (nir.h:3711-3746): the terminators are `terms[first..
/// first + count]` of [`Analysis::terms`].
#[derive(Clone, Copy, Debug)]
pub struct LoopInfo {
    pub lp: CfId,
    pub instr_cost: u32,
    pub guessed_trip_count: u32,
    pub max_trip_count: u32,
    pub exact_trip_count_known: bool,
    pub force_unroll: bool,
    pub flattens_all_control_flow: bool,
    pub complex_loop: bool,
    /// Index in [`Analysis::terms`], `usize::MAX` for none.
    pub limiting: usize,
    pub first: usize,
    pub count: usize,
}

/// The loop info of every loop of the impl.
pub struct Analysis<'a> {
    pub infos: AVec<'a, LoopInfo>,
    pub terms: AVec<'a, Terminator>,
    ivars: AVec<'a, Ivar>,
}

impl Analysis<'_> {
    pub fn info(&self, lp: CfId) -> Option<LoopInfo> {
        self.infos.as_slice().iter().rev().find(|i| i.lp == lp).copied()
    }

    /// The live terminators of a loop, in list order (indices in `terms`).
    pub fn terms_of(&self, info: &LoopInfo) -> impl Iterator<Item = usize> + '_ {
        let (first, count) = (info.first, info.count);
        (first..first + count).filter(move |&k| !self.terms[k].removed)
    }
}

/// The state of one loop's analysis (`loop_info_state`).
struct State<'s, 'a> {
    an: &'s mut Analysis<'a>,
    info: LoopInfo,
}

fn alu_op(sh: &Shader, d: DefId) -> Option<NirOp> {
    match sh.instr(sh.def_instr(d)).kind {
        Kind::Alu { op, .. } => Some(op),
        _ => None,
    }
}

fn is_const(sh: &Shader, d: DefId) -> bool {
    matches!(sh.instr(sh.def_instr(d)).kind, Kind::LoadConst { .. })
}

/// `nir_scalar_as_const_value`: the raw bits of the component.
fn const_value(sh: &Shader, (d, c): Scalar) -> u64 {
    sh.const_values(sh.def_instr(d))[c as usize]
}

/// `nir_scalar_chase_alu_src` (nir.h:3275-3300).
fn chase_alu_src(sh: &Shader, (d, c): Scalar, k: u32) -> Scalar {
    let i = sh.def_instr(d);
    let Kind::Alu { op, .. } = sh.instr(i).kind else { unreachable!("an ALU scalar") };
    let s = sh.instr_src(i, k);
    let comp =
        if op.info().input_sizes[k as usize] == 0 { sh.src(s).swizzle[c as usize] } else { sh.src(s).swizzle[0] };
    (sh.src_def(s), comp)
}

fn mask(bits: u32) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    }
}

/// `nir_const_value_as_uint`.
fn as_uint(v: u64, bits: u32) -> u64 {
    v & mask(bits)
}

/// `nir_const_value_as_int`.
fn as_int(v: u64, bits: u32) -> i64 {
    if bits >= 64 {
        v as i64
    } else if bits == 1 {
        -((v & 1) as i64)
    } else {
        let sh = 64 - bits;
        ((v << sh) as i64) >> sh
    }
}

/// `nir_eval_const_opcode` of one component; a fold the tables do not
/// have is refused.
fn eval(op: NirOp, bits: u32, srcs: &[u64]) -> R<u64> {
    let mut src = [[0u64; 16]; 3];
    for (k, &v) in srcs.iter().enumerate() {
        src[k][0] = v;
    }
    let mut dst = [0u64; 16];
    match fold::eval(op, 1, bits, &src[..srcs.len()], &mut dst) {
        Some(_) => Ok(dst[0]),
        None => refuse("a constant fold the tables do not have (nir_eval_const_opcode)"),
    }
}

/// The `.b` of a boolean result.
fn as_bool(v: u64) -> bool {
    v != 0
}

impl State<'_, '_> {
    /// `get_loop_var` (:44-52): the induction variable whose `def` or
    /// `basis` is `d` (the last one inserted).
    fn loop_var(&self, d: DefId) -> Option<Ivar> {
        self.an.ivars.as_slice().iter().rev().find(|v| v.lp == self.info.lp && (v.def == d || v.basis == d)).copied()
    }
}

/// `is_const_after_unrolling` (:58-68).
fn is_const_after_unrolling(sh: &Shader, lp: CfId, d: DefId) -> bool {
    let i = sh.def_instr(d);
    if sh.instr(i).pass_flags == 0 {
        return false;
    }
    sh.block(sh.instr(i).block).index >= sh.block(loop_first_block(sh, lp)).index
}

/// `is_only_used_by_fadd` (nir_search_helpers.h:593-613).
fn is_only_used_by_fadd(sh: &Shader, i: InstrId, depth: u32) -> R<bool> {
    if depth > 64 {
        return refuse("is_only_used_by_fadd past 64 fneg or fabs");
    }
    for s in sh.foreach_use(sh.instr(i).def) {
        let super::Parent::Instr(user) = sh.src_parent(s) else { return Ok(false) };
        match sh.instr(user).kind {
            Kind::Alu { op: NirOp::Fneg | NirOp::Fabs, .. } => {
                if !is_only_used_by_fadd(sh, user, depth + 1)? {
                    return Ok(false);
                }
            }
            Kind::Alu { op: NirOp::Fadd, .. } => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

/// `instr_cost` (:78-159) with panfrost's options: flrp lowered at every
/// size, no 64-bit lowering asked for.
fn instr_cost(sh: &Shader, lp: CfId, i: InstrId) -> R<u32> {
    let op = match sh.instr(i).kind {
        Kind::Intrinsic { .. } | Kind::Tex(_) => return Ok(1),
        Kind::Alu { op, .. } => op,
        _ => return Ok(0),
    };
    let d = sh.instr(i).def;
    if is_const_after_unrolling(sh, lp, d) {
        return Ok(0);
    }
    let info = op.info();
    /* a selection on a condition that folds, a move or vec, a multiply
     * an fma takes in: free (each tested only when the one before fails) */
    if info.algebraic_properties & super::opcodes::op_is::SELECTION != 0
        && is_const_after_unrolling(sh, lp, sh.src_def(sh.instr_src(i, 0)))
    {
        return Ok(0);
    }
    if op == NirOp::Mov || op_is_vec(op) {
        return Ok(0);
    }
    if matches!(op, NirOp::Fmul | NirOp::Fmulz) && is_only_used_by_fadd(sh, i, 0)? {
        return Ok(0);
    }
    let mut cost = 1;
    if op == NirOp::Flrp {
        cost *= 3;
    }
    if sh.def(d).bits < 64 && sh.def(sh.src_def(sh.instr_src(i, 0))).bits < 64 {
        return Ok(cost);
    }
    refuse("a 64-bit operation in a loop (instr_cost's 64-bit lowering)")
}

/// `phi_instr_as_alu` (:165-183).
fn phi_instr_as_alu(sh: &Shader, phi: InstrId) -> Option<InstrId> {
    let mut first = InstrId::NONE;
    for s in sh.instr_srcs(phi) {
        let i = sh.def_instr(sh.src_def(s));
        if !matches!(sh.instr(i).kind, Kind::Alu { .. }) {
            return None;
        }
        if first.is_none() {
            first = i;
        } else if !super::opt_cse::instrs_equal(sh, first, i) {
            return None;
        }
    }
    (!first.is_none()).then_some(first)
}

/// `alu_src_has_identity_swizzle` (:185-195).
fn identity_swizzle(sh: &Shader, alu: InstrId, k: u32) -> bool {
    let s = sh.instr_src(alu, k);
    (0..sh.def(sh.instr(alu).def).comps as usize).all(|c| sh.src(s).swizzle[c] as usize == c)
}

/// `is_only_uniform_src` (:197-243), memoized in `pass_flags`.
fn is_only_uniform_src(sh: &mut Shader, d: DefId) -> bool {
    let i = sh.def_instr(d);
    match sh.instr(i).pass_flags {
        IS_UNIFORM_TRUE => return true,
        IS_UNIFORM_FALSE => return false,
        _ => {}
    }
    let result = match sh.instr(i).kind {
        Kind::Alu { op, .. } => {
            let mut r = true;
            for k in 0..op.info().num_inputs as u32 {
                let sd = sh.src_def(sh.instr_src(i, k));
                if !is_only_uniform_src(sh, sd) {
                    r = false;
                    break;
                }
            }
            r
        }
        Kind::Intrinsic { op, .. } => op == NirIntrinsic::LoadUbo,
        Kind::LoadConst { .. } => true,
        _ => false,
    };
    sh.instr_mut(i).pass_flags = if result { IS_UNIFORM_TRUE } else { IS_UNIFORM_FALSE };
    result
}

/// `compute_induction_information` (:245-338).
fn compute_induction_information<'a>(sh: &mut Shader<'_, 'a>, st: &mut State<'_, 'a>) -> R<bool> {
    let lp = st.info.lp;
    let mut progress = false;
    let header = loop_first_block(sh, lp);
    let preheader = block_cf_tree_prev(sh, header);
    let mut phi = sh.block_first_instr(header);
    while !phi.is_none() && matches!(sh.instr(phi).kind, Kind::Phi) {
        let basis = sh.instr(phi).def;
        let mut init = DefId::NONE;
        let mut def = DefId::NONE;
        let mut update: Option<(InstrId, u32)> = None;
        let mut s = sh.instr_srcs(phi).next();
        while let Some(ps) = s {
            s = sh.instr_srcs_after(ps);
            let mut src = sh.src_def(ps);
            if sh.src(ps).pred == preheader {
                init = src;
                continue;
            }
            if sh.cf(sh.block(sh.def_block(src)).cf).parent != lp {
                break;
            }
            let si = sh.def_instr(src);
            if matches!(sh.instr(si).kind, Kind::Phi) {
                if let Some(a) = phi_instr_as_alu(sh, si) {
                    src = sh.instr(a).def;
                }
            }
            let ai = sh.def_instr(src);
            if let (Kind::Alu { op, .. }, None) = (sh.instr(ai).kind, update) {
                def = src;
                if !matches!(
                    op,
                    NirOp::Iadd | NirOp::Fadd | NirOp::Imul | NirOp::Fmul | NirOp::Ishl | NirOp::Ishr | NirOp::Ushr
                ) {
                    break;
                }
                if op.info().num_inputs == 2 {
                    for k in 0..2u32 {
                        if sh.src_def(sh.instr_src(ai, 1 - k)) == basis && identity_swizzle(sh, ai, 1 - k) {
                            let sd = sh.src_def(sh.instr_src(ai, k));
                            if is_only_uniform_src(sh, sd) {
                                update = Some((ai, k));
                            }
                        }
                    }
                }
                if update.is_none() {
                    break;
                }
            } else {
                update = None;
                break;
            }
        }
        if let (Some(update), false) = (update, init.is_none()) {
            st.an.ivars.push(sh.arena, Ivar { lp, basis, def, init, update }).map_err(oos)?;
            progress = true;
        }
        phi = sh.instr_next(phi);
    }
    Ok(progress)
}

/// `find_loop_terminators` (:340-404).
fn find_loop_terminators<'a>(sh: &Shader<'_, 'a>, st: &mut State<'_, 'a>) -> R<bool> {
    let mut success = false;
    let body = loop_body(sh, st.info.lp);
    let mut c = body.first;
    while !c.is_none() {
        if let CfKind::If { cond, .. } = sh.cf(c).kind {
            let ib = sh.if_blocks(c);
            let (mut break_blk, mut continue_from, mut continue_from_then) = (BlockId::NONE, BlockId::NONE, true);
            if super::opt_loop::ends_in_break(sh, ib.last_then) {
                break_blk = ib.last_then;
                continue_from = ib.last_else;
                continue_from_then = false;
            } else if super::opt_loop::ends_in_break(sh, ib.last_else) {
                break_blk = ib.last_else;
                continue_from = ib.last_then;
            }
            if !is_trivial_loop_if(sh, c, break_blk) {
                st.info.complex_loop = true;
                return Ok(false);
            }
            if !break_blk.is_none() {
                let cd = sh.src_def(cond);
                if matches!(sh.instr(sh.def_instr(cd)).kind, Kind::Phi) {
                    st.info.complex_loop = true;
                    return Ok(false);
                }
                st.an
                    .terms
                    .push(
                        sh.arena,
                        Terminator {
                            nif: c,
                            conditional_instr: sh.def_instr(cd),
                            init: DefId::NONE,
                            break_block: break_blk,
                            continue_from_block: continue_from,
                            continue_from_then,
                            induction_rhs: false,
                            exact_trip_count_unknown: false,
                            removed: false,
                        },
                    )
                    .map_err(oos)?;
                st.info.count += 1;
                success = true;
            }
        }
        c = sh.cf(c).next;
    }
    Ok(success)
}

fn loop_body(sh: &Shader, lp: CfId) -> CfList {
    match sh.cf(lp).kind {
        CfKind::Loop { body, .. } => body,
        _ => unreachable!("a loop"),
    }
}

/// `glsl_get_length` of an array (0 of an unsized one) or matrix,
/// `glsl_get_vector_elements` of a vector.
pub(super) fn type_length(ty: super::Type) -> u32 {
    if ty.array != 0 || ty.unsized_array {
        ty.array
    } else if ty.cols > 1 {
        ty.cols as u32
    } else {
        ty.vec as u32
    }
}

/// `find_array_access_via_induction` (:406-438): the length of the array
/// an induction variable indexes along the deref chain, 0 for none.
fn find_array_access_via_induction(sh: &Shader, st: &State, deref: InstrId) -> (u32, Option<Ivar>) {
    let mut d = deref;
    loop {
        let Kind::Deref(dr) = sh.instr(d).kind else { return (0, None) };
        if dr.deref_type == DerefType::Var {
            return (0, None);
        }
        let parent = sh.def_instr(sh.src_def(sh.instr_src(d, 0)));
        if dr.deref_type == DerefType::Array {
            let index = sh.src_def(sh.instr_src(d, 1));
            if let Some(v) = st.loop_var(index) {
                let Kind::Deref(pd) = sh.instr(parent).kind else { return (0, None) };
                return (type_length(pd.ty), Some(v));
            }
        }
        d = parent;
    }
}

/// The deref an intrinsic's source `k` reads, if it is one.
fn deref_src(sh: &Shader, i: InstrId, k: u32) -> Option<InstrId> {
    let d = sh.def_instr(sh.src_def(sh.instr_src(i, k)));
    matches!(sh.instr(d).kind, Kind::Deref(_)).then_some(d)
}

/// `guess_loop_limit` (:440-517) with `guess_loop_limit_by_intrinsic`; a
/// multisample index (`guess_loop_limit_by_tex`) does not occur in ES 2.
fn guess_loop_limit(sh: &Shader, st: &State, ind: &mut Scalar) -> u32 {
    let mut min_loop_count = u32::MAX;
    let lp = st.info.lp;
    let last = sh.cf_tree_last(lp);
    let mut b = sh.cf_tree_first(lp);
    loop {
        for i in sh.block_instrs(b) {
            let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { continue };
            if !matches!(op, NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref) {
                continue;
            }
            if let Some(d) = deref_src(sh, i, 0) {
                let (size, idx) = find_array_access_via_induction(sh, st, d);
                if let Some(v) = idx {
                    if min_loop_count > size {
                        *ind = (v.basis, 0);
                        min_loop_count = size;
                    }
                }
            }
        }
        if b == last {
            break;
        }
        b = sh.block_cf_tree_next(b);
    }
    if min_loop_count != u32::MAX {
        min_loop_count
    } else {
        0
    }
}

/// `invert_comparison_if_needed` (:690-718).
fn invert_comparison_if_needed(op: NirOp, invert: bool) -> R<NirOp> {
    if !invert {
        return Ok(op);
    }
    Ok(match op {
        NirOp::Fge => NirOp::Flt,
        NirOp::Ige => NirOp::Ilt,
        NirOp::Uge => NirOp::Ult,
        NirOp::Flt => NirOp::Fge,
        NirOp::Ilt => NirOp::Ige,
        NirOp::Ult => NirOp::Uge,
        NirOp::Feq => NirOp::Fneu,
        NirOp::Ieq => NirOp::Ine,
        NirOp::Fneu => NirOp::Feq,
        NirOp::Ine => NirOp::Ieq,
        _ => return refuse("an unsupported comparison (invert_comparison_if_needed)"),
    })
}

/// `is_minmax_compatible` (:519-556).
fn is_minmax_compatible(limit_op: NirOp, alu_op: NirOp, limit_rhs: bool) -> bool {
    let is_max = match limit_op {
        NirOp::Imin | NirOp::Fmin | NirOp::Umin => false,
        NirOp::Imax | NirOp::Fmax | NirOp::Umax => true,
        _ => return false,
    };
    if limit_op.info().input_types[0] != alu_op.info().input_types[0] {
        return false;
    }
    match alu_op {
        NirOp::Ilt | NirOp::Flt | NirOp::Ult => (!limit_rhs && !is_max) || (limit_rhs && is_max),
        NirOp::Ige | NirOp::Fge | NirOp::Uge => (!limit_rhs && is_max) || (limit_rhs && !is_max),
        _ => false,
    }
}

/// `nir_unsigned_upper_bound` (nir_range_analysis.c:2159-2180) of a
/// scalar that is no ALU result: a constant's value; an intrinsic, a
/// texture result or an undef has no bound an ES 2 shader gives
/// (`get_intrinsic_uub` lists none of its intrinsics); a phi's query is
/// not ported.
fn unsigned_upper_bound(sh: &Shader, s: Scalar) -> R<u32> {
    let bits = sh.def(s.0).bits as u32;
    match sh.instr(sh.def_instr(s.0)).kind {
        Kind::LoadConst { .. } => Ok(as_uint(const_value(sh, s), bits) as u32),
        Kind::Phi => refuse("the upper bound of a phi (nir_unsigned_upper_bound)"),
        Kind::Alu { .. } => refuse("the upper bound of an ALU result (nir_unsigned_upper_bound)"),
        Kind::Tex(n) if sh.tex(n).op == super::TexOp::TextureSamples => {
            refuse("the upper bound of texture_samples (nir_unsigned_upper_bound)")
        }
        _ => Ok(mask(bits) as u32),
    }
}

/// `try_find_limit` (:558-599).
fn try_find_limit(
    sh: &Shader,
    limit: Scalar,
    alu_op: NirOp,
    invert_cond: bool,
    term: &mut Terminator,
) -> R<Option<u64>> {
    let alu_op = invert_comparison_if_needed(alu_op, invert_cond)?;
    if let Some(limit_op) = alu_op_of(sh, limit) {
        if is_minmax_compatible(limit_op, alu_op, !term.induction_rhs) {
            for k in 0..2 {
                let src = chase_alu_src(sh, limit, k);
                if is_const(sh, src.0) {
                    term.exact_trip_count_unknown = true;
                    return Ok(Some(const_value(sh, src)));
                }
            }
        }
    } else if matches!(alu_op, NirOp::Ilt | NirOp::Ult) && sh.def(limit.0).bits <= 32 {
        let bits = sh.def(limit.0).bits as u32;
        let uub = unsigned_upper_bound(sh, limit)?;
        if alu_op == NirOp::Ilt && as_int(uub as u64, bits) < 0 {
            return Ok(None);
        }
        if uub != u32::MAX {
            term.exact_trip_count_unknown = true;
            return Ok(Some(as_uint(uub as u64, bits)));
        }
    }
    Ok(None)
}

fn alu_op_of(sh: &Shader, s: Scalar) -> Option<NirOp> {
    alu_op(sh, s.0)
}

/// `try_eval_const_alu` (:635-688): the scalar's value with `originals`
/// read as `replacements`; None when a source is not constant.
fn try_eval_const_alu(sh: &Shader, alu_s: Scalar, originals: &[Scalar], replacements: &[u64]) -> R<Option<u64>> {
    let i = sh.def_instr(alu_s.0);
    let Kind::Alu { op, .. } = sh.instr(i).kind else { return Ok(None) };
    let info = op.info();
    if info.output_size != 0 {
        return Ok(None);
    }
    let mut bit_size = 0u32;
    if AluType(info.output_type).size() == 0 {
        bit_size = sh.def(alu_s.0).bits as u32;
    } else {
        for k in 0..info.num_inputs as usize {
            if AluType(info.input_types[k]).size() == 0 {
                bit_size = sh.def(sh.src_def(sh.instr_src(i, k as u32))).bits as u32;
            }
        }
        if bit_size == 0 {
            bit_size = 32;
        }
    }
    let mut src = [0u64; 4];
    for k in 0..info.num_inputs as u32 {
        let s = chase_alu_src(sh, alu_s, k);
        if is_const(sh, s.0) {
            src[k as usize] = const_value(sh, s);
            continue;
        }
        if let Some(r) = originals.iter().position(|&o| o == s) {
            src[k as usize] = replacements[r];
        } else {
            match (alu_op(sh, s.0), try_eval_const_alu(sh, s, originals, replacements)?) {
                (Some(_), Some(v)) => src[k as usize] = v,
                _ => return Ok(None),
            }
        }
    }
    Ok(Some(eval(op, bit_size, &src[..info.num_inputs as usize])?))
}

/// `get_iteration` (:720-805).
fn get_iteration(cond_op: NirOp, initial: u64, step: u64, limit: u64, invert_cond: bool, bits: u32) -> R<i32> {
    let mut iter_bits = bits;
    let iter = match invert_comparison_if_needed(cond_op, invert_cond)? {
        NirOp::Ine => return Ok(if step == 0 { -1 } else { 1 }),
        NirOp::Ige | NirOp::Ilt | NirOp::Ieq => {
            let span = eval(NirOp::Isub, bits, &[limit, initial])?;
            eval(NirOp::Idiv, bits, &[span, step])?
        }
        NirOp::Uge | NirOp::Ult => {
            let span = eval(NirOp::Isub, bits, &[limit, initial])?;
            eval(NirOp::Udiv, bits, &[span, step])?
        }
        NirOp::Fneu => {
            let span = eval(NirOp::Fadd, bits, &[initial, step])?;
            let eq = eval(NirOp::Feq, bits, &[initial, span])?;
            return Ok(if as_bool(eq) { -1 } else { 1 });
        }
        NirOp::Fge | NirOp::Flt | NirOp::Feq => {
            let span = eval(NirOp::Fsub, bits, &[limit, initial])?;
            let q = eval(NirOp::Fdiv, bits, &[span, step])?;
            iter_bits = 64;
            eval(NirOp::F2i64, bits, &[q])?
        }
        _ => return Ok(-1),
    };
    let u = as_uint(iter, iter_bits);
    let max = mask(iter_bits) >> 1;
    Ok(if u > max { -1 } else { u as i32 })
}

/// What `calculate_iterations` and its helpers read of one terminator:
/// the induction variable's basis and the limit's scalar (the two values
/// the condition is evaluated with), their values, the step, the step's
/// ALU instruction, the condition and its comparison.
struct Induction {
    basis: Scalar,
    limit_basis: Scalar,
    initial: u64,
    step: u64,
    limit: u64,
    alu: InstrId,
    cond: Scalar,
    alu_op: NirOp,
    limit_rhs: bool,
    invert_cond: bool,
}

/// `get_iteration_empirical` (:807-844).
fn get_iteration_empirical(sh: &Shader, ind: &Induction) -> R<i32> {
    let incr = (sh.instr(ind.alu).def, ind.basis.1);
    let original = [ind.basis, ind.limit_basis];
    let mut replacement = [ind.initial, ind.limit];
    let mut iter_count = 0i32;
    while iter_count <= MAX_UNROLL_ITERATIONS as i32 {
        let Some(result) = try_eval_const_alu(sh, ind.cond, &original, &replacement)? else { return Ok(-1) };
        let cond_succ = if ind.invert_cond { !as_bool(result) } else { as_bool(result) };
        if cond_succ {
            return Ok(iter_count);
        }
        iter_count += 1;
        let Some(r) = try_eval_const_alu(sh, incr, &original, &replacement)? else {
            return refuse("an increment that does not fold (get_iteration_empirical)");
        };
        replacement[0] = r;
    }
    Ok(-1)
}

/// `nir_const_value_for_float` / `_for_int` of an iteration count.
fn value_for(iter: i32, bits: u32, float: bool) -> R<u64> {
    if !float {
        return Ok(as_uint(iter as i64 as u64, bits));
    }
    Ok(match bits {
        16 => eval(NirOp::F2f16, 32, &[(iter as f32).to_bits() as u64])?,
        32 => (iter as f32).to_bits() as u64,
        64 => (iter as f64).to_bits(),
        _ => return refuse("a float induction variable of an unexpected size"),
    })
}

/// `test_iterations` (:864-911) of `iter` iterations.
fn test_iterations(iter: i32, ind: &Induction, bits: u32, float: bool) -> R<bool> {
    let iter_src = value_for(iter, bits, float)?;
    let (mul_op, add_op) = if float { (NirOp::Fmul, NirOp::Fadd) } else { (NirOp::Imul, NirOp::Iadd) };
    let mul = eval(mul_op, bits, &[iter_src, ind.step])?;
    let add = eval(add_op, bits, &[mul, ind.initial])?;
    let srcs = if ind.limit_rhs { [add, ind.limit] } else { [ind.limit, add] };
    let r = as_bool(eval(ind.alu_op, bits, &srcs)?);
    Ok(if ind.invert_cond { !r } else { r })
}

/// `calculate_iterations` (:913-1045).
fn calculate_iterations(sh: &Shader, ind: &Induction) -> R<i32> {
    let Kind::Alu { op: step_op, .. } = sh.instr(ind.alu).kind else { unreachable!("an ALU step") };
    let float = AluType(step_op.info().output_type).base() == AluType::FLOAT;
    let mut trip_offset = 0;
    let ci = sh.def_instr(ind.cond.0);
    let ad = sh.instr(ind.alu).def;
    if sh.src_def(sh.instr_src(ci, 0)) == ad || sh.src_def(sh.instr_src(ci, 1)) == ad {
        trip_offset = 1;
    }
    let bits = sh.def(sh.src_def(sh.instr_src(ind.alu, 0))).bits as u32;
    /* will_break_on_first_iteration (:846-862) */
    let Some(first) = try_eval_const_alu(sh, ind.cond, &[ind.basis, ind.limit_basis], &[ind.initial, ind.limit])?
    else {
        return refuse("a terminator that does not fold on the first iteration (will_break_on_first_iteration)");
    };
    if if ind.invert_cond { !as_bool(first) } else { as_bool(first) } {
        return Ok(0);
    }
    let iter_int = match step_op {
        NirOp::Iadd | NirOp::Fadd => {
            get_iteration(ind.alu_op, ind.initial, ind.step, ind.limit, ind.invert_cond, bits)?
        }
        NirOp::Fmul => return Ok(-1),
        NirOp::Imul | NirOp::Ishl | NirOp::Ishr | NirOp::Ushr => return get_iteration_empirical(sh, ind),
        _ => unreachable!("an induction step"),
    };
    if iter_int < 0 {
        return Ok(-1);
    }
    let actual = invert_comparison_if_needed(ind.alu_op, ind.invert_cond)?;
    if matches!(actual, NirOp::Ine | NirOp::Fneu) {
        return Ok(iter_int);
    }
    for bias in -1..=1 {
        let iter_bias = iter_int + bias;
        if iter_bias < 1 {
            continue;
        }
        if test_iterations(iter_bias, ind, bits, float)? {
            return Ok(iter_bias - trip_offset);
        }
    }
    Ok(-1)
}

/// `get_induction_and_limit_vars` (:1047-1072).
fn get_induction_and_limit_vars(sh: &Shader, st: &State, cond: Scalar) -> Option<(Scalar, Scalar, bool)> {
    let lhs = chase_alu_src(sh, cond, 0);
    let rhs = chase_alu_src(sh, cond, 1);
    if st.loop_var(lhs.0).is_some() {
        Some((lhs, rhs, true))
    } else if st.loop_var(rhs.0).is_some() {
        Some((rhs, lhs, false))
    } else {
        None
    }
}

/// `nir_is_terminator_condition_with_two_inputs` (nir_loop_analyze.h:96-105).
fn is_two_input_terminator(sh: &Shader, s: Scalar) -> bool {
    alu_op(sh, s.0).is_some_and(|op| is_comparison(op) && op.info().num_inputs == 2)
}

/// `nir_is_supported_terminator_condition` (nir_loop_analyze.h:107-118).
fn is_supported_terminator_condition(sh: &Shader, s: Scalar) -> bool {
    let Some(op) = alu_op(sh, s.0) else { return false };
    is_comparison(op)
        && (op.info().num_inputs == 2 || (op == NirOp::Inot && is_two_input_terminator(sh, chase_alu_src(sh, s, 0))))
}

/// A terminator's comparison, its induction variable and its limit, and
/// whether the limit is the comparison's right-hand side.
type Found = (Scalar, Scalar, Scalar, bool);

/// `try_find_trip_count_vars_in_logical_op` (:1074-1130): the
/// comparison, induction and limit found inside an `iand`/`ior`.
fn try_find_trip_count_vars_in_logical_op(sh: &Shader, st: &State, cond: Scalar) -> Option<Found> {
    let op = alu_op(sh, cond.0)?;
    let exit_loop_on_false = op == NirOp::Ieq || op == NirOp::Inot;
    let mut logical_op = if exit_loop_on_false { chase_alu_src(sh, cond, 0) } else { cond };
    if op == NirOp::Ieq {
        let mut zero = chase_alu_src(sh, cond, 1);
        if alu_op(sh, logical_op.0).is_none() || !is_const(sh, zero.0) {
            core::mem::swap(&mut zero, &mut logical_op);
            if !is_const(sh, zero.0) {
                return None;
            }
        }
        if as_uint(const_value(sh, zero), sh.def(zero.0).bits as u32) != 0 {
            return None;
        }
    }
    let lop = alu_op(sh, logical_op.0)?;
    if (exit_loop_on_false && lop != NirOp::Iand) || (!exit_loop_on_false && lop != NirOp::Ior) {
        return None;
    }
    let mut found: Option<Found> = None;
    for k in 0..2 {
        let src = chase_alu_src(sh, logical_op, k);
        if is_two_input_terminator(sh, src) {
            if let Some((ind, limit, limit_rhs)) = get_induction_and_limit_vars(sh, st, src) {
                found = Some((src, ind, limit, limit_rhs));
                if is_const(sh, limit.0) {
                    return found;
                }
            }
        }
    }
    found
}

/// `find_trip_count` (:1132-1349).
fn find_trip_count(sh: &Shader, st: &mut State) -> R<()> {
    let mut trip_count_known = true;
    let mut guessed_trip_count = false;
    let mut limiting = usize::MAX;
    let mut max_trip_count: i32 = -1;
    for t in st.info.first..st.info.first + st.info.count {
        let mut term = st.an.terms[t];
        let mut cond: Scalar = (if_condition(sh, term.nif), 0);
        let Some(mut alu_op) = alu_op(sh, cond.0) else {
            trip_count_known = false;
            term.exact_trip_count_unknown = true;
            st.an.terms.as_mut_slice()[t] = term;
            continue;
        };
        let mut invert_cond = term.continue_from_then;
        let mut basic: Option<(Scalar, Scalar, bool)> = None;
        if matches!(alu_op, NirOp::Inot | NirOp::Ieq | NirOp::Ior) {
            if let Some((c, ind, limit, limit_rhs)) = try_find_trip_count_vars_in_logical_op(sh, st, cond) {
                if alu_op == NirOp::Inot || alu_op == NirOp::Ieq {
                    invert_cond = !invert_cond;
                }
                cond = c;
                alu_op = alu_op_of(sh, cond).unwrap_or(alu_op);
                trip_count_known = false;
                term.conditional_instr = sh.def_instr(cond.0);
                term.exact_trip_count_unknown = true;
                basic = Some((ind, limit, limit_rhs));
            }
        }
        if basic.is_none() && is_supported_terminator_condition(sh, cond) {
            if alu_op == NirOp::Inot {
                cond = chase_alu_src(sh, cond, 0);
                alu_op = alu_op_of(sh, cond).unwrap_or(alu_op);
                invert_cond = !invert_cond;
            }
            basic = get_induction_and_limit_vars(sh, st, cond);
        }
        let Some((mut basic_ind, limit, limit_rhs)) = basic else {
            trip_count_known = false;
            term.exact_trip_count_unknown = true;
            st.an.terms.as_mut_slice()[t] = term;
            continue;
        };
        term.induction_rhs = !limit_rhs;
        let mut terminator_ind: Option<Scalar> = None;
        let limit_val = if is_const(sh, limit.0) {
            const_value(sh, limit)
        } else {
            trip_count_known = false;
            match try_find_limit(sh, limit, alu_op, invert_cond, &mut term)? {
                Some(v) => v,
                None => {
                    terminator_ind = Some(basic_ind);
                    let guessed = guess_loop_limit(sh, st, &mut basic_ind);
                    if guessed == 0 {
                        term.exact_trip_count_unknown = true;
                        st.an.terms.as_mut_slice()[t] = term;
                        continue;
                    }
                    guessed_trip_count = true;
                    as_uint(guessed as u64, sh.def(basic_ind.0).bits as u32)
                }
            }
        };
        let Some(lv) = st.loop_var(basic_ind.0) else { unreachable!("an induction variable") };
        term.init = lv.init;
        let initial_s: Scalar = (lv.init, basic_ind.1);
        let (step_alu, uk) = lv.update;
        let us = sh.instr_src(step_alu, uk);
        let alu_s: Scalar = (sh.src_def(us), sh.src(us).swizzle[basic_ind.1 as usize]);
        let Kind::Alu { op: step_op, .. } = sh.instr(step_alu).kind else { unreachable!("an ALU step") };
        let mut can_find_max_trip_count = step_op == NirOp::Iadd
            && ((alu_op == NirOp::Uge && !invert_cond && limit_rhs)
                || (alu_op == NirOp::Ult && !invert_cond && !limit_rhs));
        if can_find_max_trip_count && is_const(sh, alu_s.0) {
            let bits = sh.def(alu_s.0).bits as u32;
            let max_step = mask(bits).wrapping_sub(as_uint(limit_val, bits)).wrapping_add(if alu_op == NirOp::Uge {
                1
            } else {
                0
            });
            can_find_max_trip_count &= as_uint(const_value(sh, alu_s), bits) <= max_step;
        }
        if (!is_const(sh, initial_s.0) && !can_find_max_trip_count) || !is_const(sh, alu_s.0) {
            trip_count_known = false;
            term.exact_trip_count_unknown = true;
            st.an.terms.as_mut_slice()[t] = term;
            continue;
        }
        let initial_val = if is_const(sh, initial_s.0) {
            const_value(sh, initial_s)
        } else {
            trip_count_known = false;
            term.exact_trip_count_unknown = true;
            0
        };
        let step_val = const_value(sh, alu_s);
        let ibits = sh.def(basic_ind.0).bits as u32;
        let iterations = if guessed_trip_count && terminator_ind.map(|s| s.0) != Some(basic_ind.0) {
            if step_op != NirOp::Iadd || as_int(step_val, ibits) <= 0 || as_int(initial_val, ibits) < 0 {
                -1
            } else {
                get_iteration(NirOp::Ilt, initial_val, step_val, limit_val, false, ibits)?
            }
        } else {
            calculate_iterations(
                sh,
                &Induction {
                    basis: (lv.basis, basic_ind.1),
                    limit_basis: limit,
                    initial: initial_val,
                    step: step_val,
                    limit: limit_val,
                    alu: step_alu,
                    cond,
                    alu_op,
                    limit_rhs,
                    invert_cond,
                },
            )?
        };
        if iterations == -1 {
            trip_count_known = false;
            guessed_trip_count = false;
            term.exact_trip_count_unknown = true;
            st.an.terms.as_mut_slice()[t] = term;
            continue;
        }
        if guessed_trip_count {
            guessed_trip_count = false;
            term.exact_trip_count_unknown = true;
            if st.info.guessed_trip_count == 0 || st.info.guessed_trip_count > iterations as u32 {
                st.info.guessed_trip_count = iterations as u32;
            }
            st.an.terms.as_mut_slice()[t] = term;
            continue;
        }
        st.an.terms.as_mut_slice()[t] = term;
        if max_trip_count == -1 || iterations < max_trip_count {
            max_trip_count = iterations;
            limiting = t;
        }
    }
    st.info.exact_trip_count_known = trip_count_known;
    if max_trip_count > -1 {
        st.info.max_trip_count = max_trip_count as u32;
    }
    st.info.limiting = limiting;
    Ok(())
}

fn if_condition(sh: &Shader, nif: CfId) -> DefId {
    super::opt_loop::if_condition(sh, nif)
}

/// `force_unroll_array_access` (:1351-1372) with panfrost's mask and
/// `force_unroll_sampler_indirect`.
fn force_unroll_array_access(sh: &Shader, st: &State, deref: InstrId, contains_sampler: bool) -> bool {
    let (size, _) = find_array_access_via_induction(sh, st, deref);
    if size == 0 {
        return false;
    }
    let Kind::Deref(dr) = sh.instr(deref).kind else { return false };
    let must_be = |m: u32| dr.modes & !m == 0;
    if size >= st.info.max_trip_count
        && must_be(mode::SHADER_IN | mode::SHADER_OUT | mode::SHADER_TEMP | mode::FUNCTION_TEMP)
    {
        return true;
    }
    must_be(INDIRECT_MASK) || contains_sampler
}

/// `force_unroll_heuristics` (:1374-1415).
fn force_unroll_heuristics(sh: &Shader, st: &State, block: BlockId) -> bool {
    for i in sh.block_instrs(block) {
        if let Kind::Tex(_) = sh.instr(i).kind {
            if let Some(s) = sh.instr_srcs(i).find(|&s| sh.src(s).tex_src_type == TexSrcType::SamplerDeref) {
                let d = sh.def_instr(sh.src_def(s));
                if force_unroll_array_access(sh, st, d, true) {
                    return true;
                }
            }
        }
        let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { continue };
        if matches!(op, NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref) {
            if let Some(d) = deref_src(sh, i, 0) {
                if force_unroll_array_access(sh, st, d, false) {
                    return true;
                }
            }
        }
    }
    false
}

/// `gather_constant_fold_info` (:1417-1446).
fn gather_constant_fold_info(sh: &mut Shader, st: &State, i: InstrId) {
    let lp = st.info.lp;
    sh.instr_mut(i).pass_flags = 0;
    if matches!(sh.instr(i).kind, Kind::Phi) && sh.instr(i).block == loop_first_block(sh, lp) {
        if let Some(v) = st.loop_var(sh.instr(i).def) {
            let ud = sh.src_def(sh.instr_src(v.update.0, v.update.1));
            sh.instr_mut(i).pass_flags = (is_const(sh, v.init) && is_const(sh, ud)) as u8;
        }
    }
    let Kind::Alu { op, .. } = sh.instr(i).kind else { return };
    for k in 0..op.info().num_inputs as u32 {
        let d = sh.src_def(sh.instr_src(i, k));
        if !is_const(sh, d) && !is_const_after_unrolling(sh, lp, d) {
            return;
        }
    }
    sh.instr_mut(i).pass_flags = 1;
}

/// `gather_unroll_heuristic_info` (:1448-1477).
fn gather_unroll_heuristic_info(sh: &mut Shader, st: &mut State) -> R<()> {
    let lp = st.info.lp;
    st.info.flattens_all_control_flow = st.info.exact_trip_count_known;
    let last = sh.cf_tree_last(lp);
    let mut b = sh.cf_tree_first(lp);
    loop {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            gather_constant_fold_info(sh, st, i);
            st.info.instr_cost += instr_cost(sh, lp, i)?;
            i = sh.instr_next(i);
        }
        let nif = sh.block_following_if(b);
        if !nif.is_none() {
            st.info.flattens_all_control_flow &= is_const_after_unrolling(sh, lp, if_condition(sh, nif));
        }
        if !st.info.force_unroll && force_unroll_heuristics(sh, st, b) {
            st.info.force_unroll = true;
        }
        if b == last {
            break;
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(())
}

/// `get_loop_info` (:1479-1504).
fn get_loop_info<'a>(sh: &mut Shader<'_, 'a>, st: &mut State<'_, 'a>) -> R<()> {
    if !find_loop_terminators(sh, st)? {
        /* the terminators found stay in the arena, out of the list */
        st.info.count = 0;
        return Ok(());
    }
    if !compute_induction_information(sh, st)? {
        return Ok(());
    }
    find_trip_count(sh, st)?;
    gather_unroll_heuristic_info(sh, st)
}

/// `process_loops` (:1517-1557): inner loops first.
fn process_loops<'a>(sh: &mut Shader<'_, 'a>, an: &mut Analysis<'a>, c: CfId) -> R<()> {
    match sh.cf(c).kind {
        CfKind::Block(_) => return Ok(()),
        CfKind::If { then_list, else_list, .. } => {
            for l in [then_list, else_list] {
                let mut n = l.first;
                while !n.is_none() {
                    process_loops(sh, an, n)?;
                    n = sh.cf(n).next;
                }
            }
            return Ok(());
        }
        CfKind::Loop { body, cont, .. } => {
            if !cont.first.is_none() {
                return refuse("a loop with a continue construct");
            }
            let mut n = body.first;
            while !n.is_none() {
                process_loops(sh, an, n)?;
                n = sh.cf(n).next;
            }
        }
    }
    let info = LoopInfo {
        lp: c,
        instr_cost: 0,
        guessed_trip_count: 0,
        max_trip_count: 0,
        exact_trip_count_known: false,
        force_unroll: false,
        flattens_all_control_flow: false,
        complex_loop: false,
        limiting: usize::MAX,
        first: an.terms.len(),
        count: 0,
    };
    let mut st = State { an, info };
    get_loop_info(sh, &mut st)?;
    let info = st.info;
    an.infos.push(sh.arena, info).map_err(oos)?;
    Ok(())
}

/// `nir_loop_analyze_impl` (:1559-1580): every instruction's `pass_flags`
/// cleared, then each loop analysed.
pub fn loop_analyze<'a>(sh: &mut Shader<'_, 'a>) -> R<Analysis<'a>> {
    sh.imp.valid_metadata &= !super::metadata::BLOCK_INDEX;
    sh.index_blocks();
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            sh.instr_mut(i).pass_flags = 0;
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }
    let mut an = Analysis { infos: AVec::new(), terms: AVec::new(), ivars: AVec::new() };
    let mut c = sh.imp.body.first;
    while !c.is_none() {
        process_loops(sh, &mut an, c)?;
        c = sh.cf(c).next;
    }
    Ok(an)
}
