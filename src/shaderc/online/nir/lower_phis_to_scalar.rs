// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2019-2022 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_phis_to_scalar.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_nir.c (bi_vectorize_filter)
// Upstream-Copyright: Copyright (C) 2014 Intel Corporation (nir_lower_phis_to_scalar.c)
// Upstream-Copyright: Copyright (C) 2019-2022 Collabora, Ltd. (bifrost_nir.c)
// Upstream-Copyright: Copyright (C) 2022 Alyssa Rosenzweig (bifrost_nir.c)
// Upstream-Copyright: Copyright (C) 2025 Arm Ltd. (bifrost_nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_phis_to_scalar`: a vector phi becomes phis of
//! `target_width` components, each source a `mov` of its channels made at
//! the end of its predecessor (an `undef` of an undef source), and a
//! `vecN` after the block's phis takes the old phi's uses.
//!
//! The state tracker runs it with the default filter
//! (st_glsl_to_nir.cpp:324-327: a phi with one scalarizable source, to
//! width 1); panfrost with `bi_vectorize_filter` (bifrost_nir.c:107-118:
//! by bit size, 4 lanes of 8 bits, 2 of 16, else 1) in
//! `bifrost_postprocess_nir` (:1090) and `bifrost_compile_shader_nir`
//! (:1285).

use super::nir_builder::channels;
use super::{
    metadata, mode, op_is_vec, AluSrc, BlockId, Builder, Cursor, DefId, InstrId, Kind, NirIntrinsic, NirOp, PassError,
    Shader,
};

type R<T> = Result<T, PassError>;

/// The callback that gives a phi's target width.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    /// `should_lower_phi` (:150-165).
    Default,
    /// `bi_vectorize_filter` of a phi (bifrost_nir.c:111-118).
    Bifrost,
}

/// `nir_block_ends_in_continue` (:41-53): a `continue`, or the end of a
/// loop body.
fn ends_in_continue(sh: &Shader, b: BlockId) -> bool {
    let last = sh.block_last_instr(b);
    if !last.is_none() {
        if let Kind::Jump { kind, .. } = sh.instr(last).kind {
            return kind == super::JumpKind::Continue;
        }
    }
    let parent = sh.cf(sh.block(b).cf).parent;
    !parent.is_none() && matches!(sh.cf(parent).kind, super::CfKind::Loop { .. }) && b == sh.cf_tree_last(parent)
}

/// `is_phi_src_scalarizable` (:55-133).
fn is_phi_src_scalarizable(sh: &Shader, def: DefId, pred: BlockId) -> bool {
    let i = sh.def_instr(def);
    match sh.instr(i).kind {
        Kind::Alu { op, .. } => op.info().output_size == 0 || op == NirOp::Mov || op_is_vec(op),
        Kind::Phi => ends_in_continue(sh, pred),
        Kind::LoadConst { .. } => true,
        Kind::Undef => false,
        Kind::Intrinsic { op, .. } => match op {
            NirIntrinsic::LoadDeref => {
                let d = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
                match sh.instr(d).kind {
                    Kind::Deref(dr) => dr.modes & (mode::FUNCTION_TEMP | mode::SHADER_TEMP) == 0,
                    _ => false,
                }
            }
            NirIntrinsic::LoadUbo | NirIntrinsic::LoadInput => true,
            _ => false,
        },
        _ => false,
    }
}

/// The target width of a phi under the filter.
fn target_width(sh: &Shader, phi: InstrId, filter: Filter) -> u32 {
    match filter {
        Filter::Default => {
            sh.instr_srcs(phi).any(|s| is_phi_src_scalarizable(sh, sh.src_def(s), sh.src(s).pred)) as u32
        }
        Filter::Bifrost => match sh.def(sh.instr(phi).def).bits {
            8 => 4,
            16 => 2,
            _ => 1,
        },
    }
}

/// `lower_phis_to_scalar_block` (:167-243).
fn lower_block(sh: &mut Shader, block: BlockId, filter: Filter) -> R<bool> {
    let mut progress = false;
    /* the block's phis as they are now (the new ones go before each) */
    let mut phis = [InstrId::NONE; 64];
    let mut n = 0;
    let mut i = sh.block_first_instr(block);
    while !i.is_none() && matches!(sh.instr(i).kind, Kind::Phi) {
        if n == phis.len() {
            return Err(PassError::Refused { pass: "nir_lower_phis_to_scalar", shape: "more than 64 phis in a block" });
        }
        phis[n] = i;
        n += 1;
        i = sh.instr_next(i);
    }
    for &phi in &phis[..n] {
        let pd = sh.instr(phi).def;
        let (num_components, bits) = (sh.def(pd).comps as u32, sh.def(pd).bits);
        if num_components == 1 {
            continue;
        }
        let width = target_width(sh, phi, filter);
        if width == 0 || num_components <= width {
            continue;
        }
        let mut vec_srcs = [AluSrc::from(pd); 16];
        let mut chan = 0;
        while chan < num_components {
            let components = width.min(num_components - chan);
            let new_phi = sh.phi_create(components as u8, bits)?;
            let mut s = sh.instr_srcs(phi).next();
            while let Some(src) = s {
                s = sh.instr_srcs_after(src);
                let (sd, pred) = (sh.src_def(src), sh.src(src).pred);
                let at = sh.after_block_before_jump(pred);
                let mut b = Builder::at(sh, at);
                let def = if matches!(b.sh.instr(b.sh.def_instr(sd)).kind, Kind::Undef) {
                    b.undef(components as u8, bits)?
                } else {
                    channels(&mut b, sd, ((1u32 << components) - 1) << chan)?
                };
                sh.phi_add_src(new_phi, pred, def)?;
            }
            sh.instr_insert(Cursor::BeforeInstr(phi), new_phi)?;
            let nd = sh.instr(new_phi).def;
            for k in 0..components {
                vec_srcs[(chan + k) as usize] = AluSrc::swz(nd, &[k as u8]);
            }
            chan += width;
        }
        /* nir_vec_scalars at nir_after_phis */
        let at = sh.after_phis(block);
        let op = super::op_vec(num_components).ok_or(PassError::Refused {
            pass: "nir_lower_phis_to_scalar",
            shape: "a phi of more than 16 components",
        })?;
        let vec = Builder::at(sh, at).alu_comps(op, num_components as u8, &vec_srcs[..num_components as usize])?;
        sh.def_rewrite_uses(pd, vec);
        sh.instr_remove(phi);
        progress = true;
    }
    Ok(progress)
}

/// `nir_lower_phis_to_scalar` (:245-279): every block in order.
pub fn lower_phis_to_scalar(sh: &mut Shader, filter: Filter) -> R<bool> {
    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        progress |= lower_block(sh, b, filter)?;
        b = sh.block_cf_tree_next(b);
    }
    sh.progress(true, metadata::CONTROL_FLOW);
    Ok(progress)
}
