// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Valve Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_divergence_analysis.c
// Upstream-Copyright: Copyright (C) 2018 Valve Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_custom_divergence_analysis(shader, nir_divergence_vertex)`: which
//! defs of a vertex shader may differ between the vertices of one
//! primitive. `nir_opt_varyings` runs it on the producer before it links
//! a fragment shader (nir_opt_varyings.c:6019-6026): a varying whose value
//! is the same in every vertex (not divergent) may become flat.
//!
//! The port walks the control flow as Mesa does (`visit_cf_list`,
//! `visit_if`, `visit_loop`, the three kinds of phi, the divergent
//! continue and break of a loop, the walk of a loop body until its header
//! phis change no more) and sets `nir_def::divergent`,
//! `nir_def::loop_invariant`, `nir_block::divergent` and the loop's
//! `divergent_break` and `divergent_continue`. It covers the instructions
//! a vertex shader has at the link; another is refused by name. Panfrost
//! adds no divergence options outside compute (bifrost_compile.h:157-160),
//! so the options are `nir_divergence_vertex` alone.

use super::lower_system_values::{intrinsic_from_system_value, SYSTEM_VALUE_INSTANCE_ID};
use super::opt_loop::{block_cf_tree_prev, loop_first_block};
use super::opt_sink::intrinsic_can_reorder;
use super::{
    mode, BlockId, CfId, CfKind, CfList, DefId, DerefType, InstrId, JumpKind, Kind, NirIndex, NirIntrinsic, PassError,
    Shader, SrcId, Stage, TexSrcType,
};

type R<T> = Result<T, PassError>;

const PASS: &str = "nir_divergence_analysis";

/// `ACCESS_SKIP_HELPERS` (shader_enums.h:1220).
const ACCESS_SKIP_HELPERS: i32 = 1 << 17;

/// `SYSTEM_VALUE_INSTANCE_INDEX` (shader_enums.h:733), the value after
/// `SYSTEM_VALUE_INSTANCE_ID`.
const SYSTEM_VALUE_INSTANCE_INDEX: i32 = SYSTEM_VALUE_INSTANCE_ID + 1;

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

/// `struct divergence_state` (:41-65) without the fields every visit
/// here reads the same (the stage, the shader, the options). `lp` is
/// `NONE` outside a loop.
#[derive(Clone, Copy)]
struct State {
    lp: CfId,
    loop_all_invariant: bool,
    /// True if some active invocations might take a different
    /// control-flow path.
    divergent_cf: bool,
    /// True if a divergent continue happened since the loop header.
    divergent_loop_continue: bool,
    /// True if a divergent break happened since the loop header.
    divergent_loop_break: bool,
    /// True if we visit the block for the first time.
    first_visit: bool,
    /// True if we visit a block that is dominated by a loop with a
    /// divergent break.
    consider_loop_invariance: bool,
}

/// `nir_custom_divergence_analysis` (:1702-1710) with
/// `nir_divergence_vertex` on the vertex shader `sh`, through
/// `nir_divergence_analysis_impl` (:1663-1687): it requires the block
/// indices (:1666), walks the body and leaves every metadata but the
/// divergence (`nir_progress(true, impl, ~nir_metadata_divergence)`).
pub fn vertex_divergence(sh: &mut Shader) -> R<()> {
    if sh.stage != Stage::Vertex {
        return refuse("a stage other than the vertex shader");
    }
    sh.index_blocks();
    let mut st = State {
        lp: CfId::NONE,
        loop_all_invariant: false,
        divergent_cf: false,
        divergent_loop_continue: false,
        divergent_loop_break: false,
        first_visit: true,
        consider_loop_invariance: false,
    };
    let body = sh.imp.body;
    visit_cf_list(sh, body, &mut st)?;
    sh.progress(true, !super::metadata::DIVERGENCE);
    Ok(())
}

/// `nir_def_is_divergent_at_use_block` (:70-107): a def is divergent at
/// a use outside a loop it is computed in when that loop has a divergent
/// break and the def is not loop-invariant.
pub fn def_is_divergent_at_use_block(sh: &Shader, d: DefId, block: BlockId) -> bool {
    if sh.def(d).divergent {
        return true;
    }
    let use_node = sh.cf(sh.block(block).cf).parent;
    let mut def_node = sh.cf(sh.block(sh.def_block(d)).cf).parent;
    /* Short-cut the common case. */
    if def_node == use_node {
        return false;
    }
    /* If the source was computed in a divergent loop, and is not
     * loop-invariant, then it must also be considered divergent. */
    let mut loop_invariant = sh.def(d).loop_invariant;
    while !def_node.is_none() {
        if let CfKind::Loop { divergent_break, .. } = sh.cf(def_node).kind {
            /* Check whether the use is inside this loop. */
            let mut node = use_node;
            while !node.is_none() {
                if node == def_node {
                    return false;
                }
                node = sh.cf(node).parent;
            }
            /* Because the use is outside of this loop, it is divergent. */
            if divergent_break && !loop_invariant {
                return true;
            }
            /* For outer loops, consider this variable not loop invariant. */
            loop_invariant = false;
        }
        def_node = sh.cf(def_node).parent;
    }
    false
}

