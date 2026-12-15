// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the `tools/mali/testdata/deqp_cf2a_mixmask_*` references
//! (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh`) against the Mali
//! online compiler: dEQP-GLES2 `uniform_api.random` cases whose colour is a
//! product of mixed masks (16-bit float compares and 32-bit int or bool
//! masks, nir_fs `Fs::mix_product`) in an arrangement `Fs::mix_measured` did
//! not let through, so the colour store refused as `MaliError::ColourForm`
//! (CF2a of plan #494 design-colourform-owners).
//!
//! Two causes, both fixed by plan #494 fix-cf2a-mixmask:
//!
//! - A fragment shader linked against a vertex shader that stores 1.0 to the
//!   varying (`_fragment`) folded the varying first, and `Fs::cmp_product`
//!   then joined the first two compares' floats into one `fmax` tree. Mesa's
//!   rules make the shader object's tree with the varying unknown and the
//!   link's 1.0 arrives after them, so its masks pair as in the program that
//!   keeps the varying (docs/notes/mali-fcf2c-lowering.md section 10.3).
//!   `Fs::mix_start` and `Fs::mix_extend` now keep such a product's masks
//!   apart for `Fs::mix_product`: random.34's `mat3` mask joins last, after
//!   `iand(iand(ivec2, vec3), iand(int, mat2))`.
//! - Three arrangements were not measured: an int or bool mask, a `vec4`
//!   compare and one bool uniform's word (`bool == true`, random.97); three
//!   `mat4` compares and a word (random.71); a `mat3` and a `mat2` compare,
//!   an int or bool mask, a `vec3` compare and an int or bool mask or a word
//!   (random.34). Each was measured byte-equal on its dEQP program and on
//!   constructed programs of the same masks, `_fragment` and `_both`, with
//!   the int and bool masks each of `int`, `ivecN` and `bvecN`.
//!
//! | Reference | Case | Masks in source order | Vertex shader |
//! |---|---|---|---|
//! | `random34` | uniform_api.random.34 | `mat3`, `mat2`, `int`, `vec3`, `ivec2` | stores 1.0 |
//! | `random71` | uniform_api.random.71 | `mat4` x3 (array elements), `bool` word | the same compares |
//! | `random97` | uniform_api.random.97 | `bvec4`, `vec4` (array element), `bool` word | stores 1.0 |
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cf2a_mixmask
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `mat3`, `mat2`, `int`, `vec3`, `ivec2` compares; the varying the link
/// folds to 1.0.
#[test]
fn random34() {
    mali_ref::assert_matches("deqp_cf2a_mixmask_random34");
}

/// Three `mat4` array elements, then `bool == true`; the vertex shader
/// runs the same compares.
#[test]
fn random71() {
    mali_ref::assert_matches("deqp_cf2a_mixmask_random71");
}

/// `bvec4`, a `vec4` array element, then `bool == true`; the varying the
/// link folds to 1.0.
#[test]
fn random97() {
    mali_ref::assert_matches("deqp_cf2a_mixmask_random97");
}
