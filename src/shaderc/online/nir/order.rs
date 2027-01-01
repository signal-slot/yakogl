// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The checks every build makes of a translated shader: no instruction and
//! no `if` reads a value whose instruction comes after it, and no compiler
//! temporary is read ahead of a store to it.
//!
//! The translation moves instructions (a temporary's statement goes ahead of
//! the expression it was found in), and one that leaves an operand behind
//! makes a program that reads a register nobody wrote. Such a shader is
//! refused, by name, in a product build too; validate.rs, which knows the
//! paths through the blocks as well, is a tested build's.

use super::*;
use crate::shaderc::online::arena::ArenaError;

/// The bit of [`Instr::pass_flags`] that marks an instruction
/// [`Shader::computed_in_order`] has passed. The other bits may hold marks a
/// later pass reads (lower_vars_to_ssa.rs, its pieces' `mov`s) and stay.
const PASSED: u8 = 1;

/// What [`Shader::temporaries_in_order`] knows of a variable.
#[derive(Clone, Copy)]
struct Seen {
    /// `None` before its first access; then whether the check is its.
    checked: Option<bool>,
    read: bool,
    /// The lanes stored so far, four bits for each column.
    stored: u16,
}

impl Shader<'_, '_> {
    /// Every value is made, in the order of the body, before it is read. One
    /// walk, which marks with [`PASSED`] each instruction it has passed, for
    /// a shader without phis, which read a value of a loop's end at its
    /// head. The bit is cleared before the walk, whatever was in it, and
    /// after it; the rest of [`Instr::pass_flags`] is not written.
    pub(super) fn computed_in_order(&mut self) -> bool {
        self.clear_passed();
        let ordered = self.walk_in_order();
        self.clear_passed();
        ordered
    }

    fn walk_in_order(&mut self) -> bool {
        let mut b = self.start_block();
        while !b.is_none() {
            let mut i = self.block(b).first;
            while !i.is_none() {
                if !self.instr_srcs(i).all(|s| self.passed(s)) {
                    return false;
                }
                self.instrs[i.ix()].pass_flags |= PASSED;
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

    fn clear_passed(&mut self) {
        let mut b = self.start_block();
        while !b.is_none() {
            let mut i = self.block(b).first;
            while !i.is_none() {
                self.instrs[i.ix()].pass_flags &= !PASSED;
                i = self.instr_next(i);
            }
            b = self.block_cf_tree_next(b);
        }
    }

    /// No temporary the compiler made is read, in the order of the body,
    /// ahead of the first store to one of its lanes. The values' order does
    /// not show it: a statement moved ahead of the stores of a temporary it
    /// reads (a constructor's lanes, a call's result) reads the variable,
    /// which is there, but holds nothing yet. The source can read a variable
    /// of its own like that; `declared` says which names are those, and a
    /// temporary of such a name is not checked.
    pub(super) fn temporaries_in_order(&self, declared: impl Fn(&str) -> bool) -> Result<bool, ArenaError> {
        let new = Seen { checked: None, read: false, stored: 0 };
        let seen = self.arena.alloc_filled(self.num_vars() as usize, new)?;
        let ordered = self.stored_before_read(seen, declared);
        // SAFETY: `seen` is this function's own and is not used again.
        unsafe { self.arena.give_back(seen) };
        Ok(ordered)
    }

    fn stored_before_read(&self, seen: &mut [Seen], declared: impl Fn(&str) -> bool) -> bool {
        let mut b = self.start_block();
        while !b.is_none() {
            let mut i = self.block(b).first;
            while !i.is_none() {
                let at = i;
                i = self.instr_next(i);
                let Kind::Intrinsic { op: op @ (NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref), .. } =
                    self.instr(at).kind
                else {
                    continue;
                };
                /* the variable, and the lane the access starts at: `None` for
                 * a member of a structure or a run-time index */
                let mut d = self.def_instr(self.src_def(self.instr_src(at, 0)));
                let mut start = Some(0);
                while !deref::parent(self, d).is_none() {
                    let of = deref::parent(self, d);
                    let array = deref::deref(self, d).deref_type == DerefType::Array;
                    let stride = if deref::deref(self, of).ty.cols > 1 { 4 } else { 1 };
                    let index = if array { deref::const_index(self, d).filter(|&c| c < 4) } else { None };
                    start = start.zip(index).map(|(s, c)| s + stride * c as u32);
                    d = of;
                }
                let v = deref::deref(self, d).var;
                let state = &mut seen[v.ix()];
                let checked = *state.checked.get_or_insert_with(|| {
                    let var = self.var(v);
                    var.mode == mode::FUNCTION_TEMP && var.ty.array == 0 && !declared(var.name)
                });
                if !checked {
                    continue;
                }
                if op == NirIntrinsic::LoadDeref {
                    state.read = true;
                    continue;
                }
                let mask = self.index(at, NirIndex::WriteMask).unwrap_or(15) as u16 & 15;
                let lanes = start.map_or(!0, |s| mask << s);
                if state.read && lanes & !state.stored != 0 {
                    return false;
                }
                state.stored |= lanes;
            }
            b = self.block_cf_tree_next(b);
        }
        true
    }

    fn passed(&self, s: SrcId) -> bool {
        self.instr(self.def(self.src_def(s)).instr).pass_flags & PASSED != 0
    }
}