/// `nir_src_is_divergent` (nir.h:1223-1227).
pub fn src_is_divergent(sh: &Shader, s: SrcId) -> bool {
    def_is_divergent_at_use_block(sh, sh.src_def(s), sh.src_block(s))
}

/// `src_divergent` (:109-116).
fn src_divergent(sh: &Shader, s: SrcId, st: &State) -> bool {
    if !st.consider_loop_invariance {
        return sh.def(sh.src_def(s)).divergent;
    }
    src_is_divergent(sh, s)
}

/// `src_invariant` (:118-136), the block indices valid.
fn src_invariant(sh: &Shader, s: SrcId, lp: CfId) -> bool {
    let d = sh.src_def(s);
    let first_block = loop_first_block(sh, lp);
    /* Invariant if SSA is defined before the current loop. */
    if sh.block(sh.def_block(d)).index < sh.block(first_block).index {
        return true;
    }
    if !sh.def(d).loop_invariant {
        return false;
    }
    /* The value might be defined in a nested loop. */
    let mut cf = sh.cf(sh.block(sh.def_block(d)).cf).parent;
    while !cf.is_none() && !matches!(sh.cf(cf).kind, CfKind::Loop { .. }) {
        cf = sh.cf(cf).parent;
    }
    cf == lp
}

/// `nir_foreach_src(instr, src_invariant, loop)`: every source of `i`.
fn srcs_invariant(sh: &Shader, i: InstrId, lp: CfId) -> bool {
    sh.instr_srcs(i).all(|s| src_invariant(sh, s, lp))
}

/// `visit_alu` (:138-162). `nir_divergence_uniform_local_invocation_id_z`
/// is not among the options.
fn visit_alu(sh: &mut Shader, i: InstrId, op: super::NirOp, st: &State) -> bool {
    let d = sh.instr(i).def;
    if sh.def(d).divergent {
        return false;
    }
    for n in 0..op.info().num_inputs as u32 {
        if src_divergent(sh, sh.instr_src(i, n), st) {
            sh.def_mut(d).divergent = true;
            return true;
        }
    }
    false
}

/// `visit_intrinsic` (:179-1132), the intrinsics a vertex shader has at
/// the link; another is refused by name.
fn visit_intrinsic(sh: &mut Shader, i: InstrId, op: NirIntrinsic, st: &State) -> R<bool> {
    let d = sh.instr(i).def;
    /* :182-183: an intrinsic without a def */
    if d.is_none() {
        return Ok(false);
    }
    if sh.def(d).divergent {
        return Ok(false);
    }
    let mut is_divergent = intrinsic_divergent(sh, i, op, st)?;
    /* :1119-1120 */
    if sh.index(i, NirIndex::Access).is_some_and(|a| a & ACCESS_SKIP_HELPERS != 0) {
        is_divergent = true;
    }
    /* :1121-1128: ACCESS_SMEM_AMD changes nothing with nir_divergence_vertex */
    sh.def_mut(d).divergent = is_divergent;
    Ok(is_divergent)
}

/// The switch of `visit_intrinsic` (:190-1117) on `op`, the intrinsics a
/// vertex shader has at the link and the system values it reads; `i` is
/// `NONE` for the fake instruction `nir_variable_is_uniform` makes for a
/// system value (:1206-1229), which has no source.
fn intrinsic_divergent(sh: &Shader, i: InstrId, op: NirIntrinsic, st: &State) -> R<bool> {
    Ok(match op {
        /* :452-470: divergent in a vertex shader (the stage is neither the
         * fragment shader nor tessellation evaluation) */
        NirIntrinsic::LoadInput => true,
        /* :556-558: the same in every vertex of a primitive */
        NirIntrinsic::LoadInstanceId => false,
        /* :665-683: no nir_divergence_uniform_load_tears, so the load does
         * not tear; divergent when a source is */
        NirIntrinsic::LoadDeref => {
            let num_srcs = op.info().src_components.len() as u32;
            (0..num_srcs).any(|n| src_divergent(sh, sh.instr_src(i, n), st))
        }
        /* :905-1105 */
        NirIntrinsic::LoadVertexId => true,
        _ => return refuse(op.name()),
    })
}

/// `visit_tex` (:1134-1180). The sparse residency ops are not in ES.
fn visit_tex(sh: &mut Shader, i: InstrId, n: u32, st: &State) -> bool {
    let d = sh.instr(i).def;
    if sh.def(d).divergent {
        return false;
    }
    let t = *sh.tex(n);
    let mut is_divergent = false;
    for k in 0..sh.instr_num_srcs(i) {
        let s = sh.instr_src(i, k);
        let src = src_divergent(sh, s, st);
        match sh.src(s).tex_src_type {
            TexSrcType::SamplerDeref | TexSrcType::SamplerHandle | TexSrcType::SamplerOffset => {
                is_divergent |= src && t.sampler_non_uniform;
            }
            TexSrcType::TextureDeref | TexSrcType::TextureHandle | TexSrcType::TextureOffset => {
                is_divergent |= src && t.texture_non_uniform;
            }
            TexSrcType::Offset => {
                sh.tex_mut(n).offset_non_uniform = src;
                is_divergent |= src;
            }
            _ => is_divergent |= src,
        }
    }
    /* If the texture instruction skips helpers, that may add divergence
     * even if none of the sources of the texture op diverge. */
    if t.skip_helpers {
        is_divergent = true;
    }
    sh.def_mut(d).divergent = is_divergent;
    is_divergent
}

