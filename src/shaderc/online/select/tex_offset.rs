// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The offset family: a float, non-shadow, non-projective `Op::Tex` with
//! `offset: Some` on the GC7000 -- `textureOffset`, `textureLodOffset`,
//! `textureGradOffset` and `texelFetchOffset` -- and the projective offset
//! forms once [`Sel::tex_proj`] has divided. Step 4 of the dispatcher's order
//! (`tex_es3.rs`).
//!
//! The offset is a transform of the coordinate: the family applies it and
//! hands the look-up on to [`Sel::tex_grad`] (a gradient), `Sel::tex_fetch`
//! (a fetch) or the plain path (`Sel::tex`, else [`Sel::tex_lod`]).
//!
//! Not selected yet: refused by name.

use super::super::ir;
use super::{Sel, SelectError};

/// The refusal of every offset look-up until this family selects it.
pub(super) const OFFSET_NOT_SELECTED: &str =
    "a GC7000 offset look-up (textureOffset, texelFetchOffset) is not selected yet";

impl Sel<'_> {
    /// A float, non-shadow look-up with a constant texel offset.
    pub(super) fn tex_offset(&mut self, _id: ir::InstrId, _op: &ir::Op) -> Result<(), SelectError> {
        Err(SelectError::Unsupported(OFFSET_NOT_SELECTED))
    }
}
