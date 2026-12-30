// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What a build that reports ES 2.0 (`report-es2`, the row that runs every
//! tests/ target with it) does not compare with the references of this
//! directory's modules. Two rules of that build are the driver's own, not
//! Mesa's: an ES 2.0 context of Mesa 26.2.1 draws the references' own words
//! (`deqp_fscubeharn_sbasic_both` and `deqp_fsarr_arrstruct_both`, drawn
//! again under `MESA_GLES_VERSION_OVERRIDE=2.0`):
//!
//! - a cube look-up of a vertex shader reads the 2D array of the cube's six
//!   faces (`vertex_cubes_as_layers`, docs/notes/mali-cube-noseam.md): the
//!   layer's shift and conversion stand where Mesa packs the face above S
//!   with a `MUX`, so the stage's words, registers and FAU words are others
//!   from there on. [`compared`] leaves out the vertex stage of such a
//!   program; its fragment stage is still Mesa's. The form of the layered
//!   read is held in tests/mali_snir_report_es2/uapi_infoquery.rs.
//! - an explicit level of a vertex look-up is one a sampler-state variant
//!   remaps (docs/notes/mali-cube-textures.md, section (k)), and the path,
//!   which has no variants, leaves the program to the old walks
//!   (snir/product.rs). [`routed`] is that refusal and no other; the
//!   product, the old walks' program, is still compared where a test does.
//!
//! In a build without `report-es2` both let everything through to the
//! comparison.
use crate::mali_ref;

const ES2: bool = cfg!(feature = "report-es2");

/// The product's refusal of a program with a remapped level.
const REMAPPED: &str = "a look-up whose level a sampler-state variant remaps (the ES 2.0 magnification switch)";

/// Whether this build reads a cube of the vertex shader `vs` as six layers,
/// so its vertex stage is not the reference's.
pub fn layered_cube(vs: &str) -> bool {
    ES2 && vs.contains("textureCube")
}

/// Of the differences `d` from reference `r` (`mali_ref::differences*`),
/// those this build has to answer for: every one, or the fragment stage's
/// for a program of [`layered_cube`].
pub fn compared(r: &mali_ref::Reference, d: Vec<String>) -> Vec<String> {
    let layered = layered_cube(&r.vs);
    d.into_iter().filter(|d| !layered || d.starts_with("fs")).collect()
}

/// Whether `refusal` is the path's documented route to the old walks in
/// this build.
pub fn routed(refusal: &str) -> bool {
    ES2 && refusal.contains(REMAPPED)
}