/// `nir_variable_mode_is_uniform` (:1188-1197), the modes of ES 2 shaders.
fn variable_mode_is_uniform(m: u32) -> bool {
    m & !(mode::UNIFORM | mode::MEM_UBO) == 0
}

/// `visit_deref` (:1253-1287) with `nir_variable_is_uniform`
/// (:1199-1251) of a vertex shader: the stage exceptions there are of
/// the fragment shader and tessellation, so a variable of a mode that is
/// not uniform is divergent. A system value takes the divergence of the
/// intrinsic that loads it (:1206-1229).
fn visit_deref(sh: &mut Shader, i: InstrId, st: &State) -> R<bool> {
    let d = sh.instr(i).def;
    if sh.def(d).divergent {
        return Ok(false);
    }
    let Kind::Deref(dr) = sh.instr(i).kind else { unreachable!("a deref") };
    let is_divergent = match dr.deref_type {
        DerefType::Var => {
            let m = sh.var(dr.var).mode;
            if variable_mode_is_uniform(m) {
                false
            } else if m == mode::SYSTEM_VALUE {
                /* There is not trivially an intrinsic for INSTANCE_INDEX;
                 * it is treated as load_instance_id. */
                let location = sh.var(dr.var).location;
                let op = if location == SYSTEM_VALUE_INSTANCE_INDEX {
                    NirIntrinsic::LoadInstanceId
                } else {
                    match intrinsic_from_system_value(location) {
                        Some(op) => op,
                        None => return refuse("a system value whose load intrinsic is not in the generated table"),
                    }
                };
                intrinsic_divergent(sh, InstrId::NONE, op, st)?
            } else {
                true
            }
        }
        DerefType::Array | DerefType::PtrAsArray => {
            src_divergent(sh, sh.instr_src(i, 1), st) || src_divergent(sh, sh.instr_src(i, 0), st)
        }
        DerefType::Struct(_) | DerefType::ArrayWildcard => src_divergent(sh, sh.instr_src(i, 0), st),
        DerefType::Cast => return refuse("a deref cast"),
    };
    sh.def_mut(d).divergent = is_divergent;
    Ok(is_divergent)
}

/// `visit_jump` (:1289-1318).
fn visit_jump(kind: JumpKind, st: &mut State) -> R<bool> {
    match kind {
        JumpKind::Continue => {
            if st.divergent_loop_continue {
                return Ok(false);
            }
            if st.divergent_cf {
                st.divergent_loop_continue = true;
            }
            Ok(st.divergent_loop_continue)
        }
        JumpKind::Break => {
            if st.divergent_loop_break {
                return Ok(false);
            }
            if st.divergent_cf {
                st.divergent_loop_break = true;
            }
            Ok(st.divergent_loop_break)
        }
        /* This totally kills invocations so it doesn't add divergence */
        JumpKind::Halt | JumpKind::Abort => Ok(false),
        /* UNREACHABLE in Mesa */
        JumpKind::Return => refuse("a return instruction"),
        JumpKind::Goto | JumpKind::GotoIf => refuse("a goto instruction"),
    }
}

/// `instr_is_loop_invariant` (:1328-1354) of an instruction with a def
/// that is not a phi.
fn instr_is_loop_invariant(sh: &Shader, i: InstrId, st: &State) -> R<bool> {
    if st.lp.is_none() {
        return Ok(false);
    }
    Ok(match sh.instr(i).kind {
        Kind::LoadConst { .. } | Kind::Undef | Kind::Jump { .. } => true,
        Kind::Intrinsic { .. } => intrinsic_can_reorder(sh, i)? && srcs_invariant(sh, i, st.lp),
        Kind::Alu { .. } | Kind::Deref(_) | Kind::Tex(_) => srcs_invariant(sh, i, st.lp),
        Kind::Phi => unreachable!("a phi is visited with its control flow"),
    })
}

/// `update_instr_divergence` (:1356-1380).
fn update_instr_divergence(sh: &mut Shader, i: InstrId, st: &State) -> R<bool> {
    match sh.instr(i).kind {
        Kind::Alu { op, .. } => Ok(visit_alu(sh, i, op, st)),
        Kind::Intrinsic { op, .. } => visit_intrinsic(sh, i, op, st),
        Kind::Tex(n) => Ok(visit_tex(sh, i, n, st)),
        /* visit_def (:1182-1186) */
        Kind::LoadConst { .. } | Kind::Undef => Ok(false),
        Kind::Deref(_) => visit_deref(sh, i, st),
        Kind::Jump { .. } | Kind::Phi => unreachable!("visit_block handles jumps and skips phis"),
    }
}

