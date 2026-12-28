// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A fragment shader's varyings and outputs, declared before its body is
//! walked ([`Tx::declare_inputs`], [`Tx::declare_outputs`]).
//!
//! glsl_to_nir makes a variable of each `in` where the source declares it,
//! whatever the body reads first. The order is not only the `decl_var`
//! lines': `lower_packed_inputs` (gl_nir_lower_packed_varyings.c:957-992)
//! copies the inputs out of their slots in the variables' order, so it is
//! the order of the loads, which decides what the back end preloads. The
//! outputs are the same: `emit_output_copies_impl`
//! (nir_lower_io_vars_to_temporaries.c:113-147) writes them at the end of
//! `main` in the variables' order.

/* the scope this code had in the one file: the parent's imports and items */
use super::vars::io_type;
use super::*;

impl Tx<'_, '_, '_, '_> {
    /// Each varying the body reads, in the order of the declarations: a
    /// scalar's, a vector's, a matrix's or an array's variable, which its
    /// reads then find made. One that nothing reads has none (GLSL's dead
    /// code removes it), and one of a type the translation does not take is
    /// refused where it is read.
    pub(super) fn declare_inputs(&mut self) -> Result<(), PassError> {
        let m = self.m;
        if m.stage != SHC_STAGE_FRAGMENT {
            return Ok(());
        }
        for (k, d) in m.inputs.iter().enumerate() {
            let read = |(i, op): (usize, &Op)| {
                matches!(*op, Op::LoadInput { slot, .. } if slot == d.slot())
                    && self.uses.get(i).is_some_and(|&n| n > 0)
            };
            if d.kind != IoKind::Varying || !m.instrs.iter().enumerate().any(read) {
                continue;
            }
            if let Some(h) = super::aggregates::input_array(m, k) {
                self.holder_var(h)?;
                continue;
            }
            let Some((comps, _, cols, _)) = io_type(d) else { continue };
            match super::locals::matrix_io(m.inputs, d.slot()) {
                Some((first, ..)) => {
                    self.matrix_input_var(first)?;
                }
                None if cols == 1 => {
                    self.input_var(k, comps)?;
                }
                None => {}
            }
        }
        Ok(())
    }

    /// Each ES 3.00 `out` the body writes, an array's as one, in the order
    /// of the declarations. One that nothing writes has no variable, and one
    /// of a type the translation does not take is refused where it is
    /// written.
    pub(super) fn declare_outputs(&mut self) -> Result<(), PassError> {
        let m = self.m;
        if m.stage != SHC_STAGE_FRAGMENT {
            return Ok(());
        }
        for (k, d) in m.outputs.iter().enumerate() {
            let written = m.instrs.iter().any(|op| matches!(*op, Op::StoreOutput { slot, .. } if slot == d.slot()));
            let vector = matches!(io_type(d), Some((_, _, 1, _)));
            if d.kind != IoKind::Colour || d.name.starts_with("gl_") || !written || !vector {
                continue;
            }
            match super::aggregates::output_array(m, k) {
                /* one variable of all its elements */
                Some(h) => self.holder_var(h)?,
                None => self.output_var(d.slot())?,
            };
        }
        Ok(())
    }
}
