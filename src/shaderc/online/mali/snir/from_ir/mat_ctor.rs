// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Matrix constructors (#25304): a global matrix whose initializer is a
//! constructor of constants (`const highp mat2 in0 = mat2(0.6, 0.7, -1.0,
//! 0.4);`, and the same without `const`).
//!
//! The front end stores such a global's columns at the top of `main` from
//! the folded constructor (lower.rs `declare_globals`, [`Origin::Column`]
//! of a constructor). GLSL makes the initializer two things, read off
//! Mesa's print before the first `nir_lower_vars_to_ssa` (hand case
//! `global_constant_matrices`):
//!
//! - the variable's constant initializer (ast_to_hir.cpp:4904), which
//!   `nir_lower_variable_initializers` stores at the top of `main` after
//!   `main`'s own locals' (gl_nir_linker.c:148: the shader's variables
//!   first with the cursor at the top of the function, then its locals with
//!   the cursor at the top again, nir_lower_variable_initializers.c
//!   :61-121), column by column (`build_constant_load`, :28-57: a
//!   `load_const` index, `deref_array`, the column's `load_const` and its
//!   store);
//! - the assignment of the global's initializer, `assignment_tmp =
//!   constant; g = assignment_tmp;` (ast_to_hir.cpp `do_assignment`),
//!   which runs where the global initializers run, inlined at the start of
//!   `main` after its initializers: the constant's own `const_temp` (of the
//!   matrix type, no precision) initialized first, then the two copies,
//!   each lowered column by column as `nir_lower_var_copies` does
//!   (locals.rs [`Tx::copy`]), one global after the other in the order of
//!   their declarations.
//!
//! The global's own reads are those of any matrix local (locals.rs). An
//! operation of such globals and constants alone (`in0 / in1`), and a
//! column of one read at a constant index (`in0[1]`), are refused: for a
//! `const` global ast_to_hir folds them to a constant (and a declaration
//! they initialize gets it as its constant initializer, ast_to_hir.cpp
//! :4904), the IR does not say which globals are `const`, and the reads of
//! global constants are the statement-forms work's (#25303).

use super::locals::{matrix_local, MatLocal};
/* the parent's imports and items, as the other files of the translation */
use super::*;

/// The global matrix whose column 0 is local `base` (of `cols` columns),
/// stored whole once by the assignment whose first store is instruction
/// `first`, a constructor of constants only: its columns' values, or
/// `None` for any other matrix.
pub(super) fn global_constant(m: &Module<'_>, first: usize, cols: u8) -> Option<[[u32; 4]; 4]> {
    let mut values = [[0u32; 4]; 4];
    for j in 0..usize::from(cols) {
        let Some(&Op::StoreLocal { local, src, index: None, .. }) = m.instrs.get(first + j) else { return None };
        if local.0 >= u32::from(m.global_locals) {
            return None;
        }
        let Some(&Op::ConstF32(bits)) = m.def(src.val) else { return None };
        for (r, v) in values[j].iter_mut().enumerate() {
            *v = bits[usize::from(src.swizzle[r]) & 3];
        }
    }
    Some(values)
}

/// The global matrices initialized by a constructor of constants
/// ([`global_constant`]): (the matrix, the first store of its
/// initializer), in the order of the declarations.
fn globals<'m>(m: &'m Module<'_>) -> impl Iterator<Item = (MatLocal, usize)> + 'm {
    (0..m.instrs.len()).filter_map(move |i| {
        let Some(Origin::Column { col: 0, rhs: crate::shaderc::online::ir::MatRhs::Constructor, .. }) =
            m.origin_of(ValueId(i as u32))
        else {
            return None;
        };
        let Op::StoreLocal { local, .. } = m.instrs[i] else { return None };
        let x = matrix_local(m, local.0 as usize)?;
        global_constant(m, i, x.cols)?;
        Some((x, i))
    })
}