/// `visit_block` (:1382-1410).
fn visit_block(sh: &mut Shader, b: BlockId, st: &mut State) -> R<bool> {
    let mut has_changed = false;
    let mut i = sh.block_first_instr(b);
    while !i.is_none() {
        let kind = sh.instr(i).kind;
        /* phis are handled when processing the branches */
        if !matches!(kind, Kind::Phi) {
            let d = sh.instr(i).def;
            /* nir_foreach_def: only an instruction with a def is marked;
             * the invariance of one without is computed for nothing */
            if st.first_visit && !d.is_none() {
                let invariant = st.loop_all_invariant || instr_is_loop_invariant(sh, i, st)?;
                let def = sh.def_mut(d);
                def.divergent = false;
                def.loop_invariant = invariant;
            }
            if let Kind::Jump { kind, .. } = kind {
                has_changed |= visit_jump(kind, st)?;
            } else {
                has_changed |= update_instr_divergence(sh, i, st)?;
            }
        }
        i = sh.instr_next(i);
    }
    if st.divergent_cf != sh.block(b).divergent {
        sh.block_mut(b).divergent = st.divergent_cf;
        has_changed = true;
    }
    Ok(has_changed)
}

/// The phis at the top of `b` (`nir_foreach_phi`), visited by `f`.
fn foreach_phi(sh: &mut Shader, b: BlockId, f: &mut dyn FnMut(&mut Shader, InstrId)) {
    let mut i = sh.block_first_instr(b);
    while !i.is_none() && matches!(sh.instr(i).kind, Kind::Phi) {
        f(sh, i);
        i = sh.instr_next(i);
    }
}

/// `nir_src_is_undef`.
fn src_is_undef(sh: &Shader, s: SrcId) -> bool {
    matches!(sh.instr(sh.def_instr(sh.src_def(s))).kind, Kind::Undef)
}

/// `visit_if_merge_phi` (:1412-1441), a gamma phi: divergent if the
/// branch condition or any of the source values is divergent.
fn visit_if_merge_phi(sh: &mut Shader, phi: InstrId, if_cond_divergent: bool, ignore_undef: bool) -> bool {
    let d = sh.instr(phi).def;
    if sh.def(d).divergent {
        return false;
    }
    let mut defined_srcs = 0;
    for s in sh.instr_srcs(phi) {
        /* if any source value is divergent, the resulting value is divergent */
        if src_is_divergent(sh, s) {
            sh.def_mut(d).divergent = true;
            return true;
        }
        if !src_is_undef(sh, s) {
            defined_srcs += 1;
        }
    }
    if !(ignore_undef && defined_srcs <= 1) && if_cond_divergent {
        sh.def_mut(d).divergent = true;
        return true;
    }
    false
}

/// `visit_loop_header_phi` (:1443-1479), a mu phi: divergent if any
/// source value is divergent or a divergent loop continue carries
/// different defs.
fn visit_loop_header_phi(sh: &mut Shader, phi: InstrId, preheader: BlockId, divergent_continue: bool) -> bool {
    let d = sh.instr(phi).def;
    if sh.def(d).divergent {
        return false;
    }
    let mut same = DefId::NONE;
    for s in sh.instr_srcs(phi) {
        /* if any source value is divergent, the resulting value is divergent */
        if src_is_divergent(sh, s) {
            sh.def_mut(d).divergent = true;
            return true;
        }
        /* if this loop is uniform, we're done here */
        if !divergent_continue {
            continue;
        }
        /* skip the loop preheader */
        if sh.src(s).pred == preheader {
            continue;
        }
        /* check if all loop-carried values are from the same ssa-def */
        if same.is_none() {
            same = sh.src_def(s);
        } else if same != sh.src_def(s) {
            sh.def_mut(d).divergent = true;
            return true;
        }
    }
    false
}

/// `visit_loop_exit_phi` (:1481-1519), an eta phi: divergent if the
/// source value is divergent, or a loop exit is divergent for a value
/// that is not loop-invariant.
fn visit_loop_exit_phi(sh: &mut Shader, phi: InstrId, lp: CfId) -> bool {
    let d = sh.instr(phi).def;
    if sh.def(d).divergent {
        return false;
    }
    let CfKind::Loop { divergent_break, .. } = sh.cf(lp).kind else { unreachable!("a loop") };
    let mut same = DefId::NONE;
    for s in sh.instr_srcs(phi) {
        /* If any loop exit condition is divergent and this value is not
         * loop invariant, or if the source value is divergent, then the
         * resulting value is divergent. */
        if (divergent_break && !src_invariant(sh, s, lp)) || src_is_divergent(sh, s) {
            sh.def_mut(d).divergent = true;
            return true;
        }
        /* if this loop is uniform, we're done here */
        if !divergent_break {
            continue;
        }
        /* check if all loop-exit values are from the same ssa-def */
        if same.is_none() {
            same = sh.src_def(s);
        } else if same != sh.src_def(s) {
            sh.def_mut(d).divergent = true;
            return true;
        }
    }
    false
}

