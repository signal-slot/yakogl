// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Halfswap contract C1 (plan #494 fix-halfswap-c1): a `gl_FragColor` word
//! of two lanes of one varying load that stand in two different aligned
//! pairs of the load, made as Mesa 26.2.1's bifrost compiler makes it:
//! `MKVEC.v2i16` of one half of each pair's conversion, a pair converted
//! with its odd lane low where the colour stores that lane first
//! (`src/shaderc/online/mali/nir_fs/halfswap.rs`).
//!
//! The references `tools/mali/testdata/deqp_halfswap_c1_*` are dEQP-GLES2
//! programs that refused as `ColourForm` (`vectorise`'s "a swizzle of a
//! compacted load has no reference") before C1, taken verbatim from the
//! `.qpa` of `tools/mali/deqp-host-measure.sh` (VK-GL-CTS 93bca01) and drawn
//! with `tools/mali/deqp_ref.sh --instrument shim` (`--uniform-values`); the
//! `.license` files name each case. C1's other byte-equal cases are pinned
//! where their references already were: `deqp_cfdead_fs_float_cond_dead`
//! (random.conditionals.fragment.60) and `deqp_cfdead_vs_const_nested`
//! (random.conditionals.combined.22) in `tests/mali_deqp_cfdead.rs`,
//! `deqp_mixprec2_rnd_tex140` in `tests/mali_deqp_mixprec2.rs`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_halfswap_c1
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

fn name(short: &str) -> String {
    format!("deqp_halfswap_c1_{short}")
}

/// The references whose program is byte-equal to Mesa's.
const MATCHED: &[&str] = &[
    // `v_color` with its y lane the constant the link propagates and z
    // converted alone: `MKVEC.v2i16 r1, r0^.h1, r1^.h0`
    // (random.basic_expression.vertex.32)
    "bexpr_vertex_32",
    // packed float varyings read out of packing order
    // (random.basic_expression.combined.27 and fragment.27)
    "bexpr_combined_27",
    "bexpr_fragment_27",
    // a vec4 varying swizzled as the colour (random.conditionals.fragment.22)
    "cond_fragment_22",
    // random.swizzle.fragment.23 and .43
    "swz_fragment_23",
    "swz_fragment_43",
];

/// The references whose fragment program is Mesa's while the vertex
/// shader's varying program is not (its loads and stores in another
/// order, a vertex matter C1 does not change): random.comparison_ops.vertex.33,
/// as `deqp_varylink2_vec_uniform` (random.basic_expression.vertex.27) in
/// `tests/mali_deqp_varylink2.rs`.
const FS_MATCHED: &[&str] = &["cmp_vertex_33"];

#[test]
fn matched() {
    for short in MATCHED {
        mali_ref::assert_matches(&name(short));
    }
}

#[test]
fn fragment_matched() {
    for short in FS_MATCHED {
        let r = mali_ref::Reference::load(&name(short));
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{short}: refused: {e}"));
        let fs: Vec<_> = mali_ref::differences(&r, &pair).into_iter().filter(|d| d.starts_with("fs")).collect();
        assert!(fs.is_empty(), "{short}:\n{}", fs.join("\n"));
    }
}

/// Every `deqp_halfswap_c1_*` reference on disk is pinned above and has its
/// six files (the pair, its `.license` files, `expect.json` and `.nir.sha`).
#[test]
fn references_complete() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_prefix("deqp_halfswap_c1_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut pinned: Vec<String> = MATCHED.iter().chain(FS_MATCHED).map(|s| s.to_string()).collect();
    pinned.sort();
    assert_eq!(on_disk, pinned);
    for short in &on_disk {
        for ext in ["vert", "frag", "vert.license", "frag.license", "expect.json", "nir.sha"] {
            let p = dir.join(format!("{}.{ext}", name(short)));
            assert!(p.is_file(), "{} missing", p.display());
        }
    }
}
