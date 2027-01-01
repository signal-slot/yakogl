// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The variables: inputs, outputs, uniforms and locals ([`Tx::load`],
//! [`Tx::output_var`], [`Tx::uniform_var`], [`Tx::local_var`]), the
//! `const_temp`s and the initializers ([`Tx::initializers`]), the index of
//! a deref ([`Tx::index`]).

/* the scope this code had in the one file: the parent's imports and items */
use super::*;
use crate::shaderc::online::ir::{self, GlslPrecision as Word};

/// Where a uniform dword is: element, column and lane of its declaration.
#[derive(Clone, Copy, Debug)]
pub(super) struct At {
    pub(super) elem: u16,
    pub(super) col: u8,
    pub(super) lane: u8,
}

/// The uniform declaration `dword_off` is in, and where in it.
pub(super) fn uniform_at(m: &Module<'_>, dword_off: u16) -> Option<(usize, At)> {
    let u = m.uniforms.iter().position(|u| {
        (u32::from(u.dword_off)..u32::from(u.dword_off) + u32::from(u.dwords.max(1))).contains(&u32::from(dword_off))
    })?;
    let d = &m.uniforms[u];
    let (_, _, cols, _) = uniform_type(d.gl_type)?;
    let elems = d.array_len.max(1);
    let elem_dw = d.dwords / elems;
    let col_dw = elem_dw / u16::from(cols);
    if elem_dw == 0 || col_dw == 0 {
        return None;
    }
    let rel = dword_off - d.dword_off;
    let within = rel % elem_dw;
    Some((u, At { elem: rel / elem_dw, col: (within / col_dw) as u8, lane: (within % col_dw) as u8 }))
}

/// Two attributes at one location (a matrix over one location per
/// column): aliased by the program's glBindAttribLocation, which the
/// IR, reading an attribute by its location, cannot tell apart.
pub(super) fn aliased_attributes(m: &Module<'_>) -> Result<(), PassError> {
    let attribs = || m.inputs.iter().filter(|d| d.kind == IoKind::Attribute);
    /* the locations a declaration takes: a matrix's columns */
    let at = |d: &crate::shaderc::online::ir::IoDecl<'_>| {
        let cols = float_type(d.gl_type).map_or(1, |t| t.2);
        u32::from(d.location)..u32::from(d.location) + u32::from(cols)
    };
    for (k, d) in attribs().enumerate() {
        if attribs().skip(k + 1).any(|e| e.name != d.name && at(e).start < at(d).end && at(d).start < at(e).end) {
            return Err(shape("an attribute aliased with another (bound to one location)"));
        }
    }
    Ok(())
}

/// `INTERP_MODE_FLAT` (shader_enums.h).
const INTERP_MODE_FLAT: u8 = 2;

/// (components, rows, columns, base) of an input's or output's type: a
/// float's, or in ES 3.00 an int's or a uint's (int_bool.rs), an
/// attribute's, a flat varying's or a fragment output's.
pub(super) fn io_type(d: &ir::IoDecl<'_>) -> Option<(u8, u8, u8, BaseType)> {
    uniform_type(d.gl_type).filter(|t| t.3 != BaseType::Bool)
}

/// (components, rows, columns) of a float GL type.
pub(super) fn float_type(gl_type: u16) -> Option<(u8, u8, u8)> {
    Some(match gl_type {
        0x1406 => (1, 1, 1),
        0x8B50 => (2, 2, 1),
        0x8B51 => (3, 3, 1),
        0x8B52 => (4, 4, 1),
        0x8B5A => (4, 2, 2),
        0x8B5B => (9, 3, 3),
        0x8B5C => (16, 4, 4),
        /* matCxR: C columns of R rows */
        0x8B65 => (6, 3, 2),
        0x8B66 => (8, 4, 2),
        0x8B67 => (6, 2, 3),
        0x8B68 => (12, 4, 3),
        0x8B69 => (8, 2, 4),
        0x8B6A => (12, 3, 4),
        _ => return None,
    })
}

/// (components, rows, columns, base) of a uniform's GL type: a float one
/// ([`float_type`]), an int or a bool one (int_bool.rs).
pub(super) fn uniform_type(gl_type: u16) -> Option<(u8, u8, u8, BaseType)> {
    match float_type(gl_type) {
        Some((c, r, k)) => Some((c, r, k, BaseType::Float)),
        None => super::int_bool::int_bool_type(gl_type),
    }
}

/// `glsl_precision` of a declaration: 1 highp.
pub(super) const HIGHP: u8 = 1;

