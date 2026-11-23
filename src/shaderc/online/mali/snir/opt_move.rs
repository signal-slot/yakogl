// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2016 Intel Corporation
// SPDX-FileCopyrightText: 2019 Valve Corporation
// Derived from Mesa 26.2.1 src/compiler/nir/nir_opt_move.c (MIT; holders
// from that file's header). The upstream part stays under its licence
// (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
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
//! ([`super::opt_sink`]). One block here: more are refused by name (the
//! pass is per block, but the core builds no control flow to test it on,
//! and the late call runs on a vertex shader with the IDVS `if`, see
//! `opt_sink`). With one block there is no jump and no following `if`.

use super::opt_sink::{can_move_instr, check_options};
use super::{metadata, BlockId, Cursor, InstrId, Kind, Parent, PassError, Shader};

const PASS: &str = "nir_opt_move";

/// `nir_opt_move_block` (:52-128) on a block without a jump or a
/// following `if`.
fn opt_move_block(sh: &mut Shader, block: BlockId, options: u32) -> Result<bool, PassError> {
    let mut progress = false;
    let mut last_instr = InstrId::NONE;
    let mut index = 1;
    let mut i = sh.block_last_instr(block);
    while !i.is_none() {
        let prev = sh.instr_prev(i);
        sh.instr_mut(i).index = index;
        index += 1;

        /* Moving past export_amd or begin_invocation_interlock (:72-80):
         * neither is in the intrinsic table. */
        if !can_move_instr(sh, i, options)? {
            i = prev;
            continue;
        }

        /* The first user in this block. */
        let mut first_user = last_instr;
        for s in sh.foreach_use(sh.instr(i).def) {
            let Parent::Instr(user) = sh.src_parent(s) else { continue };
            if matches!(sh.instr(user).kind, Kind::Phi) || sh.instr(user).block != block {
                continue;
            }
            if first_user.is_none() || sh.instr(user).index > sh.instr(first_user).index {
                first_user = user;
            }
        }

        if !first_user.is_none() {
            /* Before the users of the same number, to keep their order. */
            while sh.instr(sh.instr_prev(first_user)).index == sh.instr(first_user).index {
                first_user = sh.instr_prev(first_user);
            }
            if sh.instr_prev(first_user) == i {
                i = prev;
                continue;
            }
            sh.exec_node_move(Cursor::BeforeInstr(first_user), i)?;
            let k = sh.instr(first_user).index;
            sh.instr_mut(i).index = k;
            progress = true;
            i = prev;
            continue;
        }

        /* No user in this block: to the end of it. */
        if i == sh.block_last_instr(block) {
            i = prev;
            continue;
        }
        sh.exec_node_move(Cursor::AfterBlock(block), i)?;
        sh.instr_mut(i).index = 0;
        last_instr = i;
        progress = true;
        i = prev;
    }
    Ok(progress)
}

/// `nir_opt_move` (:130-160): true when an instruction moved.
pub fn opt_move(sh: &mut Shader, options: u32) -> Result<bool, PassError> {
    check_options(PASS, options)?;
    let block = sh.one_block(PASS)?;
    /* Every refusal of can_move_instr before the first move. */
    for i in sh.block_instrs(block) {
        can_move_instr(sh, i, options)?;
    }
    let progress = opt_move_block(sh, block, options)?;
    if progress {
        sh.progress(true, metadata::CONTROL_FLOW | metadata::LIVE_DEFS);
    } else {
        sh.progress(true, !metadata::INSTR_INDEX);
    }
    Ok(progress)
}

#[cfg(test)]
mod tests {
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
}