/// Refused: a column of such a global read at a constant index outside a
/// matrix expression (a `const` global's, which ast_to_hir folds), and a
/// global stored whole by more than its initializer (the IR does not keep
/// which store is the initializer then).
pub(super) fn global_constants(m: &Module<'_>, chain: &[Chain]) -> Result<(), PassError> {
    /* an operation of constants and such globals alone: (whether it is
     * one, whether a global is among its leaves), by value */
    let mut folds = [(false, false); 1024];
    let mut ranges = [(0usize, 0usize); 16];
    let mut n = 0;
    for (x, _) in globals(m) {
        if n == ranges.len() {
            return Err(shape("more than 16 global matrices of constants"));
        }
        ranges[n] = (x.base, x.base + usize::from(x.cols));
        n += 1;
    }
    let any = n > 0;
    let of_global =
        |l: crate::shaderc::online::ir::LocalId| ranges[..n].iter().any(|r| (r.0..r.1).contains(&(l.0 as usize)));
    for (i, op) in m.instrs.iter().enumerate().take(if any { folds.len() } else { 0 }) {
        folds[i] = match *op {
            Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_) => (true, false),
            Op::LoadLocal { local, .. } if of_global(local) => (true, true),
            Op::Alu(a, s) => {
                let srcs = &s[..a.arity()];
                let all = srcs.iter().all(|x| folds.get(x.val.0 as usize).is_some_and(|f| f.0));
                (all, all && srcs.iter().any(|x| folds.get(x.val.0 as usize).is_some_and(|f| f.1)))
            }
            _ => (false, false),
        };
        if matches!(op, Op::Alu(..)) && folds[i] == (true, true) {
            return Err(shape(
                "an operation of global matrices of constants and constants alone (GLSL folds it for const \
                 globals; the IR does not mark const)",
            ));
        }
    }
    if any && m.instrs.len() > folds.len() {
        return Err(shape("a global matrix of constants in a stage of more than 1024 values"));
    }
    for (x, first) in globals(m) {
        let of =
            |l: crate::shaderc::online::ir::LocalId| (x.base..x.base + usize::from(x.cols)).contains(&(l.0 as usize));
        for (i, op) in m.instrs.iter().enumerate() {
            match *op {
                Op::LoadLocal { local, .. } if of(local) && chain[i] != Chain::Inner => {
                    return Err(shape(
                        "a column of a global matrix of constants read alone (a const one's, which ast_to_hir \
                         folds; the IR does not mark const)",
                    ))
                }
                Op::StoreLocal { local, .. } if of(local) && !(first..first + usize::from(x.cols)).contains(&i) => {
                    return Err(shape("a global matrix of constants stored again"));
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// A global matrix of constants and its columns ([`Tx::global_matrices`]).
pub(super) type GlobalMatrix = (MatLocal, [[u32; 4]; 4]);

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The global matrices initialized by a constructor of constants
    /// ([`globals`]), in the order of their declarations: the matrix and
    /// its columns.
    pub(super) fn global_matrices(&self) -> Result<&'a [GlobalMatrix], PassError> {
        let m = self.m;
        let mut out = AVec::new();
        for (x, first) in globals(m) {
            let values = global_constant(m, first, x.cols).ok_or(shape("a global matrix of constants"))?;
            out.push(self.arena, (x, values)).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        }
        Ok(out.into_slice())
    }

    /// A global matrix's constant initializer (this file's head), with the
    /// other globals' ([`Tx::initializers`]).
    pub(super) fn matrix_constant_initializer(&mut self, x: MatLocal, values: &[[u32; 4]; 4]) -> Result<(), PassError> {
        let var = self.matrix_local_var(x)?;
        self.constant_matrix(var, values)
    }

    /// The global instruction of the global matrix `var` whose initializer's
    /// first store is instruction `first` (this file's head):
    /// `assignment_tmp = const_temp; g = assignment_tmp;`, each copy lowered
    /// column by column, at the global's place among the global
    /// instructions (statements.rs `global_init` makes the vectors'); the
    /// `const_temp`'s initializer goes with the global instructions' ones
    /// ([`Tx::initializers`]).
    pub(super) fn global_matrix_instruction(&mut self, var: VarId, first: usize, cols: u8) -> Result<(), PassError> {
        let values = global_constant(self.m, first, cols).ok_or(shape("a global matrix of constants"))?;
        let rows = self.b.sh.var(var).ty.vec;
        let tmp = self.var(mode::FUNCTION_TEMP, rows, cols, 0, 0, -1, "assignment_tmp")?;
        let ct = self.var(mode::FUNCTION_TEMP, rows, cols, 0, 0, -1, "const_temp")?;
        self.mat_consts.push(self.arena, (ct, values)).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        self.copy(tmp, ct, cols)?;
        self.end_statement()?;
        /* `f2fmp` of each column for a 16-bit global (a mediump or lowp
         * `const`, statements.rs `half_const`; `lower_variables_visitor`,
         * lower_precision.cpp:1160-1191), as `global_init` of a vector */
        if self.var_bits(var) == 16 {
            let dd = self.b.deref_var(var)?;
            let sd = self.b.deref_var(tmp)?;
            for j in 0..cols {
                let s = self.array_imm(sd, j)?;
                let d = self.array_imm(dd, j)?;
                let v = self.load_deref(s, rows)?;
                let v = self.convert_rhs(v, 16)?;
                self.store_deref(d, v, rows, (1 << rows) - 1)?;
            }
        } else {
            self.copy(var, tmp, cols)?;
        }
        self.end_statement()?;
        /* the constants read so far are the global instructions' */
        self.wrapper_consts = self.consts.len();
        Ok(())
    }

    /// `build_constant_load` (nir_lower_variable_initializers.c:28-57) of
    /// a matrix: `deref_var`, then per column the index's `load_const`,
    /// `deref_array`, the column's `load_const` and its store.
    pub(super) fn constant_matrix(&mut self, var: VarId, values: &[[u32; 4]; 4]) -> Result<(), PassError> {
        let ty = self.b.sh.var(var).ty;
        let (rows, cols) = (ty.vec, ty.cols);
        /* a 16-bit global's is its fp16 value, as a vector's (vars.rs) */
        let bits = if ty.base == BaseType::Float16 { 16 } else { 32 };
        let d = self.b.deref_var(var)?;
        for (j, col) in values.iter().enumerate().take(usize::from(cols)) {
            let c = self.array_imm(d, j as u8)?;
            let mut v: [u64; 4] = col.map(u64::from);
            if bits == 16 {
                Self::half_constant(&mut v[..usize::from(rows)]);
            }
            let k = self.b.load_const(bits, &v[..usize::from(rows)])?;
            self.store_deref(c, k, rows, (1 << rows) - 1)?;
        }
        Ok(())
    }
}
