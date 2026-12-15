// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A varying lane that only the back end's late fold makes a constant is
//! stored by the vertex shader and loaded by the fragment shader, where the
//! attribute numbering depends on that fold (plan #494 item sf-attrnum,
//! design-smallfam contract C-b). Mesa numbers the attribute locations
//! before the fold and its link keeps the lane computed: `tools/mali/testdata/deqp_attrnum_be_v19`
//! (`shaders.random.basic_expression.vertex.19`, `e * vec4(d, c, b, a)`
//! with `e.z` 0.0) keeps `b` counted, loads `d` alone (`LD_ATTR_IMM`
//! index 2) and stores the folded lanes as `IADD_IMM.i32 r4, 0x0, #0x0`; the
//! fragment shader loads all four lanes. Drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_attrnum_be_v19 --instrument shim`
//! (Mesa 26.2.1's G610 drm-shim, `--uniform-values`); `tests/mali_ref`
//! does the compare.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_attrnum
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn attrnum_basic_expression_vertex_19() {
    mali_ref::assert_matches("deqp_attrnum_be_v19");
}
