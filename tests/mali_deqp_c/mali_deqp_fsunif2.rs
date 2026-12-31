// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_fsunif2_*` reference (Mesa
//! 26.2.1 on drm-shim, plan #402 item `ref-fsunif2`,
//! `docs/notes/mali-deqp-fsunif2.md`) against the Mali online compiler. These
//! are the shapes of the mediump fragment-shader uniform refusal
//! (`MaliError::FsUniform`, 271 board Fail and 1 NotSupported at 8ff01055)
//! that `tests/mali_deqp_c/mali_deqp_fsunif.rs` did not draw ("not drawn" rows of
//! `docs/notes/mali-deqp-fsunif.md` section 3). A reference a lowering
//! takes is in [`MATCHED`]; the old walks refuse the others. `contract`
//! checks every `deqp_fsunif2_*` reference on disk
//! (`mali_ref::assert_contract_with`): each of [`MATCHED`] stays byte-equal,
//! and every other one compiles or is refused as a gap, never a back-end
//! defect or a panic.
//!
//! HOST-ONLY shapes at ef5ce720: `deqp-host-measure.sh --cases` over the 272
//! board cases of the slices `2026-11-24-t6-gles2-S{1..4}-8ff01055`; every
//! case below began on the host and refused with this text first, in the
//! fragment shader. The other shapes of the 272 are covered by the eight
//! `deqp_fsunif_*` references and earlier ones (see the note).
//!
//! | Shape | Cases | Representative case | Reference |
//! |---|--:|---|---|
//! | `struct_mat_array`: a struct of `mat4`, `mat2` and arrays of them (`array_in_struct.mat4_mat2_fragment`, and `unused_uniforms`) | 9 | `uniform_api.value.assigned.by_pointer.render.array_in_struct.mat4_mat2_fragment` | `struct_mat_array` |
//! | `struct_mat_nested`: the same in nested structs (`nested_structs_arrays.mat4_mat2_fragment`) | 5 | `uniform_api.value.assigned.by_pointer.render.nested_structs_arrays.mat4_mat2_fragment` | `struct_mat_nested` |
//! | `multi_basic_array`: `float[3]`, `ivec3[3]` and `bvec2[3]` together | 9 | `uniform_api.value.assigned.by_pointer.render.multiple_basic_array.fragment` | `multi_basic_array` |
//! | `multi_nested`: three nested structs of float and vec4 arrays | 7 | `uniform_api.value.assigned.by_pointer.render.multiple_nested_structs_arrays.fragment` | `multi_nested` |
//! | `api_random`: `uniform_api.random.*`, structs with samplers, arrays, matrices | 14 | `uniform_api.random.13` | `random_13` (`--zero-uniforms`: a sampler member); `random.23` (more than 64 uniforms) cannot be drawn on Mesa: no reference |
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_fsunif2::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references the compiler makes byte-equal: `multi_basic_array` since
/// plan #387 mali-train-5d, step F2C-5 (the product of three float
/// compares and six int and bool masks, nir_fs.rs `Fs::mix_product`).
const MATCHED: &[&str] = &[
    "multi_basic_array",
    /* fix-c1-ffu1-nested: the chain of float, int and bool member checks
     * in Mesa's join tree (nir_fs/struct_uniform.rs `member_checks`) */
    "multi_nested",
];

/// Those of [`SNIR_LOWERED`] whose test compares them as
/// `mali_ref::assert_matches` does, so `contract` does too.
const AS_DRAWN: &[&str] = &["random_13"];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["random_13"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// [`mali_ref::assert_matches`] of a reference whose struct members
/// gl_ref.py set (`--uniform-values`): its FAU words are compared with the
/// members' values (`mali_ref::differences_members`).
fn assert_matches_members(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// A struct of `mat4`, `mat2` and arrays of both; Mesa's FAU holds each
/// leaf's words in member order (gl_ref.py set the members).
#[test]
fn struct_mat_array() {
    assert_matches_members("deqp_fsunif2_struct_mat_array");
}

/// The same members in nested structs.
#[test]
fn struct_mat_nested() {
    assert_matches_members("deqp_fsunif2_struct_mat_nested");
}

/// `float[3]`, `ivec3[3]` and `bvec2[3]` in one program.
#[test]
fn multi_basic_array() {
    mali_ref::assert_matches("deqp_fsunif2_multi_basic_array");
}

/// Three nested structs of float and vec4 arrays.
#[test]
fn multi_nested() {
    assert_matches_members("deqp_fsunif2_multi_nested");
}

/// `uniform_api.random.13`: structs of bool, mat, sampler and arrays; every
/// uniform word is 0 (the reference was drawn with `--zero-uniforms`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn random_13() {
    mali_ref::assert_matches("deqp_fsunif2_random_13");
}

/// The contract of every `deqp_fsunif2_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract_with("deqp_fsunif2_", &[MATCHED, SNIR_LOWERED].concat(), &[], |name| {
        if AS_DRAWN.contains(&name.strip_prefix("deqp_fsunif2_").unwrap_or(name)) {
            return mali_ref::outcome(name);
        }
        let r = mali_ref::Reference::load(name);
        mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members(&r, &pair, true))
    });
}
