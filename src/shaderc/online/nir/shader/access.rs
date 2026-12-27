// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2014 Connor Abbott
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c
// Upstream-Copyright: Copyright (C) 2014, 2019 Intel Corporation (nir.c)
// Upstream-Copyright: Copyright (C) 2014 Connor Abbott (nir.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The shader's creation (`nir_shader_create`) and its accessors: the
//! arena entries of defs, instructions, sources, blocks, cf nodes,
//! variables, structure types, texture data and constants.

use super::super::*;

impl<'r, 'a> Shader<'r, 'a> {
    /// `nir_shader_create` and `nir_function_impl_create_bare`
    /// (nir.c:679-709): the start block in the body, linked to the end
    /// block.
    pub fn new(arena: &'r Arena<'a>, stage: Stage) -> Result<Shader<'r, 'a>, MaliError> {
        let mut sh = Shader {
            arena,
            stage,
            flrp_lowered: false,
            scratch_size: 0,
            lowered_for: None,
            link_opts_run: false,
            sysvals: None,
            imp: Impl {
                body: CfList { first: CfId::NONE, last: CfId::NONE },
                end_block: BlockId::NONE,
                ssa_alloc: 0,
                valid_metadata: 0,
            },
            defs: AVec::new(),
            instrs: AVec::new(),
            srcs: AVec::new(),
            blocks: AVec::new(),
            cfs: AVec::new(),
            preds: AVec::new(),
            consts: AVec::new(),
            ixs: AVec::new(),
            texs: AVec::new(),
            vars: AVec::new(),
            structs: AVec::new(),
            packed: (0, 0, 0),
        };
        let start = sh.block_create(CfId::NONE)?;
        let end = sh.block_create(CfId::NONE)?;
        sh.imp.end_block = end;
        let cf = sh.block(start).cf;
        sh.imp.body = CfList { first: cf, last: cf };
        sh.blocks[start.ix()].succ[0] = end;
        sh.block_add_pred(end, start)?;
        Ok(sh)
    }

    pub fn def(&self, d: DefId) -> &Def {
        &self.defs[d.ix()]
    }

    /// A def's own fields, for a pass that changes them in place as Mesa
    /// writes `def->num_components` (nir_opt_shrink_vectors.c:126, :356);
    /// the use list is not reachable through it.
    pub fn def_mut(&mut self, d: DefId) -> &mut Def {
        &mut self.defs[d.ix()]
    }

    pub fn instr(&self, i: InstrId) -> &Instr {
        &self.instrs[i.ix()]
    }

    pub fn instr_mut(&mut self, i: InstrId) -> &mut Instr {
        &mut self.instrs[i.ix()]
    }

    /// Room for `defs` more defs and `srcs` more sources, and no more than
    /// that: the two tables [`Shader::compact`] packed double on their next
    /// entry otherwise (the instruction table, at the far end of the
    /// scratch, grows by a quarter where it is).
    pub(in crate::shaderc::online) fn reserve_values(&mut self, defs: usize, srcs: usize) -> Result<(), MaliError> {
        self.defs.reserve_exact(self.arena, defs).map_err(|_| MaliError::OutOfScratch)?;
        self.srcs.reserve_exact(self.arena, srcs).map_err(|_| MaliError::OutOfScratch)
    }

    /// How many instructions were made (an array by [`InstrId`]).
    pub fn num_instrs(&self) -> usize {
        self.instrs.len()
    }

    /// The source `s`, unpacked ([`Src`]).
    #[inline]
    pub fn src(&self, s: SrcId) -> Src {
        let c = &self.srcs[s.ix()];
        Src {
            def: c.def,
            parent: c.parent(),
            linked: c.linked(),
            next_src: c.next_src,
            swizzle: c.swizzle(),
            pred: c.pred(),
            tex_src_type: c.tex_src_type(),
        }
    }

    /// Give an ALU's source `s` the swizzle `swizzle` (`nir_alu_src::
    /// swizzle`). The def and the use links change only through
    /// [`Shader::src_rewrite`]. A defect, and nothing changes, for a
    /// channel of 16 or more, or for a swizzle other than the identity on a
    /// phi's or a texture's source, which have none in NIR.
    pub fn set_src_swizzle(&mut self, s: SrcId, swizzle: [u8; 16]) -> Result<(), MaliError> {
        if self.srcs[s.ix()].set_swizzle(swizzle) {
            Ok(())
        } else {
            Err(MaliError::Defect(super::Defect::IrIndex))
        }
    }

