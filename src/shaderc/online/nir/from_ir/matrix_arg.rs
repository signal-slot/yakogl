// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A whole matrix given as an argument of a scalar or vector constructor
//! (`vec4(a_0)` of a `mat2` attribute; [`Origin::MatrixArg`]).
//!
//! GLSL assigns the matrix to a temporary `matrix_tmp` of its type and
//! hands the constructor that temporary's columns (Mesa 26.2.1
//! ast_function.cpp:2342-2365), which `emit_inline_vector_constructor`
//! then reads lane by lane. The front end reads the matrix's own columns,
//! as it does for `vec4(a_0[0], a_0[1])`, which reads no temporary; the
//! origin table tells the two apart.
//!
//! Of a mediump or lowp matrix attribute, `lower_precision` makes
//! `matrix_tmp` 16-bit and its assignment `matrix_tmp = f2fmp(a_0)`, a
//! matrix expression that `do_mat_op_to_vec` moves into `flattening_tmp`
//! first (precision.rs [`Tx::convert_matrix`]); the assignment is then a
//! copy, lowered column by column (locals.rs [`Tx::copy`]). Both are
//! statements of their own ahead of the statement whose constructor reads
//! the matrix, and each argument read is `matrix_tmp[j]`, a 16-bit read
//! of no conversion. Mesa's print after glsl_to_nir of dEQP-GLES2
//! `attribute_location.bind_aliasing.max_inactive_mat2` has
//!
//! ```text
//! flattening_tmp[0] = f2fmp(a_0[0]); flattening_tmp[1] = f2fmp(a_0[1]);
//! matrix_tmp = flattening_tmp;
//! vec_ctor.xy = matrix_tmp[0].xyxx; vec_ctor.zw = matrix_tmp[1].xxxy;
//! ```
//!
//! Those variables keep the `if` around them out of
//! `nir_opt_peephole_select` in the first round of `gl_nir_opts`: the
//! next round's `nir_opt_if` merges the `if`s of one condition first
//! (tests/mali_snir_ifmerge.rs).
//!
//! Of a highp attribute the assignment converts nothing: `matrix_tmp =
//! a_0`, a copy of the input.
//!
//! Built here: a matrix attribute's. A matrix local's or uniform's
//! argument is read as before.

use super::locals::{column_load, Matrix};
/* the parent's imports and items, as the other files of the translation */
use super::*;
use crate::shaderc::online::ir::GlslPrecision;

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The read `v` of column `j` of a matrix argument ([`Origin::MatrixArg`])
    /// that this file builds: `matrix_tmp[j]` read, `matrix_tmp` (and a
    /// converted attribute's `flattening_tmp`) made ahead of the statement
    /// at the first read of the argument. False (nothing made) for any
    /// other read.
    pub(super) fn matrix_arg(&mut self, v: ValueId) -> Result<bool, PassError> {
        let m = self.m;
        if m.origin_of(v) != Some(Origin::MatrixArg) {
            return Ok(false);
        }
        let Some((x @ Matrix::Input(k), j, cols)) = column_load(m, v) else { return Ok(false) };
        /* the attribute's declaration is its column 0's: a mediump or
         * lowp one is converted (lower_precision.cpp:723-735) */
        let half = matches!(m.inputs[k].precision, GlslPrecision::Medium | GlslPrecision::Low);
        let input = self.matrix_input_var(k)?;
        if self.var_bits(input) != 32 {
            return Ok(false);
        }
        /* the argument's reads: its columns, one after another */
        let first = (v.0 as usize).checked_sub(usize::from(j)).ok_or(shape("a matrix argument"))?;
        let group = first..first + usize::from(cols);
        let same = |c: usize| {
            m.origin_of(ValueId(c as u32)) == Some(Origin::MatrixArg)
                && column_load(m, ValueId(c as u32))
                    .is_some_and(|(y, col, n)| y == x && usize::from(col) == c - first && n == cols)
        };
        if group.end > m.instrs.len() || !group.clone().all(same) {
            return Err(shape("a matrix argument whose columns are not read one after another"));
        }
        let mut tmp = self.flat(first);
        if tmp.is_none() {
            let precision = super::io_precision::of(&m.inputs[k])?;
            let at = self.statement_start();
            let (t, _) = self.at(at, |t| {
                let rows = t.b.sh.var(input).ty.vec;
                let tmp = t.var(mode::FUNCTION_TEMP, rows, cols, 0, precision, -1, "matrix_tmp")?;
                if half {
                    t.b.sh.var_mut(tmp).ty.base = BaseType::Float16;
                    let flat = t.convert_matrix(input, 16)?;
                    t.copy(tmp, flat, cols)?;
                } else {
                    t.copy(tmp, input, cols)?;
                }
                t.end_statement()?;
                Ok(tmp)
            })?;
            for c in group {
                self.set_flat(c, t)?;
            }
            tmp = t;
        }
        let mark = self.mark(self.b.cursor);
        let def = self.column(tmp, j)?;
        let i = v.0 as usize;
        self.vals[i] = self.inner_swizzle(v, Val { def, swz: [0, 1, 2, 3] })?;
        self.first[i] = self.made_since(mark);
        Ok(true)
    }
}
