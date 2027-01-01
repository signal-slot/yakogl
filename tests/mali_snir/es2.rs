// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What a build that reports ES 2.0 (`report-es2`, the row that runs every
//! tests/ target with it) does not compare on the shader NIR path with the
//! modules of this directory, by a rule of that build that is the driver's
//! own, not Mesa's: an explicit level of a vertex look-up is one a
//! sampler-state variant remaps (docs/notes/mali-cube-textures.md, section
//! (k)), and the path, which has no variants, leaves the program to the old
//! walks (snir/product.rs). [`routed`] is that refusal and no other; the
//! product, the old walks' program, is still compared where a test does.
//! In a build without `report-es2` it lets nothing through. (A vertex cube
//! look-up under `report-es2` is `mali_ref`'s rule, `layered_vertex_cube`.)

const ES2: bool = cfg!(feature = "report-es2");

/// The product's refusal of a program with a remapped level.
const REMAPPED: &str = "a look-up whose level a sampler-state variant remaps (the ES 2.0 magnification switch)";

/// Whether `refusal` is the path's documented route to the old walks in
/// this build.
pub fn routed(refusal: &str) -> bool {
    ES2 && refusal.contains(REMAPPED)
}