    /// Give a phi's source `s` the predecessor `pred` (`nir_phi_src::
    /// pred`). A defect, and nothing changes, on a source with a swizzle
    /// other than the identity.
    pub fn set_src_pred(&mut self, s: SrcId, pred: BlockId) -> Result<(), MaliError> {
        if self.srcs[s.ix()].set_pred(pred) {
            Ok(())
        } else {
            Err(MaliError::Defect(super::Defect::IrIndex))
        }
    }

    /// `nir_tex_src::src_type` of a texture's source, as
    /// [`Shader::set_src_pred`].
    pub(in super::super) fn set_src_tex_type(&mut self, s: SrcId, t: TexSrcType) -> Result<(), MaliError> {
        if self.srcs[s.ix()].set_tex_src_type(t) {
            Ok(())
        } else {
            Err(MaliError::Defect(super::Defect::IrIndex))
        }
    }

    /// The def a source reads (`src->ssa`).
    pub fn src_def(&self, s: SrcId) -> DefId {
        self.srcs[s.ix()].def
    }

    pub fn src_parent(&self, s: SrcId) -> Parent {
        self.srcs[s.ix()].parent()
    }

    /// `nir_src_is_if`.
    pub fn src_is_if(&self, s: SrcId) -> bool {
        self.srcs[s.ix()].is_if()
    }

    pub fn block(&self, b: BlockId) -> &Block {
        &self.blocks[b.ix()]
    }

    pub fn cf(&self, c: CfId) -> &Cf {
        &self.cfs[c.ix()]
    }

    pub fn block_mut(&mut self, b: BlockId) -> &mut Block {
        &mut self.blocks[b.ix()]
    }

    pub fn cf_mut(&mut self, c: CfId) -> &mut Cf {
        &mut self.cfs[c.ix()]
    }

