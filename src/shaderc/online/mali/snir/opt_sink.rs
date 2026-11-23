// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Red Hat
// SPDX-FileCopyrightText: 2019 Valve Corporation
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Derived from Mesa 26.2.1 src/compiler/nir/nir_opt_sink.c and nir.c
// (nir_intrinsic_can_reorder, nir_alu_instr_is_comparison) (MIT; holders
// from those files' headers). The upstream part stays under its licence
// (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! `nir_opt_sink`: an instruction of the kinds the options name moves to
//! the least common ancestor of its uses' blocks, after its phis.
//!
//! Panfrost calls it twice, each time right before `nir_opt_move` and with
//! the same options (docs/notes/mali-shader-nir.md 5.3 C4 and 5.5):
//! `bifrost_postprocess_nir` with const/undef, UBO loads, comparisons,
//! copies and SSBO loads (bifrost_nir.c:885-889), `bi_optimize_late` with
//! inputs and fragment coordinates too (:375-380).
//!
//! On one block the least common ancestor of the uses is the block itself
//! (or there is no use), so the pass moves nothing; the port keeps Mesa's
//! walk (`nir_foreach_block_reverse`, `nir_foreach_instr_reverse_safe`) and
//! its choice of instructions ([`can_sink_instr`], which `nir_opt_move`
//! reads too). More than one block is refused by name: dominance is not in
//! the core. Note that the second call runs on a vertex shader that has an
//! `if` (pan_nir_lower_vs_outputs puts the output stores under
//! `load_shader_output_pan & 1` until the IDVS variants inline it), so that
//! call is refused until control flow is in.

use super::{
    intrinsics::flags, metadata, mode, op_is_vec, BlockId, InstrId, Kind, NirIndex, NirIntrinsic, NirOp, Parent,
    PassError, Shader, TexOp,
};

type R<T> = Result<T, PassError>;

/// `nir_move_options` (nir.h:6913-6943).
pub mod move_options {
    pub const CONST_UNDEF: u32 = 1 << 0;
    pub const ALU: u32 = 1 << 1;
    pub const COPIES: u32 = 1 << 2;
    pub const COMPARISONS: u32 = 1 << 3;
    pub const DONT_MOVE_BYTE_WORD_VECS: u32 = 1 << 4;
    pub const TEX_SAMPLE: u32 = 1 << 8;
    pub const TEX_LOAD: u32 = 1 << 9;
    pub const TEX_LOAD_FRAGMENT_MASK: u32 = 1 << 10;
    pub const TEX_LOD: u32 = 1 << 11;
    pub const TEX_QUERY: u32 = 1 << 12;
    pub const LOAD_IMAGE: u32 = 1 << 13;
    pub const LOAD_IMAGE_FRAGMENT_MASK: u32 = 1 << 14;
    pub const QUERY_IMAGE: u32 = 1 << 15;
    pub const LOAD_INPUT: u32 = 1 << 16;
    pub const LOAD_GLOBAL: u32 = 1 << 17;
    pub const LOAD_UBO: u32 = 1 << 18;
    pub const LOAD_SSBO: u32 = 1 << 19;
    pub const LOAD_UNIFORM: u32 = 1 << 20;
    pub const LOAD_BUFFER_AMD: u32 = 1 << 21;
    pub const LOAD_FRAG_COORD: u32 = 1 << 22;
    pub const ONLY_CONVERGENT: u32 = 1 << 30;
    pub const ONLY_DIVERGENT: u32 = 1 << 31;

    /// `move_all` of `bifrost_postprocess_nir` (bifrost_nir.c:885-887).
    pub const PAN_POSTPROCESS: u32 = CONST_UNDEF | LOAD_UBO | COMPARISONS | COPIES | LOAD_SSBO;
    /// `move_all` of `bi_optimize_late` (bifrost_nir.c:375-378).
    pub const PAN_LATE: u32 = PAN_POSTPROCESS | LOAD_INPUT | LOAD_FRAG_COORD;
}

use move_options as mo;

/// `nir_var_read_only_modes` (nir_defines.h:103-105); `nir_var_mem_constant`
/// is bit 10 (nir_defines.h).
const READ_ONLY_MODES: u32 = mode::SHADER_IN | mode::UNIFORM | mode::SYSTEM_VALUE | (1 << 10) | mode::MEM_UBO;