/// The block after a cf node (`nir_cf_node_cf_tree_next` of an `if` or a
/// loop: the next node, always a block).
fn block_after(sh: &Shader, c: CfId) -> BlockId {
    match sh.cf(sh.cf(c).next).kind {
        CfKind::Block(b) => b,
        _ => unreachable!("a block follows an if or a loop"),
    }
}

/// `visit_if` (:1521-1566).
fn visit_if(sh: &mut Shader, nif: CfId, st: &mut State) -> R<bool> {
    let CfKind::If { cond, then_list, else_list, .. } = sh.cf(nif).kind else { unreachable!("an if") };
    let mut progress = false;
    let cond_divergent = src_divergent(sh, cond, st);

    let mut then_state = *st;
    then_state.divergent_cf |= cond_divergent;
    progress |= visit_cf_list(sh, then_list, &mut then_state)?;

    let mut else_state = *st;
    else_state.divergent_cf |= cond_divergent;
    progress |= visit_cf_list(sh, else_list, &mut else_state)?;

    /* handle phis after the IF */
    let invariant = !st.lp.is_none() && src_invariant(sh, cond, st.lp);
    let (first_visit, lp) = (st.first_visit, st.lp);
    foreach_phi(sh, block_after(sh, nif), &mut |sh, phi| {
        if first_visit {
            let loop_invariant = invariant && srcs_invariant(sh, phi, lp);
            let d = sh.instr(phi).def;
            let def = sh.def_mut(d);
            def.divergent = false;
            def.loop_invariant = loop_invariant;
        }
        /* nir_divergence_ignore_undef_if_phi_srcs is not among the options */
        progress |= visit_if_merge_phi(sh, phi, cond_divergent, false);
    });

    /* join loop divergence information from both branch legs */
    st.divergent_loop_continue |= then_state.divergent_loop_continue || else_state.divergent_loop_continue;
    st.divergent_loop_break |= then_state.divergent_loop_break || else_state.divergent_loop_break;

    /* A divergent continue makes succeeding loop CF divergent: not all
     * loop-active invocations participate in the remaining loop-body which
     * means that a following break might be taken by some invocations,
     * only */
    st.divergent_cf |= st.divergent_loop_continue;

    st.consider_loop_invariance |= then_state.consider_loop_invariance || else_state.consider_loop_invariance;
    Ok(progress)
}

/// `visit_loop` (:1568-1637).
fn visit_loop(sh: &mut Shader, lp: CfId, st: &mut State) -> R<bool> {
    let CfKind::Loop { body, cont, .. } = sh.cf(lp).kind else { unreachable!("a loop") };
    /* assert(!nir_loop_has_continue_construct(loop)) */
    if !cont.first.is_none() {
        return refuse("a loop with a continue construct");
    }
    let mut progress = false;
    let loop_header = loop_first_block(sh, lp);
    let loop_preheader = block_cf_tree_prev(sh, loop_header);

    /* handle loop header phis first: we have no knowledge yet about the
     * loop's control flow or any loop-carried sources. */
    let first_visit = st.first_visit;
    foreach_phi(sh, loop_header, &mut |sh, phi| {
        let d = sh.instr(phi).def;
        if !first_visit && sh.def(d).divergent {
            return;
        }
        sh.def_mut(d).loop_invariant = false;
        if let Some(s) = sh.instr_srcs(phi).find(|&s| sh.src(s).pred == loop_preheader) {
            let divergent = src_is_divergent(sh, s);
            sh.def_mut(d).divergent = divergent;
        }
        progress |= sh.def(d).divergent;
    });

    /* setup loop state */
    let mut loop_state = *st;
    loop_state.lp = lp;
    loop_state.loop_all_invariant = sh.block_preds(loop_header).len() == 1;
    loop_state.divergent_cf = false;
    loop_state.divergent_loop_continue = false;
    loop_state.divergent_loop_break = false;

    /* process loop body until no further changes are made */
    loop {
        progress |= visit_cf_list(sh, body, &mut loop_state)?;
        let mut repeat = false;

        /* revisit loop header phis to see if something has changed */
        let divergent_continue = loop_state.divergent_loop_continue;
        foreach_phi(sh, loop_header, &mut |sh, phi| {
            repeat |= visit_loop_header_phi(sh, phi, loop_preheader, divergent_continue);
        });

        loop_state.divergent_cf = false;
        loop_state.first_visit = false;
        if !repeat {
            break;
        }
    }

    /* Ensure that nir_block::divergent is set correctly. */
    if loop_state.divergent_loop_break || st.divergent_cf {
        /* nir_foreach_block_in_cf_node */
        let last = sh.cf_tree_last(lp);
        let mut b = loop_header;
        loop {
            sh.block_mut(b).divergent = true;
            if b == last {
                break;
            }
            b = sh.block_cf_tree_next(b);
        }
    }

    if let CfKind::Loop { divergent_continue, divergent_break, .. } = &mut sh.cf_mut(lp).kind {
        *divergent_continue = loop_state.divergent_loop_continue;
        *divergent_break = loop_state.divergent_loop_break;
    }

    /* handle phis after the loop */
    foreach_phi(sh, block_after(sh, lp), &mut |sh, phi| {
        if first_visit {
            let d = sh.instr(phi).def;
            let def = sh.def_mut(d);
            def.divergent = false;
            def.loop_invariant = false;
        }
        progress |= visit_loop_exit_phi(sh, phi, lp);
    });

    let CfKind::Loop { divergent_break, .. } = sh.cf(lp).kind else { unreachable!("a loop") };
    st.consider_loop_invariance |= loop_state.consider_loop_invariance || divergent_break;
    Ok(progress)
}