/// `gl_vert_attrib` and `gl_varying_slot` / `gl_frag_result` numbers
/// (shader_enums.h) the variables carry; nothing here prints them.
pub(super) const VERT_ATTRIB_GENERIC0: i32 = 15;
/// The location of an attribute variable the link did not place
/// (`attrib_location`): glsl_to_nir's of a variable that has none.
pub const UNPLACED_ATTRIB: i32 = -1;
const VARYING_SLOT_POS: i32 = 0;
const VARYING_SLOT_PSIZ: i32 = 12;
const FRAG_RESULT_COLOR: i32 = 2;
pub(super) const FRAG_RESULT_DATA0: i32 = 4;
/// `gl_MaxDrawBuffers` on Panfrost (8): the elements of gl_FragData.
const FRAG_DATA_ELEMENTS: u32 = 8;

/// The front end's evaluated index of the IR's store `s`, if it is a store
/// to gl_FragData at a run-time index: the int value no instruction reads
/// in the store's statement. The front end folds such a store onto element 0
/// (lower.rs, one draw buffer) and keeps the index's value, unused, right
/// before it (lower.rs `evaluate_and_discard`).
///
/// Mesa keeps GLSL's array of 8 (Panfrost's `MaxDrawBuffers`) and the
/// store at the index through the link: `nir_lower_io_vars_to_temporaries`
/// makes the array a temporary stored at the index and copied out whole
/// at the end, so the fragment shader still reads the index (a varying
/// in it stays paired) when `nir_opt_varyings` runs. Bifrost's
/// `nir_lower_indirect_derefs_to_if_else_trees` on the temporaries (8
/// elements, bifrost_nir.c:975-986) then makes each element written on
/// one path and undefined on the others, so every element's copy-out
/// stores the one value and the index is read no more: the words blend
/// it into each of the 8 render targets (dEQP
/// fragdata.valid_uniform_index and valid_dynamic_index;
/// `panfrost_nir_remove_fragcolor_stores` is for a lowered gl_FragColor
/// only, pan_shader.c:139-142). The translation makes the same store
/// ([`Tx::frag_data_store`]), and the index is kept as a value
/// ([`frag_data_index_uses`]).
pub(super) fn frag_data_index(m: &Module<'_>, s: usize) -> Option<ValueId> {
    let Op::StoreOutput { slot, .. } = *m.instrs.get(s)? else { return None };
    let d = m.outputs.iter().find(|d| d.slot() == slot)?;
    if d.kind != IoKind::Colour || d.name != "gl_FragData" {
        return None;
    }
    for j in (0..s).rev() {
        let op = m.instrs[j];
        if matches!(op, Op::StoreOutput { .. } | Op::StoreLocal { .. } | Op::Discard) {
            break;
        }
        if matches!(op, Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_)) {
            continue;
        }
        let mut read = false;
        for o in &m.instrs[j + 1..] {
            o.for_each_src(|x| read |= x.val.0 as usize == j);
        }
        if !read {
            /* GLSL's array index is an int */
            let v = ValueId(j as u32);
            return (super::int_bool::base_of(m, v) == BaseType::Int).then_some(v);
        }
    }
    None
}

/// Whether a store to the output `slot` is at a run-time index
/// ([`frag_data_index`]).
fn frag_data_stored_indexed(m: &Module<'_>, slot: IoSlot) -> bool {
    (0..m.instrs.len())
        .any(|s| matches!(m.instrs[s], Op::StoreOutput { slot: t, .. } if t == slot) && frag_data_index(m, s).is_some())
}

