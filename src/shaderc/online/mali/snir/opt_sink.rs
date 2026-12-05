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
//! The walk is Mesa's (`nir_foreach_block_reverse`,
//! `nir_foreach_instr_reverse_safe`), with its choice of instructions
//! ([`can_sink_instr`], which `nir_opt_move` reads too). The control flow
//! is the vertex shader's IDVS `if`s at most ([`Shader::flat_ifs`]: the
//! second call runs while pan_nir_lower_vs_outputs's stores are under
//! `load_shader_output_pan` bits), whose dominance the core gives
//! ([`Shader::flat_dominance_lca`]); other control flow is refused.

use super::{
    intrinsics::flags, lower_system_values, metadata, mode, op_is_vec, BlockId, DerefType, InstrId, Kind, NirIndex,
    NirIntrinsic, NirOp, PassError, Shader, TexOp,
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

/// `nir_alu_instr_is_comparison` (nir.c:3285-3318): its `CASE_ALL_SIZES`
/// names an op, its 32-bit form and its `_pan` form (the boolean of
/// `pan_nir_lower_bool_to_bitsize`).
pub(super) fn is_comparison(op: NirOp) -> bool {
    const BASES: [&str; 16] = [
        "flt", "fge", "fltu", "fgeu", "feq", "fneu", "fequ", "fneo", "funord", "ford", "ilt", "ult", "ige", "uge",
        "ieq", "ine",
    ];
    let name = op.info().name;
    if matches!(name, "bitz" | "bitnz" | "inot") {
        return true;
    }
    BASES.iter().any(|b| name.strip_prefix(b).is_some_and(|rest| matches!(rest, "" | "32" | "_pan")))
}

/// `nir_intrinsic_can_reorder` (nir.c:2912-2952). A `load_deref` of a
/// system value (before `nir_lower_system_values`, the link's passes see
/// them) answers for the intrinsic that loads the value
/// (`nir_intrinsic_from_system_value`); a value whose intrinsic is not in
/// the generated table is refused, as its flags are not known here.
pub(super) fn intrinsic_can_reorder(sh: &Shader, i: InstrId) -> R<bool> {
    let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(false) };
    if op.info().flags & (flags::SUBGROUP | flags::QUADGROUP) != 0 {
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
    let info = if op == NirIntrinsic::LoadDeref {
        let d = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
        let Kind::Deref(dr) = sh.instr(d).kind else { return Ok(false) };
        if dr.modes & mode::SYSTEM_VALUE == 0 {
            return Ok(dr.modes & !READ_ONLY_MODES == 0);
        }
        /* nir_deref_instr_get_variable: a cast has no variable */
        if dr.deref_type == DerefType::Cast {
            return Ok(false);
        }
        match lower_system_values::intrinsic_from_system_value(sh.var(dr.var).location) {
            Some(sysval_op) => sysval_op.info(),
            None => {
                return Err(PassError::Refused {
                    pass: "nir_intrinsic_can_reorder",
                    shape: "a load_deref of a system value whose load intrinsic is not in the generated table",
                })
            }
        }
    } else {
        op.info()
    };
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
                | NirIntrinsic::LoadVarBufPan
                | NirIntrinsic::LoadVarBufFlatPan => on(mo::LOAD_INPUT),
                NirIntrinsic::LoadUbo => on(mo::LOAD_UBO),
                NirIntrinsic::LoadFragCoord | NirIntrinsic::LoadVarSpecialPan | NirIntrinsic::LoadPixelCoord => {
                    on(mo::LOAD_FRAG_COORD)
                }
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

/// `get_preferred_block` (:359-383): the dominance tree's least common
/// ancestor of the uses' blocks (a phi source's is its predecessor,
/// [`Shader::src_block`]; [`Shader::flat_dominance_lca`]), none
/// without a use. With no loop, `adjust_block_for_loops` keeps it.
fn get_preferred_block(sh: &Shader, i: InstrId) -> Option<BlockId> {
    let mut lca: Option<BlockId> = None;
    for s in sh.foreach_use_including_if(sh.instr(i).def) {
        let b = sh.src_block(s);
        lca = Some(match lca {
            None => b,
            Some(l) => sh.flat_dominance_lca(l, b),
        });
    }
    lca
}

/// `nir_opt_sink` (:385-436): true when an instruction moved.
pub fn opt_sink(sh: &mut Shader, options: u32) -> R<bool> {
    check_options("nir_opt_sink", options)?;
    sh.flat_ifs("nir_opt_sink")?;
    sh.index_blocks();
    /* nir_foreach_block_reverse */
    let mut last = sh.start_block();
    while !sh.block_cf_tree_next(last).is_none() {
        last = sh.block_cf_tree_next(last);
    }
    let mut progress = false;
    let mut block = last;
    while !block.is_none() {
        let mut i = sh.block_last_instr(block);
        while !i.is_none() {
            let prev = sh.instr_prev(i);
            if can_sink_instr(sh, i, options)? {
                if let Some(use_block) = get_preferred_block(sh, i) {
                    if use_block != sh.instr(i).block {
                        /* nir_instr_remove, nir_instr_insert(nir_after_phis):
                         * the sources leave their use lists and come back
                         * at the tails */
                        sh.instr_remove(i);
                        let at = sh.before_block_after_phis(use_block);
                        sh.instr_insert(at, i)?;
                        progress = true;
                    }
                }
            }
            i = prev;
        }
        block = block_cf_tree_prev(sh, block);
    }
    sh.progress(true, metadata::CONTROL_FLOW);
    Ok(progress)
}

/// `nir_block_cf_tree_prev` on the shape of [`Shader::flat_ifs`].
fn block_cf_tree_prev(sh: &Shader, b: BlockId) -> BlockId {
    let mut prev = BlockId::NONE;
    let mut x = sh.start_block();
    while !x.is_none() && x != b {
        prev = x;
        x = sh.block_cf_tree_next(x);
    }
    prev
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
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

    /// `CASE_ALL_SIZES` covers the 32-bit and `_pan` names, not other ops
    /// that start alike.
    #[test]
    fn comparisons_by_name() {
        for name in ["flt", "flt32", "feq", "fneu32", "ilt", "ine", "bitz", "inot", "flt_pan", "fneu_pan", "ine_pan"] {
            if let Some(op) = NirOp::from_name(name) {
                assert!(is_comparison(op), "{name}");
            }
        }
        for name in ["fadd", "fneg", "fsat", "iand", "fmin"] {
            assert!(!is_comparison(NirOp::from_name(name).unwrap()), "{name}");
        }
    }

    /// A constant read only inside an IDVS `if` moves to the start of the
    /// `if`'s block (the dominance tree's least common ancestor of its
    /// uses). deqp_cfold2_zero_operand_rcp_inf (vertex), the nir_opt_sink of
    /// bi_optimize_late (bifrost_nir.c:380).
    #[test]
    fn a_constant_sinks_into_the_if_that_uses_it() {
        check(
            Stage::Vertex,
            A_CONSTANT_SINKS_INTO_THE_IF_THAT_USES_IT_BEFORE,
            Some(A_CONSTANT_SINKS_INTO_THE_IF_THAT_USES_IT_AFTER),
            &mut |sh: &mut Shader| opt_sink(sh, move_options::PAN_LATE),
        );
    }

    const A_CONSTANT_SINKS_INTO_THE_IF_THAT_USES_IT_BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000001)
    32x3   %2 = @load_ubo (%1 (0x1), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32     %3 = load_const (0x47000000 = 32768.000000 = 1191182336)
    32     %4 = mov %2.x
    32     %5 = mov %2.y
    32     %6 = mov %2.z
    32     %7 = @load_shader_output_pan
    32     %8 = iand %7, %1 (0x1)
    32     %9 = ine_pan %8, %0 (0x0)
                // succs: b1 b2
    if %9 {
        block b1:   // preds: b0
        32    %10 = @load_idvs_output_buf_index_pan
        32    %11 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %12 = @lea_buf_pan (%11 (0x3d000000), %10)
        64    %13 = pack_64_2x32 %12
                    @store_global (%4, %13) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %14 = load_const (0x0000000000000004)
        64    %15 = iadd %14 (0x4), %13
                    @store_global (%5, %15) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %16 = load_const (0x0000000000000008)
        64    %17 = iadd %16 (0x8), %13
                    @store_global (%6, %17) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %18 = load_const (0x000000000000000c = 12)
        64    %19 = iadd %18 (0xc), %13
                    @store_global (%3 (0x47000000), %19) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";

    const A_CONSTANT_SINKS_INTO_THE_IF_THAT_USES_IT_AFTER: &str = r"decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000001)
    32     %2 = @load_shader_output_pan
    32     %3 = iand %2, %1 (0x1)
    32     %4 = ine_pan %3, %0 (0x0)
                // succs: b1 b2
    if %4 {
        block b1:   // preds: b0
        32x3   %5 = @load_ubo (%1 (0x1), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
        32     %6 = load_const (0x47000000 = 32768.000000 = 1191182336)
        32     %7 = mov %5.x
        32     %8 = mov %5.y
        32     %9 = mov %5.z
        32    %10 = @load_idvs_output_buf_index_pan
        32    %11 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %12 = @lea_buf_pan (%11 (0x3d000000), %10)
        64    %13 = pack_64_2x32 %12
                    @store_global (%7, %13) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %14 = load_const (0x0000000000000004)
        64    %15 = iadd %14 (0x4), %13
                    @store_global (%8, %15) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %16 = load_const (0x0000000000000008)
        64    %17 = iadd %16 (0x8), %13
                    @store_global (%9, %17) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %18 = load_const (0x000000000000000c = 12)
        64    %19 = iadd %18 (0xc), %13
                    @store_global (%6 (0x47000000), %19) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
}
