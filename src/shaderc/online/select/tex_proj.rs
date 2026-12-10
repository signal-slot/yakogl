// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The projective family, and the level forms the plain path does not take,
//! on the GC7000. Two entries (the dispatcher's order is `tex_es3.rs`'s):
//!
//! - [`Sel::tex_proj`], step 3: a float, non-shadow `Op::Tex` with
//!   `proj: true` that `Op::es100_tex` does not take (everything but ES
//!   1.00's `texture2DProj`): `textureProj` on a 3D sampler, `textureProjLod`,
//!   the projective bias, `textureProjGrad` and the `*Offset` forms of each.
//!   The divide by the coordinate's last lane is a transform; the normalised
//!   look-up goes on to [`Sel::tex_offset`] (an offset), [`Sel::tex_grad`]
//!   (a gradient) or the plain path (`Sel::tex`, else [`Sel::tex_lod`]).
//! - [`Sel::tex_lod`], step 6: a float, non-shadow, non-projective look-up
//!   with no offset at an implicit level, a bias or an explicit level on a
//!   shape neither `Op::es100_tex` nor `three_lane_lookup` covers. No shape
//!   reaches it today; it is where the plain forms handed on land.
//!
//! Not selected yet: both refuse by name.

use super::super::ir;
use super::{Sel, SelectError};

/// The refusal of every projective look-up until this family selects it.
pub(super) const PROJ_NOT_SELECTED: &str = "a GC7000 projective look-up (textureProj) is not selected yet";

/// The refusal of a level, bias or implicit form the plain path does not
/// take.
pub(super) const LOD_NOT_SELECTED: &str =
    "a GC7000 look-up at this level, bias or implicit level on this sampler shape (textureLod) is not selected yet";

impl Sel<'_> {
    /// A float, non-shadow look-up with `proj: true`.
    pub(super) fn tex_proj(&mut self, _id: ir::InstrId, _op: &ir::Op) -> Result<(), SelectError> {
        Err(SelectError::Unsupported(PROJ_NOT_SELECTED))
    }

    /// A float, non-shadow, non-projective look-up with no offset at an
    /// implicit level, a bias or an explicit level that the plain path does
    /// not take.
    pub(super) fn tex_lod(&mut self, _id: ir::InstrId, _op: &ir::Op) -> Result<(), SelectError> {
        Err(SelectError::Unsupported(LOD_NOT_SELECTED))
    }
}
