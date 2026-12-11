// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shadow family: every `Op::Tex` with `shadow: true` on the GC7000, in
//! any form (implicit, bias, explicit level, gradient, projective, offset).
//! Step 1 of the dispatcher's order (`tex_es3.rs`).
//!
//! Not selected yet. The design is docs/notes/gc-shadow-compare.md: a plain
//! `texture()` is `texld` with the reference in SRC2, an explicit level
//! `texldlpcf` and a gradient `texldgpcf`, emitted through
//! `builtins::tex_instr`; the compare function rides in the sampler state
//! (SAMP_CTRL0), not in the instruction.

use super::super::ir;
use super::{Sel, SelectError};

/// The refusal of every shadow look-up until this family selects it.
pub(super) const SHADOW_NOT_SELECTED: &str = "a GC7000 shadow look-up is not selected yet";

impl Sel<'_> {
    /// A look-up with `shadow: true`, whatever else it carries.
    pub(super) fn tex_shadow(&mut self, _id: ir::InstrId, _op: &ir::Op) -> Result<(), SelectError> {
        Err(SelectError::Unsupported(SHADOW_NOT_SELECTED))
    }
}
