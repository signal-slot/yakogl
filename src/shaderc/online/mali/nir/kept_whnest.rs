// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A loop of a nested kept vertex pair stepping its counter in the header
//! (`while (i++ < n)`, plan #494 item `fix-vsloop-whnest`, S3b contract
//! C-S3B-VSLOOP-WHNEST).

use super::*;

/// Kept loop `s` of a nested pair ([`vs_split_alu_of_phi`]'s `nested`)
/// whose header holds an integer `iadd` of a 32-bit phi and a constant,
/// the step of `while (i++ < n)`, and whose latch holds work
/// (`nir_block_contains_work`), so that `opt_split_alu_of_phi` would split
/// the step: no reference of ours has that form yet, refused.
///
/// The caller calls this only once the latch was found to hold work. A
/// nest whose latches hold none keeps every step in its header, as Mesa
/// 26.2.1 does: the compare of the old counter, then its `iadd`, before
/// the exit branch (`ICMP_OR.s32.ge.m1 r3, r2, u5.w1` then `IADD_IMM.i32
/// r2, r2^, #0x1` before the `BRANCHZ`), the inner loop's pair copied
/// around it (`MOV.i32 r4, r1^` in the inner header, `MOV.i32 r1, r4^`
/// after its exit). That is the walk's unsplit form, byte-equal to Mesa's
/// with the kept-loop cap's words (deqp_loops2_vs_wh_{uni,dyn}_nested,
/// deqp_loops2_vs_wh_{uni,dyn}_nested_sequence and the do-while
/// `nested_tricky_dataflow_2` pair deqp_loopvs_do_uni_* and
/// deqp_vsloop_do_dyn_*; tests/mali_s3b_vsloop_whnest.rs).
pub(super) fn vs_whnest_split_refused(vs: &Nir<'_>, s: &KeptLoop<'_>, nested: bool) -> Result<(), MaliError> {
    let stepped = (s.first..vs.n).any(|j| {
        vs.block[j] == s.header
            && matches!(vs.nodes[j], NirNode { kind: Kind::Alu(Alu::Iadd), src: [Val::Lane(p, 0), Val::Const(_), _], .. }
                if s.phis[..s.nphi].iter().any(|q| q.0 == p && q.2 & VS_PAIR == 0))
    });
    if nested && stepped {
        return Err(MaliError::LoopVertex);
    }
    Ok(())
}
