// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsloop4_*` reference (Mesa
//! 26.2.1 drm-shim, plan #402 item `ref-vsloop4`,
//! `docs/notes/mali-deqp-vsloop4.md`) against the Mali online compiler: the
//! vertex-shader loop shapes of the refusal "Valhall: a loop in a vertex
//! shader is not lowered yet" that no earlier reference draws at the tip.
//! Plan #402 `lower-vsloop4` lowers all seven (nir.rs `vs_kept_begin`'s
//! undefined fp16 pairs and a vec3's lone half, `vs_pair_bcsel16`,
//! `vs_bisect16`, `vs_alu16_by_source`, `vs_mask_compares`): none is refused
//! now. The three vec2 ones are Mesa's words with the kept-loop cap's
//! ([`MATCHED`]); the four vec3 and vec4 ones have Mesa's instructions with
//! the cap's but some of them in another order ([`DIFFERS`], their byte
//! compare `#[ignore]`d): Mesa's `bi_pressure_schedule` reorders the write
//! loop's body (the lone lane's compare and `MUX.v2i16` before the pair's
//! `MUX.v2i16`, the counter's step last), ours keeps the order of Mesa's
//! NIR, which the walk now reproduces (`docs/notes/mali-deqp-vsloop4.md`
//! section 6). `references_pinned` holds both tables and the directory in
//! step. That order is the old walks': on the shader NIR path (`cfg(mali_snir)`,
//! the default build) all seven are Mesa's words with the cap's, so the
//! byte compares of the four run there.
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
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_vsloop4::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references that are Mesa's words with the kept-loop cap's: each with
/// the words of its `vs.varying`, ours and Mesa's (`vs.position` and
/// `fs.fragment` are Mesa's). Ours are Mesa's instructions in Mesa's order
/// with the cap's 3 words per kept loop, compared word by word in the unit
/// tests `deqp_vsloop4_<name>_is_mesa_26_2_1_with_the_loop_cap`
/// (src/shaderc/online/mali/tests.rs, `CapEdit`).
const MATCHED: &[(&str, usize, usize)] =
    &[("idx_vec2_dl_dl", 39, 33), ("idx_vec2_dl_dynsub", 33, 30), ("idx_vec2_dl_static", 28, 25)];

/// The references that the old walks compile with Mesa's instructions and the
/// cap's, some of them in another order (VL4-D to G; the shader NIR path's
/// order is Mesa's, their word counts the same): each with the words of its
/// `vs.varying`, ours and Mesa's, the one region that differs.
const DIFFERS: &[(&str, usize, usize)] = &[
    ("idx_vec3_dl_direct", 36, 33),
    ("idx_vec3_dl_dl", 48, 42),
    ("idx_vec3_dl_dynsub", 49, 46),
    ("idx_vec4_dl_static", 39, 36),
];

#[test]
fn references_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_vsloop4_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = MATCHED.iter().chain(DIFFERS).map(|(n, _, _)| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_vsloop4_* reference has a test and a pin");
}

/// Each reference of `table` compiles, and its `vs.varying` is the one
/// region that differs from Mesa's, with `ours` words to Mesa's `mesa`.
fn words_pinned(table: &[(&str, usize, usize)]) {
    let mut moved = Vec::new();
    for &(name, ours, mesa) in table {
        let full = format!("deqp_vsloop4_{name}");
        let r = mali_ref::Reference::load(&full);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(p) => {
                let d = mali_ref::differences(&r, &p);
                let want = format!("vs.varying: {ours} words ours, {mesa} reference");
                if d.len() != 1 || !d[0].starts_with(&want) {
                    moved.push(format!("{full}: expected only `{want}`, got:\n{}", d.join("\n")));
                }
            }
            Err(e) => moved.push(format!("{full}: refused with: {e}")),
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// Each of [`MATCHED`] compiles, and its `vs.varying` is the one region
/// that differs from Mesa's, by the cap's words.
#[test]
fn matched() {
    words_pinned(MATCHED);
}

/// Each of [`DIFFERS`] compiles with its word counts; a change that makes one
/// Mesa's order moves it to [`MATCHED`] with its `CapEdit` unit test.
#[test]
fn differences_pinned() {
    words_pinned(DIFFERS);
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: compiles; Mesa's words with the loop cap's, some in another order (VL4-D: a vec3 written by the run-time loop counter, read whole), mali-deqp-vsloop4.md section 6"
)]
fn idx_vec3_dl_direct() {
    mali_ref::assert_matches("deqp_vsloop4_idx_vec3_dl_direct");
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: compiles; Mesa's words with two loop caps', some in another order (VL4-E: a vec3 written by one run-time loop's counter, read by a second's), mali-deqp-vsloop4.md section 6"
)]
fn idx_vec3_dl_dl() {
    mali_ref::assert_matches("deqp_vsloop4_idx_vec3_dl_dl");
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: compiles; Mesa's words with the loop cap's, some in another order (VL4-F: a vec3 written by the run-time loop counter, read by a run-time index), mali-deqp-vsloop4.md section 6"
)]
fn idx_vec3_dl_dynsub() {
    mali_ref::assert_matches("deqp_vsloop4_idx_vec3_dl_dynsub");
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: compiles; Mesa's words with the loop cap's, some in another order (VL4-G: a vec4 written by the run-time loop counter, read after the loop by constant lanes), mali-deqp-vsloop4.md section 6"
)]
fn idx_vec4_dl_static() {
    mali_ref::assert_matches("deqp_vsloop4_idx_vec4_dl_static");
}