/// `ACCESS_VOLATILE` and `ACCESS_CAN_REORDER` (shader_enums.h:1103, :1144).
const ACCESS_VOLATILE: i32 = 1 << 2;
const ACCESS_CAN_REORDER: i32 = 1 << 6;

/// `CASE_ALL_SIZES` of `nir_alu_instr_is_comparison` (nir.c:3292-3318).
fn is_comparison(op: NirOp) -> bool {
    const BASES: [&str; 16] = [
        "flt", "fge", "fltu", "fgeu", "feq", "fneu", "fequ", "fneo", "funord", "ford", "ilt", "ult", "ige", "uge",
        "ieq", "ine",
    ];
    let name = op.info().name;
    if matches!(name, "bitz" | "bitnz" | "inot") {
        return true;
    }
    BASES.iter().any(|b| name.strip_prefix(b).is_some_and(|rest| matches!(rest, "" | "8" | "16" | "32")))
}

/// `nir_intrinsic_can_reorder` (nir.c:2913-2952). A `load_deref` of a
/// system value names an intrinsic per value; that is refused (none in
/// step 1, its variables are lowered before these passes).
pub(super) fn intrinsic_can_reorder(sh: &Shader, i: InstrId) -> R<bool> {
    let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(false) };
    let info = op.info();
    if info.flags & (flags::SUBGROUP | flags::QUADGROUP) != 0 {
        return Ok(false);
    }
    if let Some(access) = sh.index(i, NirIndex::Access) {
        if access & ACCESS_VOLATILE != 0 {
            return Ok(false);
        }
        if access & ACCESS_CAN_REORDER != 0 {
            return Ok(true);
        }
    }
    if op == NirIntrinsic::LoadDeref {
        let d = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
        let Kind::Deref(dr) = sh.instr(d).kind else { return Ok(false) };
        if dr.modes & mode::SYSTEM_VALUE != 0 {
            return Err(PassError::Refused {
                pass: "nir_intrinsic_can_reorder",
                shape: "a load_deref of a system value",
            });
        }
        return Ok(dr.modes & !READ_ONLY_MODES == 0);
    }
    Ok(info.flags & flags::CAN_ELIMINATE != 0 && info.flags & flags::CAN_REORDER != 0)
}

/// The options this port refuses, checked before `pass` (`nir_opt_sink`
/// or `nir_opt_move`) changes anything: `nir_move_alu` (its
/// register-pressure rule, :95-126, is not ported; no panfrost call sets
/// it) and the two that read divergence.
pub fn check_options(pass: &'static str, options: u32) -> R<()> {
    if options & (mo::ALU | mo::ONLY_CONVERGENT | mo::ONLY_DIVERGENT) != 0 {
        return Err(PassError::Refused { pass, shape: "nir_move_alu or the options that read divergence" });
    }
    Ok(())
}

/// `can_sink_instr` (nir_opt_sink.c:58-282) without the loop answer (no
/// loops in the core), for the options [`check_options`] lets through.
pub fn can_sink_instr(sh: &Shader, i: InstrId, options: u32) -> R<bool> {
    let on = |bit: u32| options & bit != 0;
    match sh.instr(i).kind {
        Kind::LoadConst { .. } | Kind::Undef => Ok(on(mo::CONST_UNDEF)),
        Kind::Alu { op, .. } => {
            if op == NirOp::Mov || op_is_vec(op) || op == NirOp::B2i32 {
                if op_is_vec(op) && sh.def(sh.instr(i).def).bits < 32 && on(mo::DONT_MOVE_BYTE_WORD_VECS) {
                    return Ok(false);
                }
                return Ok(on(mo::COPIES));
            }
            /* ballot(true) sources (:85-93): ballot is not in the
             * intrinsic table, so no source is one. */
            if is_comparison(op) {
                return Ok(on(mo::COMPARISONS));
            }
            /* nir_move_alu is refused by check_options. */
            Ok(false)
        }
        Kind::Tex(n) => Ok(match sh.tex(n).op {
            TexOp::Tex | TexOp::Txb | TexOp::Txl | TexOp::Txd | TexOp::Tg4 => on(mo::TEX_SAMPLE),
            TexOp::Txf | TexOp::TxfMs | TexOp::TxfMsFb | TexOp::TxfMsMcsIntel => on(mo::TEX_LOAD),
            TexOp::SamplesIdentical | TexOp::FragmentFetchAmd | TexOp::FragmentMaskFetchAmd => {
                on(mo::TEX_LOAD_FRAGMENT_MASK)
            }
            TexOp::Lod => on(mo::TEX_LOD),
            TexOp::Txs | TexOp::QueryLevels | TexOp::TextureSamples => on(mo::TEX_QUERY),
            _ => false,
        }),
        Kind::Intrinsic { op, .. } => {
            if !intrinsic_can_reorder(sh, i)? {
                return Ok(false);
            }
            /* The intrinsics of the table that the switch names (:186-276);
             * every other one is the default, false. */
            Ok(match op {
                NirIntrinsic::LoadInput
                | NirIntrinsic::LoadInterpolatedInput
                | NirIntrinsic::LoadAttributePan
                | NirIntrinsic::LoadVarPan
                | NirIntrinsic::LoadVarBufPan => on(mo::LOAD_INPUT),
                NirIntrinsic::LoadUbo => on(mo::LOAD_UBO),
                NirIntrinsic::LoadShaderOutputPan => true,
                _ => false,
            })
        }
        _ => Ok(false),
    }
}

