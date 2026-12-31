// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_loopvs_*` reference (Mesa
//! 26.2.1 drm-shim, plan #402 item `ref-loopvs2`,
//! `docs/notes/mali-deqp-loopvs.md`) against the Mali online compiler: the
//! vertex-shader loop cases first refused with "Valhall: a loop in a vertex
//! shader is not lowered yet" whose Mesa program no earlier reference draws.
//! Both are byte-equal on the shader NIR path ([`SNIR_LOWERED`]); the old
//! walks compile other words, so there each is `#[ignore]`d. `contract` checks every `deqp_loopvs_*` reference on disk
//! (`mali_ref::assert_contract`): every one compiles or is refused as a gap,
//! never a back-end defect or a panic.
//!
//! HOST-ONLY at `7a91313bb` (plan #402 `proto-vsloop-old`,
//! `tools/mali/deqp-host-measure.sh` over the
//! `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` slices), 61 cases
//! first refuse with the VS loop refusal. Without the 18 `vector_subscript`
//! cases (`lower-vsloop4`) and the 6 `sequence` cases (`lower-vsloop-seq`),
//! 37 are left (33 Fail, 4 NotSupported on the board). 35 of them have a
//! byte-equal vertex source among the earlier references (the mapping is in
//! the note, section 2). The two left have no byte-equal source, and drawn
//! on the shim their Mesa `vs.varying` program (31 words each) equals no
//! earlier reference's, nor each other's. The four `nested_tricky_dataflow_2`
//! references of the other loop and bound combinations differ: the
//! `dynamic` ones carry the `one * ui_N` `IMUL` (37 words), the `constant`
//! one is unrolled (11 words), and `for_uniform`'s 31 words order the
//! counter steps and branches otherwise.
//!
//! | shape | reference here | case (`dEQP-GLES2.functional.shaders.`) | board at `8ff01055` | Mesa `vs.varying` |
//! |---|---|---|---|---|
//! | LV1 `do { ... while (j++ < ui_two) ...; } while (++i < ui_three)` | `do_uni_nested_tricky_dataflow_2` | `loops.do_while_uniform_iterations.nested_tricky_dataflow_2_vertex` | Fail | 2 loops kept, 31 words |
//! | LV2 `while (i++ < ui_three) { ... while (j++ < ui_two) ...; }` | `wh_uni_nested_tricky_dataflow_2` | `loops.while_uniform_iterations.nested_tricky_dataflow_2_vertex` | Fail | 2 loops kept, 31 words |
//!
//! Each `vs.position` is Mesa's plain 24 words and each `fs.fragment` 8, the
//! same as every earlier `nested_tricky_dataflow_2` reference's. The sources
//! are rebuilt from `es2fShaderLoopTests.cpp`'s `createSpecialLoopCase`
//! (VK-GL-CTS 93bca01, `LOOPCOUNT_UNIFORM`); each `.license` sibling names
//! its case.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_loopvs::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// Byte-equal on the shader NIR path only, the kept loops' pass counters left
/// out; the old walks compile other words.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["do_uni_nested_tricky_dataflow_2", "wh_uni_nested_tricky_dataflow_2"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The contract of every `deqp_loopvs_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_loopvs_", SNIR_LOWERED, &[]);
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's, on the old walks")]
fn do_uni_nested_tricky_dataflow_2() {
    mali_ref::assert_matches("deqp_loopvs_do_uni_nested_tricky_dataflow_2");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's, on the old walks")]
fn wh_uni_nested_tricky_dataflow_2() {
    mali_ref::assert_matches("deqp_loopvs_wh_uni_nested_tricky_dataflow_2");
}
