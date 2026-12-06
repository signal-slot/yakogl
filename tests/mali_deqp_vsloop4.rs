// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsloop4_*` reference (Mesa
//! 26.2.1 drm-shim, plan #402 item `ref-vsloop4`,
//! `docs/notes/mali-deqp-vsloop4.md`) against the Mali online compiler: the
//! vertex-shader loop shapes of the refusal "Valhall: a loop in a vertex
//! shader is not lowered yet" that no earlier reference draws at the tip.
//! Every one is refused, so each is `#[ignore]`d with its refusal;
//! `refusals_pinned` runs now and holds each refusal's text, so a lowering
//! must move its pin (and remove the `#[ignore]`).
//!
//! HOST-ONLY at `f1f8bc63` (`tools/mali/deqp-host-measure.sh` over the 196
//! VS loop cases of
//! `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055/refusals.tsv`), 53
//! cases still first refuse with the VS loop refusal. 37 of them have a
//! byte-equal vertex source among the earlier references
//! (`deqp_loops2_vs_*`, `deqp_vsloop{,2}_*`, `deqp_loops3_vs_fn_*`,
//! `deqp_idxloc_vs_vec3_dl_component`); the two left among `loops.*`
//! (`{while,do_while}_uniform_iterations.nested_tricky_dataflow_2_vertex`)
//! are the `nested_tricky_dataflow_2` shape that four earlier references of
//! the other loop and bound combinations draw. That leaves the 14
//! `indexing.vector_subscript.vec{2,3,4}_dynamic_loop_subscript_write_*_read_vertex`
//! cases (V4 of `docs/notes/mali-deqp-idxloc.md`; all NotSupported on the
//! board at `8ff01055`, with this same refusal as their text). Grouped
//! by Mesa's `vs.varying` program (the same words, word for word), they are
//! nine programs: two already referenced, seven drawn here. The `sequence`
//! shape (LP7) is not among the 53 and is not drawn here (`lower-vsloop-seq`).
//!
//! | shape | reference here | cases (read kinds), HOST-ONLY | board | Mesa `vs.varying` |
//! |---|---|---|---|---|
//! | VL4-A vec2, read after the loop by constant lanes | `idx_vec2_dl_static` | vec2 `static_subscript`, `static_loop_subscript`, `component`, `direct` (4) | 4 NS | 1 loop kept, 25 words |
//! | VL4-B vec2, read in a second run-time loop | `idx_vec2_dl_dl` | vec2 `dynamic_loop_subscript` (1) | 1 NS | 2 loops kept, 33 words |
//! | VL4-C vec2, read by a run-time index | `idx_vec2_dl_dynsub` | vec2 `dynamic_subscript` (1) | 1 NS | 1 loop kept, 30 words |
//! | VL4-D vec3, `direct` read | `idx_vec3_dl_direct` | vec3 `direct` (1) | 1 NS | 1 loop kept, 33 words |
//! | VL4-E vec3, read in a second run-time loop | `idx_vec3_dl_dl` | vec3 `dynamic_loop_subscript` (1) | 1 NS | 2 loops kept, 42 words |
//! | VL4-F vec3, read by a run-time index | `idx_vec3_dl_dynsub` | vec3 `dynamic_subscript` (1) | 1 NS | 1 loop kept, 46 words |
//! | VL4-G vec4, read after the loop by constant lanes | `idx_vec4_dl_static` | vec4 `static_subscript`, `static_loop_subscript`, `component` (3) | 3 NS | 1 loop kept, 36 words |
//! | (covered) vec3, constant lanes | `deqp_idxloc_vs_vec3_dl_component` | vec3 `component`, `static_subscript`, `static_loop_subscript` (3) | 3 NS | 1 loop kept, 33 words |
//! | (covered) vec4 `direct`, `dynamic_loop_subscript`, `dynamic_subscript` | `deqp_loops2_vs_idx_vec_{w_direct,dldl,w_dynsub}` | 3 | 3 NS | byte-equal sources |
//!
//! Every `vs.position` is Mesa's plain 24 words and every `fs.fragment` 8.
//! The sources are verbatim from the host run's `.qpa` (VK-GL-CTS 93bca01;
//! each `.license` sibling names its case).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsloop4
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `MaliError::LoopVertex`.
const LOOP_VERTEX: &str = "Valhall: a loop in a vertex shader is not lowered yet";

/// Every reference with its refusal at the tip (all refused).
const REFUSED: &[(&str, &str)] = &[
    ("idx_vec2_dl_dl", LOOP_VERTEX),
    ("idx_vec2_dl_dynsub", LOOP_VERTEX),
    ("idx_vec2_dl_static", LOOP_VERTEX),
    ("idx_vec3_dl_direct", LOOP_VERTEX),
    ("idx_vec3_dl_dl", LOOP_VERTEX),
    ("idx_vec3_dl_dynsub", LOOP_VERTEX),
    ("idx_vec4_dl_static", LOOP_VERTEX),
];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_vsloop4_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = REFUSED.iter().map(|(n, _)| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_vsloop4_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_vsloop4_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

#[test]
#[ignore = "refused: a loop in a vertex shader (VL4-A: a vec2 written by the run-time loop counter, read after the loop by constant lanes), mali-deqp-vsloop4.md"]
fn idx_vec2_dl_static() {
    mali_ref::assert_matches("deqp_vsloop4_idx_vec2_dl_static");
}

#[test]
#[ignore = "refused: a loop in a vertex shader (VL4-B: a vec2 written by one run-time loop's counter, read by a second's), mali-deqp-vsloop4.md"]
fn idx_vec2_dl_dl() {
    mali_ref::assert_matches("deqp_vsloop4_idx_vec2_dl_dl");
}

#[test]
#[ignore = "refused: a loop in a vertex shader (VL4-C: a vec2 written by the run-time loop counter, read by a run-time index), mali-deqp-vsloop4.md"]
fn idx_vec2_dl_dynsub() {
    mali_ref::assert_matches("deqp_vsloop4_idx_vec2_dl_dynsub");
}

#[test]
#[ignore = "refused: a loop in a vertex shader (VL4-D: a vec3 written by the run-time loop counter, read whole), mali-deqp-vsloop4.md"]
fn idx_vec3_dl_direct() {
    mali_ref::assert_matches("deqp_vsloop4_idx_vec3_dl_direct");
}

#[test]
#[ignore = "refused: a loop in a vertex shader (VL4-E: a vec3 written by one run-time loop's counter, read by a second's), mali-deqp-vsloop4.md"]
fn idx_vec3_dl_dl() {
    mali_ref::assert_matches("deqp_vsloop4_idx_vec3_dl_dl");
}

#[test]
#[ignore = "refused: a loop in a vertex shader (VL4-F: a vec3 written by the run-time loop counter, read by a run-time index), mali-deqp-vsloop4.md"]
fn idx_vec3_dl_dynsub() {
    mali_ref::assert_matches("deqp_vsloop4_idx_vec3_dl_dynsub");
}

#[test]
#[ignore = "refused: a loop in a vertex shader (VL4-G: a vec4 written by the run-time loop counter, read after the loop by constant lanes), mali-deqp-vsloop4.md"]
fn idx_vec4_dl_static() {
    mali_ref::assert_matches("deqp_vsloop4_idx_vec4_dl_static");
}