/// `nir_can_move_instr` (nir_opt_sink.c:284-289).
pub fn can_move_instr(sh: &Shader, i: InstrId, options: u32) -> R<bool> {
    can_sink_instr(sh, i, options)
}

/// `get_preferred_block` (:359-383) on one block: the block of the uses,
/// or none without a use.
fn get_preferred_block(sh: &Shader, i: InstrId) -> Option<BlockId> {
    let mut lca = None;
    for s in sh.foreach_use_including_if(sh.instr(i).def) {
        let Parent::Instr(user) = sh.src_parent(s) else { unreachable!("no if in one block") };
        lca = Some(sh.instr(user).block);
    }
    lca
}

/// `nir_opt_sink` (:385-436): true when an instruction moved.
pub fn opt_sink(sh: &mut Shader, options: u32) -> R<bool> {
    check_options("nir_opt_sink", options)?;
    let block = sh.one_block("nir_opt_sink")?;
    let mut i = sh.block_last_instr(block);
    while !i.is_none() {
        let prev = sh.instr_prev(i);
        if can_sink_instr(sh, i, options)? {
            /* Mesa moves the instruction when the block differs
             * (nir_instr_remove, nir_instr_insert(nir_after_phis)); in one
             * block it never does. */
            if let Some(use_block) = get_preferred_block(sh, i) {
                debug_assert_eq!(use_block, sh.instr(i).block);
            }
        }
        i = prev;
    }
    sh.progress(true, metadata::CONTROL_FLOW);
    Ok(false)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::super::parse::printed;
    use super::super::tests::c4_before;
    use super::super::{NirOp, Shader, Stage};
    use super::{is_comparison, move_options, opt_sink};
    use crate::shaderc::online::arena::Arena;

    /// The NIR of `opt_move`'s case before `bifrost_postprocess_nir`'s
    /// `nir_opt_sink`: Mesa printed no dump after the pass (no progress),
    /// and the port moves nothing either.
    #[test]
    fn one_block_sinks_nothing() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        c4_before(&mut sh);
        let before = printed(&mut sh);
        assert_eq!(opt_sink(&mut sh, move_options::PAN_POSTPROCESS), Ok(false));
        assert_eq!(opt_sink(&mut sh, move_options::PAN_LATE), Ok(false));
        assert_eq!(printed(&mut sh), before);
    }

    /// `CASE_ALL_SIZES` covers the sized names, not other ops that start
    /// alike.
    #[test]
    fn comparisons_by_name() {
        for name in ["flt", "flt32", "fge16", "feq", "fneu32", "ilt", "ine", "bitz", "inot"] {
            if let Some(op) = NirOp::from_name(name) {
                assert!(is_comparison(op), "{name}");
            }
        }
        for name in ["fadd", "fneg", "fsat", "iand", "fmin"] {
            assert!(!is_comparison(NirOp::from_name(name).unwrap()), "{name}");
        }
    }
}
