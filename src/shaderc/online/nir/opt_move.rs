// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2016 Intel Corporation
// SPDX-FileCopyrightText: 2019 Valve Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream-Copyright: Copyright (C) 2014, 2016, 2018 Intel Corporation (nir_lower_flrp.c,
//    nir_lower_vars_to_ssa.c, nir_phi_builder.c, nir_deref.c, nir_opt_move.c,
//    nir_remove_dead_variables.c, nir.c)
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c, nir_opt_sink.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_move`: within a block, each instruction of the kinds the
//! options name moves to just before its first user, or to the end of the
//! block when it has none there.
//!
//! The walk is Mesa's (`nir_opt_move_block`, :52-128): backwards, numbering
//! each instruction as it goes; a moved instruction takes its user's
//! number, so instructions moved before one user keep their order; one
//! moved to the end takes 0 and becomes the place the next user-less
//! instruction goes before. The move is in the instruction list alone
//! ([`Shader::exec_node_move`]): use lists do not change.
//!
//! Panfrost's two calls and their options are `opt_sink`'s
//! ([`super::opt_sink`]). The pass is per block, over any control flow: a
//! block's jump stays last (the first place an instruction without a user
//! goes before, :58), and the condition of the `if` after a block is not
//! moved past what it already precedes (:59-60, :89).

use super::opt_sink::{can_move_instr, check_options};
use super::shader::InstrNumbers;
use super::{metadata, BlockId, Cursor, InstrId, Kind, Parent, PassError, Shader};

const PASS: &str = "nir_opt_move";

/// `nir_opt_move_block` (:54-133), its numbers in `num`.
fn opt_move_block(sh: &mut Shader, num: &mut InstrNumbers, block: BlockId, options: u32) -> Result<bool, PassError> {
    let mut progress = false;
    /* nir_block_ends_in_jump (:58) */
    let last = sh.block_last_instr(block);
    let ends_in_jump = !last.is_none() && matches!(sh.instr(last).kind, Kind::Jump { .. });
    let mut last_instr = if ends_in_jump { last } else { InstrId::NONE };
    /* the condition of the `if` after the block stays last (:59-60) */
    let iff = sh.block_following_if(block);
    let mut if_cond_instr = InstrId::NONE;
    if !iff.is_none() {
        if let super::CfKind::If { cond, .. } = sh.cf(iff).kind {
            if_cond_instr = sh.def_instr(sh.src_def(cond));
        }
    }
    let mut index = 1;
    let mut i = sh.block_last_instr(block);
    while !i.is_none() {
        let prev = sh.instr_prev(i);
        num.set(i, index);
        index += 1;

        /* Moving past export_amd or begin_invocation_interlock (:72-80):
         * neither is in the intrinsic table. */
        if !can_move_instr(sh, i, options)? {
            i = prev;
            continue;
        }

        /* The first user in this block. */
        let mut first_user = if i == if_cond_instr { InstrId::NONE } else { last_instr };
        for s in sh.foreach_use(sh.instr(i).def) {
            let Parent::Instr(user) = sh.src_parent(s) else { continue };
            if matches!(sh.instr(user).kind, Kind::Phi) || sh.instr(user).block != block {
                continue;
            }
            if first_user.is_none() || num.get(user) > num.get(first_user) {
                first_user = user;
            }
        }

        if !first_user.is_none() {
            /* Before the users of the same number, to keep their order. */
            while num.get(sh.instr_prev(first_user)) == num.get(first_user) {
                first_user = sh.instr_prev(first_user);
            }
            if sh.instr_prev(first_user) == i {
                i = prev;
                continue;
            }
            sh.exec_node_move(Cursor::BeforeInstr(first_user), i)?;
            num.set(i, num.get(first_user));
            progress = true;
            i = prev;
            continue;
        }

        /* No user in this block: to the end of it. Mesa asserts the
         * block does not end in a jump (:118). */
        if ends_in_jump {
            return Err(PassError::Refused { pass: PASS, shape: "an instruction to move past a block's jump" });
        }
        if i == sh.block_last_instr(block) {
            i = prev;
            continue;
        }
        sh.exec_node_move(Cursor::AfterBlock(block), i)?;
        num.set(i, 0);
        last_instr = i;
        progress = true;
        i = prev;
    }
    Ok(progress)
}

/// `nir_opt_move` (:135-160): true when an instruction moved.
pub fn opt_move(sh: &mut Shader, options: u32) -> Result<bool, PassError> {
    check_options(PASS, options)?;
    /* Every refusal of can_move_instr before the first move. */
    let mut block = sh.start_block();
    while !block.is_none() {
        for i in sh.block_instrs(block) {
            can_move_instr(sh, i, options)?;
        }
        block = sh.block_cf_tree_next(block);
    }
    let mut num = InstrNumbers::new(sh)?;
    let mut progress = false;
    let mut block = sh.start_block();
    while !block.is_none() {
        progress |= opt_move_block(sh, &mut num, block, options)?;
        block = sh.block_cf_tree_next(block);
    }
    num.release(sh.arena);
    if progress {
        sh.progress(true, metadata::CONTROL_FLOW | metadata::LIVE_DEFS);
    } else {
        sh.progress(true, !metadata::INSTR_INDEX);
    }
    Ok(progress)
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    extern crate std;
    use std::vec;

    use super::super::opt_sink::move_options;
    use super::super::parse::printed;
    use super::super::tests::c4_before;
    use super::super::{PassError, Shader, Stage};
    use super::opt_move;
    use crate::shaderc::online::arena::Arena;

    /// [`c4_before`] through `bifrost_postprocess_nir`'s `nir_opt_move`:
    /// Mesa's dumps before and after the pass.
    #[test]
    fn loads_and_constants_move_to_their_users_as_in_mesa() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        c4_before(&mut sh);
        let before = "
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x3f800000 = 1.000000)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32    %2 = load_const (0x00000000)
    32x4  %3 = @load_input (%2 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32    %4 = load_const (0x00000000)
    32    %5 = @load_ubo (%4 (0x0), %4 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32x4  %6 = vec4 %3.x, %3.y, %5, %0 (0x3f800000)
    32    %7 = deref_var &gl_Position (shader_out highp vec4)
    32    %8 = load_const (0x00000000)
               @store_output (%6, %8 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
               // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), before);
        assert_eq!(opt_move(&mut sh, move_options::PAN_POSTPROCESS), Ok(true));
        let after = "
impl main {
    block b0:  // preds:
    32    %0 = deref_var &a_pos (shader_in highp vec4)
    32    %1 = load_const (0x00000000)
    32x4  %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32    %3 = deref_var &gl_Position (shader_out highp vec4)
    32    %4 = load_const (0x00000000)
    32    %5 = load_const (0x3f800000 = 1.000000)
    32    %6 = load_const (0x00000000)
    32    %7 = @load_ubo (%6 (0x0), %6 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32x4  %8 = vec4 %2.x, %2.y, %7, %5 (0x3f800000)
               @store_output (%8, %4 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
               // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), after);
    }

    /// `nir_move_alu` is not ported: a refusal by name.
    #[test]
    fn move_alu_is_refused() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        c4_before(&mut sh);
        let before = printed(&mut sh);
        assert_eq!(
            opt_move(&mut sh, move_options::ALU),
            Err(PassError::Refused { pass: "nir_opt_move", shape: "nir_move_alu or the options that read divergence" })
        );
        assert_eq!(printed(&mut sh), before);
    }

    /// Each block moves its own instructions; the condition of the `if`
    /// after a block stays where it is. deqp_cfold2_zero_operand_rcp_inf
    /// (vertex), the nir_opt_move of bi_optimize_late (bifrost_nir.c:381).
    #[test]
    fn each_block_of_the_idvs_ifs_moves() {
        check(
            Stage::Vertex,
            EACH_BLOCK_OF_THE_IDVS_IFS_MOVES_BEFORE,
            Some(EACH_BLOCK_OF_THE_IDVS_IFS_MOVES_AFTER),
            &mut |sh: &mut Shader| opt_move(sh, move_options::PAN_LATE),
        );
    }

    const EACH_BLOCK_OF_THE_IDVS_IFS_MOVES_BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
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

    const EACH_BLOCK_OF_THE_IDVS_IFS_MOVES_AFTER: &str = r"decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = @load_shader_output_pan
    32     %1 = load_const (0x00000001)
    32     %2 = iand %0, %1 (0x1)
    32     %3 = load_const (0x00000000)
    32     %4 = ine_pan %2, %3 (0x0)
                // succs: b1 b2
    if %4 {
        block b1:   // preds: b0
        32     %5 = @load_idvs_output_buf_index_pan
        32     %6 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2   %7 = @lea_buf_pan (%6 (0x3d000000), %5)
        64     %8 = pack_64_2x32 %7
        32x3   %9 = @load_ubo (%1 (0x1), %3 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
        32    %10 = mov %9.x
                    @store_global (%10, %8) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %11 = load_const (0x0000000000000004)
        64    %12 = iadd %11 (0x4), %8
        32    %13 = mov %9.y
                    @store_global (%13, %12) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %14 = load_const (0x0000000000000008)
        64    %15 = iadd %14 (0x8), %8
        32    %16 = mov %9.z
                    @store_global (%16, %15) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %17 = load_const (0x000000000000000c = 12)
        64    %18 = iadd %17 (0xc), %8
        32    %19 = load_const (0x47000000 = 32768.000000 = 1191182336)
                    @store_global (%19 (0x47000000), %18) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
    /// A block that ends in a `break`: the jump is the first place an
    /// instruction without a user in the block goes before (:58), so the
    /// first constant moves before the `break`, after the second (in b0,
    /// with no jump, the first constant goes to the end). Traced
    /// by hand through Mesa 26.2.1's source.
    #[test]
    fn a_jump_stays_last() {
        check(Stage::Fragment, JUMP_BEFORE, Some(JUMP_AFTER), &mut |sh: &mut Shader| {
            opt_move(sh, move_options::PAN_POSTPROCESS)
        });
    }

    const JUMP_BEFORE: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x00000001)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        1     %2 = ilt %0 (0x0), %1 (0x1)
                   // succs: b2 b3
        if %2 {
            block b2:  // preds: b1
            32    %3 = load_const (0x3f800000 = 1.000000)
            32    %4 = load_const (0x40000000 = 2.000000)
                       break
                       // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3, succs: b1
    }
    block b5:  // preds: b2
    32    %5 = fadd %3 (1.000000), %4 (2.000000)
               // succs: b6
    block b6:
}
";

    const JUMP_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000001)
    32    %1 = load_const (0x00000000)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        1     %2 = ilt %1 (0x0), %0 (0x1)
                   // succs: b2 b3
        if %2 {
            block b2:  // preds: b1
            32    %3 = load_const (0x40000000 = 2.000000)
            32    %4 = load_const (0x3f800000 = 1.000000)
                       break
                       // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3, succs: b1
    }
    block b5:  // preds: b2
    32    %5 = fadd %4 (1.000000), %3 (2.000000)
               // succs: b6
    block b6:
}
";
}
