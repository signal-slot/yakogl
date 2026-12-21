// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// SPDX-FileCopyrightText: 2021 Google
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.c
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom and Copyright (C) 2021 Google (nir_builder.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The [`Builder`]'s constructors (nir_builder.c).

use super::super::*;

impl<'s, 'r, 'a> Builder<'s, 'r, 'a> {
    /// `nir_builder_at`.
    pub fn at(sh: &'s mut Shader<'r, 'a>, cursor: Cursor) -> Builder<'s, 'r, 'a> {
        Builder { sh, cursor, fp_math_ctrl: 0, constant_fold_alu: false }
    }

    /// `nir_builder_instr_insert`.
    pub fn insert(&mut self, i: InstrId) -> Result<(), MaliError> {
        self.sh.instr_insert(self.cursor, i)?;
        self.cursor = Cursor::AfterInstr(i);
        Ok(())
    }

    /// `nir_build_alu` and `nir_builder_alu_instr_finish_and_insert`
    /// (nir_builder.c:69-133): the def's components from the unsized
    /// inputs, its bit size from the output type or the first unsized
    /// input, 32 when neither says. With `constant_fold_alu` the new
    /// instruction is folded first (`nir_try_constant_fold_alu`,
    /// :125-131): when it folds, the fold's def (built at the cursor) is
    /// returned and the instruction is never inserted.
    pub fn alu(&mut self, op: NirOp, srcs: &[AluSrc]) -> Result<DefId, MaliError> {
        self.alu_comps(op, 0, srcs)
    }

    /// [`Builder::alu`] with the def's component count given (0: from the
    /// sources): what a pass that builds `nir_alu_instr` itself and reads
    /// through swizzles makes (a scalar `fmul` of `%1.x`, `%6`).
    pub fn alu_comps(&mut self, op: NirOp, comps: u8, srcs: &[AluSrc]) -> Result<DefId, MaliError> {
        let info = op.info();
        debug_assert_eq!(srcs.len(), info.num_inputs as usize);
        let mut comps = if comps != 0 { comps } else { info.output_size };
        if comps == 0 {
            for (k, s) in srcs.iter().enumerate() {
                if info.input_sizes[k] == 0 {
                    comps = comps.max(self.sh.def(s.def).comps);
                }
            }
        }
        let mut bits = AluType(info.output_type).size();
        if bits == 0 {
            for (k, s) in srcs.iter().enumerate() {
                if AluType(info.input_types[k]).size() == 0 {
                    bits = self.sh.def(s.def).bits;
                    break;
                }
            }
        }
        if bits == 0 {
            bits = 32;
        }
        let i = self.sh.alu_create(op, srcs, comps, bits)?;
        if let Kind::Alu { ref mut fp_math_ctrl, .. } = self.sh.instrs[i.ix()].kind {
            /* nir_op_valid_fp_math_ctrl */
            *fp_math_ctrl = self.fp_math_ctrl & info.valid_fp_math_ctrl;
        }
        if self.constant_fold_alu {
            if let Some(d) = opt_constant_folding::try_constant_fold_alu(self, i, op)? {
                return Ok(d);
            }
        }
        self.insert(i)?;
        Ok(self.sh.instr(i).def)
    }

    /// `nir_build_imm`: a load_const of `values`, one per component.
    pub fn load_const(&mut self, bits: u8, values: &[u64]) -> Result<DefId, MaliError> {
        let i = self.sh.load_const_create(bits, values)?;
        self.insert(i)?;
        Ok(self.sh.instr(i).def)
    }

    /// `nir_imm_int` / `nir_imm_intN_t` of one component.
    pub fn imm(&mut self, bits: u8, v: u64) -> Result<DefId, MaliError> {
        self.load_const(bits, &[v])
    }

    /// `nir_imm_float`.
    pub fn imm_f32(&mut self, v: f32) -> Result<DefId, MaliError> {
        self.load_const(32, &[v.to_bits() as u64])
    }

    /// `nir_undef` (nir_builder.h:359-370): the `undef` goes at the top of
    /// the impl, not at the cursor (`nir_builder_instr_insert_at_top`,
    /// nir_builder.c:514-525); the cursor moves after it only when it was
    /// at the top.
    pub fn undef(&mut self, comps: u8, bits: u8) -> Result<DefId, MaliError> {
        let i = self.sh.undef_create(comps, bits)?;
        let top = self.sh.before_impl();
        let at_top = self.sh.cursors_equal(self.cursor, top);
        self.sh.instr_insert(top, i)?;
        if at_top {
            self.cursor = Cursor::AfterInstr(i);
        }
        Ok(self.sh.instr(i).def)
    }

    /// An intrinsic with its sources and indices; the def (`NONE` without
    /// one) has `dest_components` components, or `num_components` when
    /// that is 0, of `bits`.
    pub fn intrinsic(
        &mut self,
        op: NirIntrinsic,
        num_components: u8,
        bits: u8,
        srcs: &[DefId],
        indices: &[Ix],
    ) -> Result<DefId, MaliError> {
        let info = op.info();
        let dest = if info.has_dest {
            let n = if info.dest_components == 0 { num_components } else { info.dest_components };
            Some((n, bits))
        } else {
            None
        };
        let i = self.sh.intrinsic_create(op, num_components, srcs, dest)?;
        for ix in indices {
            let ok = match *ix {
                Ix::Set(idx, v) => self.sh.set_index(i, idx, v),
                Ix::Io(io) => self.sh.set_io_semantics(i, io),
            };
            debug_assert!(ok, "{:?} has no index {:?}", op, ix);
        }
        self.insert(i)?;
        Ok(self.sh.instr(i).def)
    }

    /// `nir_build_deref_var`.
    pub fn deref_var(&mut self, var: VarId) -> Result<DefId, MaliError> {
        let i = self.sh.deref_var_create(var)?;
        self.insert(i)?;
        Ok(self.sh.instr(i).def)
    }

    /// `nir_push_if` (nir_builder.c:545-552): an `if` at the cursor, the
    /// cursor then at the start of its then list.
    pub fn push_if(&mut self, condition: DefId) -> Result<CfId, MaliError> {
        let nif = self.sh.if_create(condition)?;
        self.sh.cf_node_insert(self.cursor, nif)?;
        self.cursor = Cursor::BeforeBlock(self.sh.if_blocks(nif).first_then);
        Ok(nif)
    }

    /// `nir_push_else` (:555-565) of a given `if`.
    pub fn push_else(&mut self, nif: CfId) {
        self.cursor = Cursor::BeforeBlock(self.sh.if_blocks(nif).first_else);
    }

    /// `nir_pop_if` (:568-577) of a given `if`: the cursor after it.
    pub fn pop_if(&mut self, nif: CfId) {
        self.cursor = self.sh.after_cf_node(nif);
    }

    /// `nir_push_loop` (nir_builder.c:599-606): a loop at the cursor, the
    /// cursor at the start of its body.
    pub fn push_loop(&mut self) -> Result<CfId, MaliError> {
        let lp = self.sh.loop_create()?;
        self.sh.cf_node_insert(self.cursor, lp)?;
        let CfKind::Loop { body, .. } = self.sh.cf(lp).kind else { unreachable!("a loop") };
        self.cursor = self.sh.before_cf_list(body);
        Ok(lp)
    }

    /// `nir_pop_loop` (:623-633) of a given loop: the cursor after it.
    pub fn pop_loop(&mut self, lp: CfId) {
        self.cursor = self.sh.after_cf_node(lp);
    }

    /// `nir_jump` (nir_builder.h:2297-2303): a jump of `kind` at the
    /// cursor.
    pub fn jump(&mut self, kind: JumpKind) -> Result<(), MaliError> {
        let j = self.sh.jump_create(kind)?;
        self.insert(j)
    }
}
