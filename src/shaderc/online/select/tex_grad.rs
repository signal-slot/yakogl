// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The gradient family: a float, non-shadow `Op::Tex` with `TexLod::Grad`
//! (`textureGrad`) on the GC7000. Step 5 of the dispatcher's order
//! (`tex_es3.rs`); `tex_proj` and `tex_offset` hand their gradient forms
//! (`textureProjGrad`, `textureGradOffset`, `textureProjGradOffset`) on to
//! [`Sel::tex_grad`] once they have transformed the coordinate.
//!
//! Not selected yet. The instruction is `texldd`, the coordinate in SRC0
//! and the two derivatives in SRC1 and SRC2, emitted through
//! `builtins::tex_instr`.

use super::super::ir;
use super::{Sel, SelectError};

/// The refusal of every gradient look-up until this family selects it.
pub(super) const GRAD_NOT_SELECTED: &str = "a GC7000 gradient look-up (textureGrad) is not selected yet";

impl Sel<'_> {
    /// A float, non-shadow look-up with explicit gradients.
    pub(super) fn tex_grad(&mut self, _id: ir::InstrId, _op: &ir::Op) -> Result<(), SelectError> {
        Err(SelectError::Unsupported(GRAD_NOT_SELECTED))
    }
}