    pub fn var(&self, v: VarId) -> &Var<'a> {
        &self.vars[v.ix()]
    }

    /// A variable's fields, which passes change as Mesa's do (a name, a
    /// mode).
    pub fn var_mut(&mut self, v: VarId) -> &mut Var<'a> {
        &mut self.vars[v.ix()]
    }

    /// Take a variable out of its list, as `nir_remove_dead_variables`
    /// does (nir_remove_dead_variables.c:155-157): its mode becomes 0, the
    /// mark Mesa reads for "dead", and no walk of a mode finds it again.
    pub fn var_remove(&mut self, v: VarId) {
        self.vars[v.ix()].mode = 0;
    }

    pub fn num_vars(&self) -> u32 {
        self.vars.len() as u32
    }

    // ---- structure types ----

    /// A new structure type named `name`, with no field yet.
    pub fn struct_create(&mut self, name: &'a str) -> Result<StructId, MaliError> {
        let n = self.structs.len();
        let id = u16::try_from(n).map_err(|_| MaliError::OutOfScratch)?;
        self.structs.push(self.arena, StructEntry::Struct { name, whole: false }).map_err(oos)?;
        Ok(StructId(id))
    }

    /// The structure type named `name`, if the shader has one.
    pub fn struct_by_name(&self, name: &str) -> Option<StructId> {
        (0..self.structs.len()).find_map(|k| match self.structs[k] {
            StructEntry::Struct { name: n, .. } if n == name => Some(StructId(k as u16)),
            _ => None,
        })
    }

    /// `glsl_get_type_name` of a structure.
    pub fn struct_name(&self, s: StructId) -> &'a str {
        match self.structs[usize::from(s.0)] {
            StructEntry::Struct { name, .. } => name,
            StructEntry::Field { .. } => unreachable!("a StructId names a structure entry"),
        }
    }

    /// Mark `s` as made with every field in declaration order (its
    /// layout known, [`StructEntry`]).
    pub fn struct_complete(&mut self, s: StructId) {
        if let StructEntry::Struct { whole, .. } = &mut self.structs[usize::from(s.0)] {
            *whole = true;
        }
    }

    /// Whether `s` has every field in declaration order
    /// ([`Shader::struct_complete`]).
    pub fn struct_is_whole(&self, s: StructId) -> bool {
        matches!(self.structs[usize::from(s.0)], StructEntry::Struct { whole: true, .. })
    }

    /// The fields of `s` in index order: (name, type).
    fn struct_fields(&self, s: StructId) -> impl Iterator<Item = (&'a str, Type)> + '_ {
        (0..self.structs.len()).filter_map(move |k| match self.structs[k] {
            StructEntry::Field { owner, name, ty } if owner == s => Some((name, ty)),
            _ => None,
        })
    }

    /// The field `index` of `s` (`glsl_get_struct_elem_name`,
    /// `glsl_get_struct_field`).
    pub fn struct_field(&self, s: StructId, index: u32) -> Option<(&'a str, Type)> {
        self.struct_fields(s).nth(index as usize)
    }

    /// The index of the field `name` of `s` (`glsl_get_field_index`).
    pub fn struct_field_index(&self, s: StructId, name: &str) -> Option<u32> {
        self.struct_fields(s).position(|f| f.0 == name).map(|k| k as u32)
    }

    /// How many fields of `s` the shader knows (not `glsl_get_length` of
    /// it: a print names only the fields a deref reaches).
    pub fn struct_num_known_fields(&self, s: StructId) -> u32 {
        self.struct_fields(s).count() as u32
    }

    /// Add the field `name` of type `ty` to `s`, at the next index.
    pub fn struct_field_add(&mut self, s: StructId, name: &'a str, ty: Type) -> Result<u32, MaliError> {
        let index = self.struct_fields(s).count() as u32;
        self.structs.push(self.arena, StructEntry::Field { owner: s, name, ty }).map_err(oos)?;
        Ok(index)
    }

    pub fn tex(&self, n: u32) -> &Tex {
        &self.texs[n as usize]
    }

    pub fn tex_mut(&mut self, n: u32) -> &mut Tex {
        &mut self.texs[n as usize]
    }

    /// A load_const's values, one per component.
    pub fn const_values(&self, i: InstrId) -> &[u64] {
        match self.instr(i).kind {
            Kind::LoadConst { first } => {
                let n = self.def(self.instr(i).def).comps as usize;
                &self.consts.as_slice()[first as usize..first as usize + n]
            }
            _ => &[],
        }
    }

    /// A load_const's values, to change in place as Mesa writes
    /// `instr->value[]` (nir_opt_shrink_vectors.c:441); as many as the def
    /// had components when the instruction was made.
    pub fn const_values_mut(&mut self, i: InstrId) -> &mut [u64] {
        match self.instr(i).kind {
            Kind::LoadConst { first } => {
                let n = self.def(self.instr(i).def).comps as usize;
                &mut self.consts.as_mut_slice()[first as usize..first as usize + n]
            }
            _ => &mut [],
        }
    }

    /// An intrinsic's `const_index` slots, as many as its opcode names
    /// (`NirIntrinsicInfo::num_index_slots`); none for another
    /// instruction.
    pub fn const_indices(&self, i: InstrId) -> &[i32] {
        match self.instr(i).kind {
            Kind::Intrinsic { op, const_index, .. } => {
                let at = const_index.0 as usize;
                &self.ixs.as_slice()[at..at + op.info().num_index_slots as usize]
            }
            _ => &[],
        }
    }

    /// [`Shader::const_indices`], to change in place.
    pub fn const_indices_mut(&mut self, i: InstrId) -> &mut [i32] {
        match self.instr(i).kind {
            Kind::Intrinsic { op, const_index, .. } => {
                let at = const_index.0 as usize;
                &mut self.ixs.as_mut_slice()[at..at + op.info().num_index_slots as usize]
            }
            _ => &mut [],
        }
    }

    /// The instruction that defines `d` (`nir_def_instr`).
    pub fn def_instr(&self, d: DefId) -> InstrId {
        self.def(d).instr
    }

    /// `nir_block_num_preds` and the predecessors in their array's order.
    pub fn block_preds(&self, b: BlockId) -> &[BlockId] {
        let bl = self.block(b);
        &self.preds.as_slice()[bl.preds_at as usize..(bl.preds_at + bl.num_preds) as usize]
    }
}