/// `visit_cf_list` (:1639-1661).
fn visit_cf_list(sh: &mut Shader, list: CfList, st: &mut State) -> R<bool> {
    let mut has_changed = false;
    let mut c = list.first;
    while !c.is_none() {
        has_changed |= match sh.cf(c).kind {
            CfKind::Block(b) => visit_block(sh, b, st)?,
            CfKind::If { .. } => visit_if(sh, c, st)?,
            CfKind::Loop { .. } => visit_loop(sh, c, st)?,
        };
        c = sh.cf(c).next;
    }
    Ok(has_changed)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::super::parse::{impl_of, printed, shader};
    use super::*;
    use crate::shaderc::online::arena::Arena;

    /// The print of `text` after the analysis, its divergence shown as
    /// `nir_print_shader` shows it when the metadata is valid (`con` and
    /// `div`, nir_print.c:123-129).
    fn analysed(text: &'static str) -> std::string::String {
        let mut buf = std::vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = shader(&arena, Stage::Vertex, text);
        vertex_divergence(&mut sh).unwrap();
        assert_eq!(sh.imp.valid_metadata & super::super::metadata::DIVERGENCE, 0, "the pass leaves the metadata");
        sh.imp.valid_metadata |= super::super::metadata::DIVERGENCE;
        printed(&mut sh)
    }

    fn check(text: &'static str, want: &'static str) {
        let got = analysed(text);
        let want = impl_of(want);
        for (k, (g, w)) in got.lines().zip(want.lines()).enumerate() {
            assert_eq!(g, w, "line {}:\n{}", k, got);
        }
        assert_eq!(got, want);
    }

    /// An `if` on a uniform: its blocks are not divergent; the phi of two
    /// constants is not (`visit_if_merge_phi`, :1435-1438: the condition
    /// is not divergent), the phi of an attribute is (:1424-1429).
    #[test]
    fn an_if_on_a_uniform() {
        check(IF_UNIFORM, IF_UNIFORM_WANT);
    }

    /// An `if` on an attribute: both sides' blocks are divergent
    /// (`visit_if`, :1527-1533) and so is the phi of two constants
    /// (:1435-1438); the block after the `if` is not.
    #[test]
    fn an_if_on_an_attribute() {
        check(IF_ATTRIB, IF_ATTRIB_WANT);
    }

    /// A loop whose break depends on a uniform: no divergent break, the
    /// counter and its exit phi are not divergent, no block is.
    #[test]
    fn a_loop_with_a_uniform_break() {
        check(LOOP_UNIFORM, LOOP_UNIFORM_WANT);
    }

    /// A loop whose break depends on an attribute: the break is divergent
    /// (`visit_jump`, :1299-1304), so the loop and its blocks are
    /// (:1616-1623); the header phi stays uniform (no divergent continue,
    /// :1462-1464), but the exit phi of the counter is divergent
    /// (`visit_loop_exit_phi`, :1499-1503: not loop-invariant), as is a
    /// use after the loop of a def in it (`nir_def_is_divergent_at_use_block`,
    /// :95-97), while the constant made in the loop is invariant and
    /// stays uniform there.
    #[test]
    fn a_loop_with_a_divergent_break() {
        check(LOOP_ATTRIB, LOOP_ATTRIB_WANT);
    }

    /// The walk of a loop body repeats until the header phis change no
    /// more (:1600-1614): `%6` becomes divergent after the first walk (its
    /// back-edge value is), `%9` on the second, and `%5`, which reads
    /// `%9`, after it; the counter `%7` stays uniform, and so does the
    /// loop (its break is on a uniform). The exit phi of `%5` is divergent
    /// through its source (:1499-1503). The core does not make a
    /// `continue` (`nir_handle_add_jump`), so the divergent continue
    /// (:1293-1298, :1462-1475) has no case here.
    #[test]
    fn the_loop_walk_repeats_until_the_header_phis_settle() {
        check(LOOP_FIXPOINT, LOOP_FIXPOINT_WANT);
    }

    /// A deref of a local variable is divergent in a vertex shader
    /// (`nir_variable_is_uniform`, :1199-1251), so is its load.
    #[test]
    fn a_deref_of_a_local_is_divergent() {
        check(LOCAL, LOCAL_WANT);
    }

    /// A system value takes the divergence of the intrinsic that loads it
    /// (`nir_variable_is_uniform`, :1206-1229): `load_vertex_id` is
    /// divergent (:905-1105), `load_instance_id` is not between the
    /// vertices of a primitive (:556-558).
    #[test]
    fn a_system_value_is_its_load() {
        check(SYSVAL, SYSVAL_WANT);
    }

    const SYSVAL: &str = r"decl_var system INTERP_MODE_NONE none highp int gl_VertexID (SYSTEM_VALUE_VERTEX_ID)
decl_var system INTERP_MODE_NONE none highp int gl_InstanceID (SYSTEM_VALUE_INSTANCE_ID)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = deref_var &gl_VertexID (system highp int)
    32    %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &gl_InstanceID (system highp int)
    32    %4 = @load_deref (%3) (access=none)
    32    %5 = iadd %2, %4
               @store_output (%5, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               // succs: b1
    block b1:
}
";
    const SYSVAL_WANT: &str = r"impl main {
    con block b0:      // preds:
    con 32    %0 = load_const (0x00000000)
    div 32    %1 = deref_var &gl_VertexID (system highp int)
    div 32    %2 = @load_deref (%1) (access=none)
    con 32    %3 = deref_var &gl_InstanceID (system highp int)
    con 32    %4 = @load_deref (%3) (access=none)
    div 32    %5 = iadd %2, %4
                   @store_output (%5, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                   // succs: b1
    block b1:
}
";

    const IF_UNIFORM: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x3f800000)
    32    %2 = deref_var &u (uniform highp int)
    32    %3 = @load_deref (%2) (access=none)
    1     %4 = ilt %0 (0x0), %3
    32    %5 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
               // succs: b1 b2
    if %4 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
    32    %6 = phi b1: %0 (0x0), b2: %1 (0x3f800000)
    32    %7 = phi b1: %0 (0x0), b2: %5
               @store_output (%6, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               @store_output (%7, %0 (0x0)) (base=0, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               // succs: b4
    block b4:
}
";

    const IF_ATTRIB: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x3f800000)
    32    %2 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
    1     %3 = flt %0 (0x0), %2
               // succs: b1 b2
    if %3 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
    32    %4 = phi b1: %0 (0x0), b2: %1 (0x3f800000)
               @store_output (%4, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               // succs: b4
    block b4:
}
";
    const IF_ATTRIB_WANT: &str = r"impl main {
    con block b0:      // preds:
    con 32    %0 = load_const (0x00000000 = 0.000000)
    con 32    %1 = load_const (0x3f800000 = 1.000000)
    div 32    %2 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
    div 1     %3 = flt %0 (0.000000), %2
                   // succs: b1 b2
    if %3 {
        div block b1:  // preds: b0, succs: b3
    } else {
        div block b2:  // preds: b0, succs: b3
    }
    con block b3:      // preds: b1 b2
    div 32    %4 = phi b1: %0 (0x0), b2: %1 (1.000000)
                   @store_output (%4, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                   // succs: b4
    block b4:
}
";

    const LOOP_UNIFORM: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x00000001)
    32    %2 = deref_var &u (uniform highp int)
    32    %3 = @load_deref (%2) (access=none)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        32    %4 = phi b0: %0 (0x0), b4: %6
        1     %5 = ige %4, %3
                   // succs: b2 b3
        if %5 {
            block b2:  // preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3
        32    %6 = iadd %4, %1 (0x1)
                   // succs: b1
    }
    block b5:  // preds: b2
    32    %7 = phi b2: %4
               @store_output (%7, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               // succs: b6
    block b6:
}
";
    const LOOP_UNIFORM_WANT: &str = r"impl main {
    con block b0:      // preds:
    con 32    %0 = load_const (0x00000000 = 0.000000)
    con 32    %1 = load_const (0x00000001)
    con 32    %2 = deref_var &u (uniform highp int)
    con 32    %3 = @load_deref (%2) (access=none)
                   // succs: b1
    con loop {
        con block b1:      // preds: b0 b4
        con 32    %4 = phi b0: %0 (0x0), b4: %6
        con 1     %5 = ige %4, %3
                       // succs: b2 b3
        if %5 {
            con block b2:// preds: b1
            break
            // succs: b5
        } else {
            con block b3:  // preds: b1, succs: b4
        }
        con block b4:      // preds: b3
        con 32    %6 = iadd %4, %1 (0x1)
                       // succs: b1
    }
    con block b5:      // preds: b2
    con 32    %7 = phi b2: %4
                   @store_output (%7, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                   // succs: b6
    block b6:
}
";

    const LOOP_ATTRIB: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x00000001)
    32    %2 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
    32    %3 = f2i32 %2
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        32    %4 = phi b0: %0 (0x0), b4: %7
        32    %5 = ineg %1 (0x1)
        1     %6 = ige %4, %3
                   // succs: b2 b3
        if %6 {
            block b2:  // preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3
        32    %7 = iadd %4, %1 (0x1)
                   // succs: b1
    }
    block b5:  // preds: b2
    32    %8 = phi b2: %4
    32    %9 = iadd %4, %1 (0x1)
    32   %10 = iadd %5, %1 (0x1)
               @store_output (%8, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               @store_output (%9, %0 (0x0)) (base=0, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               @store_output (%10, %0 (0x0)) (base=0, range=0, wrmask=x, component=2, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               // succs: b6
    block b6:
}
";
    const LOOP_ATTRIB_WANT: &str = r"impl main {
    con block b0:       // preds:
    con 32     %0 = load_const (0x00000000 = 0.000000)
    con 32     %1 = load_const (0x00000001)
    div 32     %2 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
    div 32     %3 = f2i32 %2
                    // succs: b1
    div loop {
        div block b1:       // preds: b0 b4
        con 32     %4 = phi b0: %0 (0x0), b4: %7
        con 32     %5 = ineg %1 (0x1)
        div 1      %6 = ige %4, %3
                        // succs: b2 b3
        if %6 {
            div block b2:// preds: b1
            break
            // succs: b5
        } else {
            div block b3:  // preds: b1, succs: b4
        }
        div block b4:       // preds: b3
        con 32     %7 = iadd %4, %1 (0x1)
                        // succs: b1
    }
    con block b5:       // preds: b2
    div 32     %8 = phi b2: %4
    div 32     %9 = iadd %4, %1 (0x1)
    con 32    %10 = iadd %5, %1 (0x1)
                    @store_output (%8, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                    @store_output (%9, %0 (0x0)) (base=0, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                    @store_output (%10, %0 (0x0)) (base=0, range=0, wrmask=x, component=2, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                    // succs: b6
    block b6:
}
";

    const LOOP_FIXPOINT: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x00000001)
    32    %2 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
    32    %3 = deref_var &u (uniform highp int)
    32    %4 = @load_deref (%3) (access=none)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        32    %5 = phi b0: %0 (0x0), b4: %9
        32    %6 = phi b0: %0 (0x0), b4: %10
        32    %7 = phi b0: %0 (0x0), b4: %11
        1     %8 = ige %7, %4
                   // succs: b2 b3
        if %8 {
            block b2:  // preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3
        32    %9 = iadd %6, %1 (0x1)
        32   %10 = f2i32 %2
        32   %11 = iadd %7, %1 (0x1)
                   // succs: b1
    }
    block b5:  // preds: b2
    32   %12 = phi b2: %5
               @store_output (%12, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               // succs: b6
    block b6:
}
";
    const LOOP_FIXPOINT_WANT: &str = r"impl main {
    con block b0:       // preds:
    con 32     %0 = load_const (0x00000000 = 0.000000)
    con 32     %1 = load_const (0x00000001)
    div 32     %2 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
    con 32     %3 = deref_var &u (uniform highp int)
    con 32     %4 = @load_deref (%3) (access=none)
                    // succs: b1
    con loop {
        con block b1:       // preds: b0 b4
        div 32     %5 = phi b0: %0 (0x0), b4: %9
        div 32     %6 = phi b0: %0 (0x0), b4: %10
        con 32     %7 = phi b0: %0 (0x0), b4: %11
        con 1      %8 = ige %7, %4
                        // succs: b2 b3
        if %8 {
            con block b2:// preds: b1
            break
            // succs: b5
        } else {
            con block b3:  // preds: b1, succs: b4
        }
        con block b4:       // preds: b3
        div 32     %9 = iadd %6, %1 (0x1)
        div 32    %10 = f2i32 %2
        con 32    %11 = iadd %7, %1 (0x1)
                        // succs: b1
    }
    con block b5:       // preds: b2
    div 32    %12 = phi b2: %5
                    @store_output (%12, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                    // succs: b6
    block b6:
}
";

    const LOCAL: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none highp float t
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = deref_var &t (function_temp float)
    32    %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u (uniform highp int)
    32    %4 = @load_deref (%3) (access=none)
    32    %5 = i2f32 %4
    32    %6 = fadd %2, %5
               @store_output (%6, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
               // succs: b1
    block b1:
}
";
    const LOCAL_WANT: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none highp float t
    con block b0:      // preds:
    con 32    %0 = load_const (0x00000000)
    div 32    %1 = deref_var &t (function_temp highp float)
    div 32    %2 = @load_deref (%1) (access=none)
    con 32    %3 = deref_var &u (uniform highp int)
    con 32    %4 = @load_deref (%3) (access=none)
    con 32    %5 = i2f32 %4
    div 32    %6 = fadd %2, %5
                   @store_output (%6, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                   // succs: b1
    block b1:
}
";
    const IF_UNIFORM_WANT: &str = r"impl main {
    con block b0:      // preds:
    con 32    %0 = load_const (0x00000000 = 0.000000)
    con 32    %1 = load_const (0x3f800000 = 1.000000)
    con 32    %2 = deref_var &u (uniform highp int)
    con 32    %3 = @load_deref (%2) (access=none)
    con 1     %4 = ilt %0 (0x0), %3
    div 32    %5 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a
                   // succs: b1 b2
    if %4 {
        con block b1:  // preds: b0, succs: b3
    } else {
        con block b2:  // preds: b0, succs: b3
    }
    con block b3:      // preds: b1 b2
    con 32    %6 = phi b1: %0 (0x0), b2: %1 (1.000000)
    div 32    %7 = phi b1: %0 (0x0), b2: %5
                   @store_output (%6, %0 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                   @store_output (%7, %0 (0x0)) (base=0, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                   // succs: b4
    block b4:
}
";
}
