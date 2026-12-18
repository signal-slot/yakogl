// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GC7000's ES 3.00 texture look-ups that [`Sel::instr`] does not select
//! itself, handed to the family that owns each.
//!
//! `instr` keeps the shapes it has always selected: the five ES 1.00 look-ups
//! (`Op::es100_tex`), the three-lane ones (`three_lane_lookup`: cube, 3D and
//! 2D array with a level, a bias or an implicit level) and `texelFetch`
//! without an offset (`fetch_level`). Everything else arrives here, and
//! [`Sel::tex_es3`] decides, in this order, which family owns it. The first
//! test that matches wins:
//!
//! 1. **`shadow: true`**, in any form (projective, offset, gradient,
//!    explicit level, bias): `tex_shadow.rs`, [`Sel::tex_shadow`]. A shadow
//!    look-up is a different instruction choice altogether (`texld` with the
//!    reference in SRC2, `texldlpcf`, `texldgpcf`;
//!    docs/notes/gc-shadow-compare.md), so it owns its projective and offset
//!    forms too rather than sharing the transforms below.
//! 2. **A result other than float**: no family; the old refusal text,
//!    [`NOT_SELECTED`]. Not reached from GLSL today: the GC7000's module
//!    gives every non-shadow `isampler*` / `usampler*` look-up the float
//!    result type before selection (`vivante/int_tex.rs`), so an integer
//!    `textureGrad` or `textureOffset` is the gradient or offset family's.
//! 3. **`proj: true`**: `tex_proj.rs`, [`Sel::tex_proj`]. The divide by the
//!    last lane is a coordinate transform; the family divides and hands the
//!    normalised look-up on: to [`Sel::tex_offset`] when it carries an offset,
//!    to [`Sel::tex_grad`] for a gradient, and to the plain path (`Sel::tex`,
//!    or [`Sel::tex_lod`]) otherwise.
//! 4. **`offset: Some`**, `texelFetchOffset` included: `tex_offset.rs`,
//!    [`Sel::tex_offset`]. Also a coordinate transform: the family applies
//!    the offset and hands the look-up on to [`Sel::tex_grad`] for a
//!    gradient, to `Sel::tex_fetch` for a fetch, and to the plain path
//!    otherwise.
//! 5. **`TexLod::Grad`**: `tex_grad.rs`, [`Sel::tex_grad`] (2D and 2D array:
//!    an explicit level from the gradients, `texldl`; cube and 3D refused).
//! 6. **`Implicit`, `Bias` or `Lod`** on a shape the plain path does not take:
//!    `tex_proj.rs` as well, [`Sel::tex_lod`] (the textureLod / bias /
//!    implicit forms three_lane_lookup does not cover). No float shape
//!    reaches it today; it is the entry the plain forms of steps 3 and 4 hand
//!    on to when `Sel::tex` does not take their shape.
//! 7. **A `Fetch` left over** (a cube fetch, which ES 3.00 does not have): no
//!    family; [`NOT_SELECTED`].
//!
//! So no GLSL source reaches [`NOT_SELECTED`] today; it stays the answer for
//! a form a later IR change might bring that no family has claimed.
//!
//! Each family's entry takes the whole `Op::Tex` and either selects it or
//! refuses it with a text naming the family. The families emit through
//! `builtins::tex_instr`, the one texture-instruction builder.

use super::super::ir;
use super::{Sel, SelectError};

/// The refusal of a look-up no family owns: the text every unselected ES 3.00
/// look-up had before the families existed, kept for the forms none claims.
pub(super) const NOT_SELECTED: &str = "an ES 3.00 texture look-up (a shadow sampler, an integer result, a gradient, \
                                       an offset or a cube fetch) is not selected yet";

impl Sel<'_> {
    /// Select an `Op::Tex` that `instr` does not: hand it to its family (the
    /// order is the module comment's).
    pub(super) fn tex_es3(&mut self, id: ir::InstrId, op: &ir::Op) -> Result<(), SelectError> {
        let ir::Op::Tex { shadow, proj, ret, lod, offset, .. } = *op else {
            return Err(SelectError::Unsupported(NOT_SELECTED));
        };
        if shadow {
            return self.tex_shadow(id, op);
        }
        if ret != ir::ScalarType::F32 {
            return Err(SelectError::Unsupported(NOT_SELECTED));
        }
        if proj {
            return self.tex_proj(id, op);
        }
        if offset.is_some() {
            return self.tex_offset(id, op);
        }
        match lod {
            ir::TexLod::Grad { .. } => self.tex_grad(id, op),
            ir::TexLod::Implicit | ir::TexLod::Bias(_) | ir::TexLod::Lod(_) => self.tex_lod(id, op),
            ir::TexLod::Fetch(_) => Err(SelectError::Unsupported(NOT_SELECTED)),
        }
    }
}