/// The store to gl_FragData at a run-time index reads its index
/// ([`frag_data_index`]): one use more, so the value is made, as
/// glsl_to_nir makes the array deref's index.
pub(super) fn frag_data_index_uses(m: &Module<'_>, uses: &mut [u16]) {
    for s in 0..m.instrs.len() {
        if let Some(j) = frag_data_index(m, s) {
            if let Some(u) = uses.get_mut(j.0 as usize) {
                *u = u.saturating_add(1);
            }
        }
    }
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The variable of the input declaration `k`, a scalar or vector of
    /// `comps` components.
    pub(super) fn input_var(&mut self, k: usize, comps: u8) -> Result<VarId, PassError> {
        if self.inputs[k].is_none() {
            let d = self.m.inputs[k];
            let location = match d.slot() {
                IoSlot::Attrib(l) => self.attrib_location(l, 1)?,
                _ => self.varying_location(k)?,
            };
            self.inputs[k] = self.io_var(mode::SHADER_IN, &d, comps, 1, 0, location)?;
        }
        Ok(self.inputs[k])
    }

    /// A `const_temp` of `values` (no precision, as glsl_to_nir.cpp:2843
    /// declares it); its initializer is stored at the end
    /// ([`Tx::initializers`]).
    pub(super) fn const_temp(&mut self, base: BaseType, values: &[u64]) -> Result<VarId, PassError> {
        let n = values.len() as u8;
        let var = self.b.sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty: Type::vec(base, n),
            precision: 0,
            location: -1,
            location_frac: 0,
            driver_location: 0,
            interpolation: 0,
            centroid: false,
            name: "const_temp",
        })?;
        let mut c = Const { var, values: [0; 4], n, region: self.region };
        c.values[..values.len()].copy_from_slice(values);
        self.consts.push(self.arena, c).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        Ok(var)
    }

    /// `nir_lower_variable_initializers` (nir_lower_variable_initializers
    /// .c:68-96): the initializers stored at the top of main in the order of
    /// the variables, which is the order glsl_to_nir visits them. A source's
    /// local is declared at the head of the list of statements it is
    /// declared in (ast_to_hir.cpp:6090-6096, `push_head`: the last
    /// declared first), so it is visited where that list starts: the body,
    /// a branch, a loop's body ([`Tx::decls`], cf.rs); glsl_to_nir.cpp
    /// :676-679 keeps its constant initializer. A `const_temp` is made
    /// where glsl_to_nir visits the `ir_constant` and reads it there
    /// (glsl_to_nir.cpp:2833-2847), each read of its own, so in the order
    /// of the reads.
    pub(super) fn initializers(&mut self) -> Result<(), PassError> {
        self.b.cursor = Cursor::BeforeBlock(self.start);
        self.initializers_of(0)
    }

    /// [`Tx::initializers`] of one function at the builder's place: `main`
    /// (`region` 0) or the body of a call (`region` its body plus one,
    /// user_calls.rs `Tx::call_body`), each its own `const_temp`s and
    /// declarations.
    pub(super) fn initializers_of(&mut self, region: u32) -> Result<(), PassError> {
        const LOCAL: u32 = 1 << 31;
        /* a global matrix instruction's `const_temp` (mat_ctor.rs) */
        const MAT: u32 = 1 << 30;
        const PMAT: u32 = 1 << 29;
        let n = self.b.sh.num_vars() as usize;
        let oom = |_| PassError::Mali(MaliError::OutOfScratch);
        /* the work tables are the walk's own, made again in place for each
         * function (`Tx::init_slots`): one table of every variable per
         * call's body held 3.9 MB of the walk on dEQP's
         * uniform_api.random.3 vertex shader */
        let mut slot = core::mem::take(&mut self.init_slots);
        slot.truncate(0);
        slot.reserve(self.arena, n).map_err(oom)?;
        for _ in 0..n {
            slot.push(self.arena, u32::MAX).map_err(oom)?;
        }
        for (k, c) in self.consts.as_slice().iter().enumerate() {
            if c.region == region {
                slot[c.var.0 as usize] = k as u32;
            }
        }
        /* the globals' are `main`'s */
        for (k, c) in self.mat_consts.as_slice().iter().enumerate().filter(|_| region == 0) {
            slot[c.0 .0 as usize] = MAT | k as u32;
        }
        /* a matrix parameter's constant argument (matrix_params.rs) */
        for (k, c) in self.param_mat_consts.as_slice().iter().enumerate() {
            if c.2 == region {
                slot[c.0 .0 as usize] = PMAT | k as u32;
            }
        }
        let mut order = core::mem::take(&mut self.init_order);
        order.truncate(0);
        /* the locals of this function by where they are declared, those of
         * one place in the order of `inits` */
        let mut places = AVec::<'a, (u32, u32, u32, u32)>::new();
        for (k, &(l, _)) in self.inits.iter().enumerate() {
            let (b, after, of) = self
                .decls
                .as_slice()
                .iter()
                .find(|d| d.0 == l)
                .map_or((self.start, InstrId::NONE, 0), |d| (d.1, d.2, d.3));
            if of == region {
                places.push(self.arena, (b.0, after.0, k as u32, l)).map_err(oom)?;
            }
        }
        places.as_mut_slice().sort_unstable();
        /* every block, in program order (cf.rs), of a call's body those
         * from its top on, where the builder is: what the body made is
         * after it */
        let mut b = match self.b.cursor {
            _ if region == 0 => self.start,
            Cursor::BeforeBlock(b) | Cursor::AfterBlock(b) => b,
            Cursor::BeforeInstr(i) | Cursor::AfterInstr(i) => self.b.sh.instr(i).block,
        };
        /* the locals declared at block `b` after the instruction `after` */
        let declared = |order: &mut AVec<'a, u32>, b: BlockId, after: InstrId| -> Result<(), PassError> {
            let places = places.as_slice();
            let first = places.partition_point(|p| (p.0, p.1) < (b.0, after.0));
            for p in places[first..].iter().take_while(|p| (p.0, p.1) == (b.0, after.0)) {
                order.push(self.arena, LOCAL | p.3).map_err(oom)?;
            }
            Ok(())
        };
        while !b.is_none() {
            declared(&mut order, b, InstrId::NONE)?;
            let mut i = self.b.sh.block_first_instr(b);
            while !i.is_none() {
                if let Kind::Deref(d) = self.b.sh.instr(i).kind {
                    let k = slot[d.var.0 as usize];
                    if d.deref_type == DerefType::Var && k != u32::MAX {
                        order.push(self.arena, k).map_err(oom)?;
                        slot[d.var.0 as usize] = u32::MAX;
                    }
                }
                declared(&mut order, b, i)?;
                i = self.b.sh.instr_next(i);
            }
            b = self.b.sh.block_cf_tree_next(b);
        }
        places.release(self.arena);
        self.init_slots = slot;
        let mut consts = 0;
        for &e in order.as_slice() {
            if e & LOCAL != 0 {
                let l = e & !LOCAL;
                /* a matrix local's, column by column (mat_ctor.rs) */
                if self.matrix_local_initializer(l)? {
                    continue;
                }
                let Some(&(_, b)) = self.inits.iter().find(|x| x.0 == l) else { continue };
                let var = self.local_var(l as usize)?;
                let comps = self.b.sh.var(var).ty.vec;
                let deref = self.b.deref_var(var)?;
                /* a bool's is 1-bit (int_bool.rs), a 16-bit local's its fp16
                 * value (precision.rs) */
                let mut values = b.map(u64::from);
                let bits = self.var_bits(var);
                if bits == 16 {
                    Self::half_constant(&mut values[..comps as usize]);
                }
                let value = self.b.load_const(bits, &values[..comps as usize])?;
                self.store_deref(deref, value, comps, (1 << comps) - 1)?;
                continue;
            }
            /* main's own `const_temp`s here; the global instructions'
             * after the globals' constant initializers (statements.rs) */
            if e & MAT != 0 {
                continue;
            }
            if e & PMAT != 0 {
                let (var, values, _) = self.param_mat_consts.as_slice()[(e & !PMAT) as usize];
                self.constant_matrix(var, &values)?;
                continue;
            }
            if (e as usize) < self.wrapper_consts {
                consts += 1;
                continue;
            }
            self.const_initializer(e)?;
            consts += 1;
        }
        if consts != self.consts.as_slice().iter().filter(|c| c.region == region).count() {
            return Err(PassError::Mali(MaliError::Defect(super::super::super::Defect::IrIndex)));
        }
        if region != 0 {
            self.init_order = order;
            return Ok(());
        }
        /* the built-in constants' first (builtin_consts.rs) */
        self.builtin_constant_initializers()?;
        /* the globals' constant initializers in the order of their
         * declarations, vectors (statements.rs) and matrices (mat_ctor.rs)
         * alike, then the global instructions' `const_temp`s */
        let mut matrices = self.global_matrices()?.iter().peekable();
        for &(l, b) in self.globals {
            while let Some(&&(x, values)) = matrices.peek().filter(|g| (g.0.base as u32) < l) {
                self.matrix_constant_initializer(x, &values)?;
                matrices.next();
            }
            let var = self.local_var(l as usize)?;
            let comps = self.b.sh.var(var).ty.vec;
            let deref = self.b.deref_var(var)?;
            /* a 16-bit global's is its fp16 value (precision.rs) */
            let mut values = b.map(u64::from);
            let bits = self.var_bits(var);
            if bits == 16 {
                Self::half_constant(&mut values[..comps as usize]);
            }
            let value = self.b.load_const(bits, &values[..comps as usize])?;
            self.store_deref(deref, value, comps, (1 << comps) - 1)?;
        }
        for &(x, values) in matrices {
            self.matrix_constant_initializer(x, &values)?;
        }
        for &e in order.as_slice() {
            if e & LOCAL == 0 && e & MAT != 0 {
                let (var, values) = self.mat_consts[(e & !MAT) as usize];
                self.constant_matrix(var, &values)?;
            } else if e & LOCAL == 0 && (e as usize) < self.wrapper_consts {
                self.const_initializer(e)?;
            }
        }
        self.init_order = order;
        Ok(())
    }

    /// The initializer of the `const_temp` `k` of [`Tx::consts`].
    fn const_initializer(&mut self, k: u32) -> Result<(), PassError> {
        let c = self.consts[k as usize];
        let deref = self.b.deref_var(c.var)?;
        /* ES 2's int and float are both 32-bit, a bool 1-bit, a lowered
         * tree's float 16-bit (precision.rs) */
        let bits = self.var_bits(c.var);
        let value = self.b.load_const(bits, &c.values[..c.n as usize])?;
        self.store_deref(deref, value, c.n, (1 << c.n) - 1)
    }

    /// A read of a variable: `deref_var` (and the derefs of a column or an
    /// element), then `load_deref` of the whole variable or column.
    pub(super) fn load(&mut self, op: Op) -> Result<Val, PassError> {
        let m = self.m;
        /* a column of a matrix local or input (locals.rs) */
        if let Some(v) = self.matrix_column_read(op)? {
            return Ok(v);
        }
        /* a slot of an array (aggregates.rs) */
        if let Some(v) = self.slot_load(op)? {
            return Ok(v);
        }
        /* a uniform array's element at a run-time index (uniform_index.rs) */
        if let Some(v) = self.uniform_index_load(op)? {
            return Ok(v);
        }
        /* gl_FragCoord, gl_FrontFacing, gl_PointCoord (sysvals.rs) */
        if let Some(v) = self.sysval_load(op)? {
            return Ok(v);
        }
        match op {
            Op::LoadUniform { dword_off, comps } => {
                let (u, at) =
                    uniform_at(m, dword_off).ok_or(shape("a uniform of a type other than float, int or bool"))?;
                let d = m.uniforms[u];
                let (_, rows, cols, base) =
                    uniform_type(d.gl_type).ok_or(shape("a uniform of a type other than float, int or bool"))?;
                /* a structure uniform's member, gl_DepthRange's too
                 * (struct_uniforms.rs) */
                if d.inner <= 1 && d.name.contains('.') && super::struct_uniforms::is_struct_row(d.name) {
                    return self.struct_member_load(u, at, comps);
                }
                if d.inner > 1 || d.name.contains('.') || d.name.starts_with("gl_") {
                    return Err(shape("a struct or built-in uniform"));
                }
                if at.lane + comps > rows {
                    return Err(shape("a uniform read across columns"));
                }
                let var = self.uniform_var(u, rows, cols, base)?;
                /* `u[e][c]`: the column's index, the element's, the
                 * variable, then the two derefs */
                let col = if cols > 1 { Some(self.index(u32::from(at.col))?) } else { None };
                let elem = if d.array_len > 1 { Some(self.index(u32::from(at.elem))?) } else { None };
                let mut deref = self.b.deref_var(var)?;
                for k in [elem, col].into_iter().flatten() {
                    let i = self.b.sh.deref_array_create(deref, k)?;
                    self.b.insert(i)?;
                    deref = self.b.sh.instr(i).def;
                }
                let def = self.load_deref(deref, rows)?;
                let mut swz = [0u8; 4];
                for (k, l) in swz.iter_mut().enumerate() {
                    *l = (at.lane + k as u8).min(rows - 1);
                }
                Ok(Val { def, swz })
            }
            Op::LoadInput { slot, .. } => {
                let k = m.inputs.iter().position(|d| d.slot() == slot).ok_or(shape("an input with no declaration"))?;
                let d = m.inputs[k];
                let (comps, _, cols, _) = io_type(&d).ok_or(shape("an input of a non-square matrix type (ES 3.00)"))?;
                if cols > 1 {
                    return Err(shape(match slot {
                        IoSlot::Attrib(_) => "a matrix attribute",
                        _ => "a matrix input varying",
                    }));
                }
                if !matches!(slot, IoSlot::Attrib(_)) && link_varyings::several_declarations(m.inputs, k) {
                    return Err(shape("an array input varying"));
                }
                let var = self.input_var(k, comps)?;
                let deref = self.b.deref_var(var)?;
                let def = self.load_deref(deref, comps)?;
                Ok(Val { def, swz: [0, 1, 2, 3] })
            }
            Op::LoadLocal { local, index: None, .. } => {
                let var = self.local_var(local.0 as usize)?;
                let comps = self.b.sh.var(var).ty.vec;
                let deref = self.b.deref_var(var)?;
                let def = self.load_deref(deref, comps)?;
                Ok(Val { def, swz: [0, 1, 2, 3] })
            }
            _ => Err(shape("a read of something other than a variable")),
        }
    }

    /// The variable of output `slot`.
    pub(super) fn output_var(&mut self, slot: IoSlot) -> Result<VarId, PassError> {
        let m = self.m;
        let k = m.outputs.iter().position(|d| d.slot() == slot).ok_or(shape("an output with no declaration"))?;
        let d = m.outputs[k];
        let (comps, _, cols, _) = io_type(&d).ok_or(shape("an output of a non-square matrix type (ES 3.00)"))?;
        if cols > 1 {
            return Err(shape("a matrix output"));
        }
        if d.kind == IoKind::Varying && link_varyings::several_declarations(m.outputs, k) {
            return Err(shape("an array output varying"));
        }
        if self.outputs[k].is_none() {
            let location = match d.kind {
                IoKind::Position => VARYING_SLOT_POS,
                IoKind::PointSize => VARYING_SLOT_PSIZ,
                /* gl_FragDepth of ES 3.00 */
                IoKind::Depth => i32::from(super::super::io_fs::FRAG_RESULT_DEPTH),
                IoKind::Colour if d.name == "gl_FragColor" => FRAG_RESULT_COLOR,
                /* GLSL declares gl_FragData as an array of
                 * gl_MaxDrawBuffers vec4s at FRAG_RESULT_DATA0
                 * (builtin_variables.cpp:1376-1377); a store to element 0
                 * at a constant index is nir_lower_io's store_output there,
                 * which nir_lower_fragcolor leaves as it is
                 * (nir_lower_fragcolor.c:60-62): the variable is that
                 * element, or the array if one is stored at a run-time
                 * index (frag_data_index) */
                IoKind::Colour if d.name == "gl_FragData" => FRAG_RESULT_DATA0,
                /* an ES 3.00 fragment `out` at its location, of any type:
                 * `FRAG_RESULT_DATA0` plus the location (ast_to_hir.cpp:3516;
                 * without a qualifier, gl_nir_link_varyings.c:1117-1118
                 * `generic_base`), as `gl_FragData[0]`'s above. The same
                 * program with `gl_FragData[0]` compiles to the same code
                 * (tests/es3_mali_arch7_corpus.rs) */
                IoKind::Colour => FRAG_RESULT_DATA0 + i32::from(d.location),
                IoKind::Varying => self.varying_location(k)?,
                _ => {
                    return Err(shape("an output other than gl_Position, gl_PointSize, a fragment colour or a varying"))
                }
            };
            /* gl_FragData stored at a run-time index: GLSL's array of
             * gl_MaxDrawBuffers (frag_data_index) */
            let array =
                if d.kind == IoKind::Colour && frag_data_stored_indexed(m, slot) { FRAG_DATA_ELEMENTS } else { 0 };
            self.outputs[k] = self.io_var(mode::SHADER_OUT, &d, comps, 1, array, location)?;
        }
        Ok(self.outputs[k])
    }

    /// The store to gl_FragData output `slot` at the run-time index `index`
    /// ([`frag_data_index`]), as glsl_to_nir makes an assignment to
    /// `gl_FragData[i]` (glsl_to_nir.cpp:2916-2929, then :1921-1947): the
    /// array's `deref_var`, its `deref_array` at the index's value, and
    /// `store_deref` of the right-hand side.
    pub(super) fn frag_data_store(&mut self, index: ValueId, slot: IoSlot, src: Src) -> Result<(), PassError> {
        let var = self.output_var(slot)?;
        let comps = self.b.sh.var(var).ty.vec;
        let i = self.value(index, 1)?;
        if self.b.sh.def(i.def).comps != 1 {
            return Err(shape("a gl_FragData index of more than one lane"));
        }
        let i = i.def;
        let d = self.b.deref_var(var)?;
        let x = self.b.sh.deref_array_create(d, i)?;
        self.b.insert(x)?;
        let deref = self.b.sh.instr(x).def;
        let want = self.var_bits(var);
        self.store_to(None, deref, want, comps, src, (1 << comps) - 1, false)
    }

    /// The store of `src` to element 0 of `var`, the array gl_FragData of a
    /// program that also stores at a run-time index: the constant index and
    /// the element's deref at the statement's start (glsl_to_nir.cpp:1918-1919
    /// visits the left-hand side first), then the value. The front end has
    /// one draw buffer, so a constant index is 0.
    pub(super) fn frag_data_first(&mut self, var: VarId, src: Src) -> Result<(), PassError> {
        let comps = self.b.sh.var(var).ty.vec;
        let start = self.statement_start();
        let (deref, _) = self.at(start, |t| {
            let index = t.index(0)?;
            let array = t.b.deref_var(var)?;
            let element = t.b.sh.deref_array_create(array, index)?;
            t.b.insert(element)?;
            Ok(t.b.sh.instr(element).def)
        })?;
        let want = self.var_bits(var);
        self.store_to(None, deref, want, comps, src, (1 << comps) - 1, false)
    }

    /// The location of the stage's varying declaration `k` at this point:
    /// the link's temporary one, -1 for a varying the other stage does not
    /// use ([`Placement::location`]).
    pub(super) fn varying_location(&self, k: usize) -> Result<i32, PassError> {
        match self.place {
            Some(p) => Ok(p.location(self.m.stage, k)),
            /* shader_of refused such a stage (link_varyings::alone) */
            None => Err(shape("a varying, which the link places by the program's other stage (none given)")),
        }
    }

    /// A GLSL IR temporary (`ir_var_temporary`, no precision) of `comps`
    /// floats; the printer numbers a second one of a name (`get_var_name`).
    pub(super) fn temp(&mut self, name: &'a str, comps: u8, precision: u8) -> Result<VarId, PassError> {
        self.var(mode::FUNCTION_TEMP, comps, 1, 0, precision, -1, name)
    }

    /// The index of an array or column deref, GLSL's `ir_constant`: an
    /// int `const_temp`, read (glsl_to_nir.cpp:2833-2847, as for a float
    /// constant). glsl_to_nir evaluates an `ir_dereference_array`'s index
    /// before its array (:2916-2929), so the index is read before the
    /// parent deref.
    pub(super) fn index(&mut self, index: u32) -> Result<DefId, PassError> {
        let var = self.const_temp(BaseType::Int, &[u64::from(index)])?;
        let d = self.b.deref_var(var)?;
        self.load_deref(d, 1)
    }

    /// The variable of uniform `u`, made by [`Tx::declare_uniforms`] in
    /// the order of the declarations (made here for a row that one skips),
    /// of base `base` (a float, an int or a bool: int_bool.rs).
    pub(super) fn uniform_var(&mut self, u: usize, rows: u8, cols: u8, base: BaseType) -> Result<VarId, PassError> {
        if self.uniforms[u].is_none() {
            let d = self.m.uniforms[u];
            let array = if d.array_len > 1 { u32::from(d.array_len) } else { 0 };
            /* an array's row is named `a[0]` */
            let name = d.name.strip_suffix("[0]").unwrap_or(d.name);
            /* a mediump or lowp float uniform is stored at 16 bits
             * (precision.rs) */
            let half = if base == BaseType::Float { self.half_uniform(u, rows, cols, array, name)? } else { None };
            if let Some(v) = half {
                self.uniforms[u] = v;
            } else {
                /* a bool has no precision (ast_to_hir.cpp
                 * `select_gles_precision`); an int has its word, at 32 bits
                 * (no `int16` cap, lower_precision.cpp:172-176) */
                let precision = if base == BaseType::Bool { 0 } else { self.uniform_precision(u)? };
                let var = self.var(mode::UNIFORM, rows, cols, array, precision, -1, name)?;
                self.b.sh.var_mut(var).ty.base = base;
                self.uniforms[u] = var;
            }
        }
        Ok(self.uniforms[u])
    }

    /// A local's function temporary. A compiler temporary (no name) is
    /// `tmp<n>`: the reference's normaliser renames every temporary.
    pub(super) fn local_var(&mut self, l: usize) -> Result<VarId, PassError> {
        if let Some(x) = super::locals::matrix_local(self.m, l) {
            return self.matrix_local_var(x);
        }
        /* a slot of an array is read and written through its chain
         * (aggregates.rs) */
        if super::aggregates::local_slot(self.m, l).is_some() {
            return Err(shape("a slot of an array read or written as a variable of its own"));
        }
        if self.locals.get(l).is_some_and(|v| v.is_none()) {
            let d = self.m.locals[l];
            let name = if d.name.is_empty() { "tmp" } else { d.name };
            /* the front end reads an output back through a local of its
             * name; glsl_to_nir reads the output variable itself
             * (locals.rs) */
            if let Some(slot) = super::locals::shadowed_output(self.m, l) {
                return self.output_var(slot);
            }
            /* a local stored at 16 bits (precision.rs) */
            if let Some(v) = self.half_local(l, name)? {
                self.locals[l] = v;
            } else {
                /* an int or a bool local of its type (int_bool.rs); a bool
                 * has no precision, a compiler temporary's the one its
                 * assignments give it (precision.rs) */
                let base = super::int_bool::local_base(d.ty.scalar);
                /* a call's `return_tmp` has none (glsl_to_nir.cpp
                 * :1817-1819), its `_retval` lower_precision's highp
                 * (lower_precision.cpp:567-571), a bool's too */
                let precision = match (self.roles.get(l), base) {
                    (Some(super::user_calls::Role::Return), _) => 0,
                    /* lower_precision's `lowerp` of a call's result is an
                     * `ir_var_temporary` of no precision
                     * (lower_precision.cpp:545-580) */
                    (Some(super::user_calls::Role::Retval), _) if name == "lowerp" => 0,
                    (Some(super::user_calls::Role::Retval), _) => HIGHP,
                    /* glsl_to_nir's `param`: its parameter's word */
                    (Some(super::user_calls::Role::Param), BaseType::Bool) => 0,
                    (Some(super::user_calls::Role::Param), _) => {
                        match self.m.local_word_of(crate::shaderc::online::ir::LocalId(l as u32)) {
                            Some(w @ (Word::High | Word::Medium | Word::Low)) => w as u8,
                            _ => HIGHP,
                        }
                    }
                    (_, BaseType::Bool) => self.bool_temp_word(l),
                    /* a declared int's word, the default in force where
                     * none is written (mediump in a fragment shader,
                     * ast_to_hir.cpp:2764-2800); stored at 32 bits all the
                     * same (no int16 lowering for this screen) */
                    _ if !d.name.is_empty() => {
                        match self.m.local_word_of(crate::shaderc::online::ir::LocalId(l as u32)) {
                            Some(w @ (Word::High | Word::Medium | Word::Low)) => w as u8,
                            _ => HIGHP,
                        }
                    }
                    _ => HIGHP,
                };
                let var = self.var(mode::FUNCTION_TEMP, d.ty.comps, 1, 0, precision, -1, name)?;
                self.b.sh.var_mut(var).ty.base = base;
                self.locals[l] = var;
            }
        }
        /* its variable gave its place away (user_calls.rs `close_piece`) */
        if self.locals.get(l) == Some(&super::GAVE) {
            self.b.sh.reopen();
            return Err(super::REOPENED);
        }
        self.locals.get(l).copied().ok_or(shape("a local with no declaration"))
    }

    /// The `VERT_ATTRIB_GENERIC` location of the attribute of `cols`
    /// columns the module declares at `l`: the link's when the program
    /// bound it ([`super::shader_of_bound`]), else the source's. An
    /// attribute the link did not place (inactive: its loads stand in dead
    /// code alone, such as a dead alias's in an `if (0 != 0)`) is at
    /// [`UNPLACED_ATTRIB`]: Mesa's compile drops its variable before the
    /// link places anything, and the vertex link refuses one that outlives
    /// its dead inputs' removal (snir pipeline/vs.rs `vs_link_head`).
    pub(super) fn attrib_location(&self, l: u8, cols: u8) -> Result<i32, PassError> {
        let at = match self.bound {
            None => l,
            Some(b) => match b.get(usize::from(l)).copied().flatten() {
                Some(at) => at,
                None => return Ok(UNPLACED_ATTRIB),
            },
        };
        /* VERT_ATTRIB_GENERIC0..15 (shader_enums.h): more attributes
         * alias by glBindAttribLocation, which the source does not say */
        if u32::from(at) + u32::from(cols) > 16 {
            return Err(shape("an attribute past the 16 generic slots (aliased by its binding)"));
        }
        Ok(VERT_ATTRIB_GENERIC0 + i32::from(at))
    }

    /// [`Tx::var`] of the input or output `d` (`vec` components, `cols`
    /// columns, `array` elements) at `location`: of its declared scalar
    /// type and precision, `INTERP_MODE_FLAT` when it is flat and
    /// `centroid` when it is centroid, each stage as it declares it.
    pub(super) fn io_var(
        &mut self,
        mode: u32,
        d: &ir::IoDecl<'a>,
        vec: u8,
        cols: u8,
        array: u32,
        location: i32,
    ) -> Result<VarId, PassError> {
        let (.., base) = io_type(d).ok_or(shape("an input or output of a non-square matrix type (ES 3.00)"))?;
        let id = self.var(mode, vec, cols, array, super::io_precision::of(d)?, location, d.name)?;
        let v = self.b.sh.var_mut(id);
        v.ty.base = base;
        if d.kind == IoKind::Varying && d.interp == ir::INTERP_FLAT {
            v.interpolation = INTERP_MODE_FLAT;
        }
        v.centroid = d.kind == IoKind::Varying && d.interp == ir::INTERP_CENTROID;
        Ok(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn var(
        &mut self,
        mode: u32,
        vec: u8,
        cols: u8,
        array: u32,
        precision: u8,
        location: i32,
        name: &'a str,
    ) -> Result<VarId, PassError> {
        let ty = Type {
            base: BaseType::Float,
            vec: if cols > 1 { vec } else { vec.max(1) },
            cols,
            unsized_array: false,
            array,
        };
        Ok(self.b.sh.var_create(Var {
            mode,
            ty,
            precision,
            location,
            location_frac: 0,
            interpolation: 0,
            centroid: false,
            driver_location: 0,
            name,
        })?)
    }
}
