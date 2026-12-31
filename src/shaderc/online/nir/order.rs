// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The check every build makes of a translated shader: no instruction and no
//! `if` reads a value whose instruction comes after it.
//!
//! The translation moves instructions (a temporary's statement goes ahead of
//! the expression it was found in), and one that leaves an operand behind
//! makes a program that reads a register nobody wrote. Such a shader is
//! refused, by name, in a product build too; validate.rs, which knows the
//! paths through the blocks as well, is a tested build's.

use super::*;

impl Shader<'_, '_> {
    /// Every value is made, in the order of the body, before it is read. One
    /// walk, which marks each instruction it has passed
    /// ([`Instr::pass_flags`], 0 when made; a pass that reads them sets them
    /// first); for a shader no pass has marked, and without phis, which read
    /// a value of a loop's end at its head.
    pub(super) fn computed_in_order(&mut self) -> bool {
        let mut b = self.start_block();
        while !b.is_none() {
            let mut i = self.block(b).first;
            while !i.is_none() {
                if !self.instr_srcs(i).all(|s| self.passed(s)) {
                    return false;
                }
                self.instrs[i.ix()].pass_flags = 1;
                i = self.instr_next(i);
            }
            let next = self.block_following_if(b);
            if !next.is_none() {
                if let CfKind::If { cond, .. } = self.cf(next).kind {
                    if !self.passed(cond) {
                        return false;
                    }
                }
            }
            b = self.block_cf_tree_next(b);
        }
        true
    }

    fn passed(&self, s: SrcId) -> bool {
        self.instr(self.def(self.src_def(s)).instr).pass_flags != 0
    }
}
