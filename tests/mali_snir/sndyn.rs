// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Reads of an array, a matrix or an array of structures at a run-time
//! index (dEQP-GLES2 functional.shaders.indexing.*, struct.* and the like)
//! on the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md). The programs are the `deqp_sndyn_*`
//! references (tools/mali/testdata/<name>.expect.json, Mesa 26.2.1's
//! words).
//!
//! The index is a loop's counter or a uniform. For a local array or matrix
//! Mesa keeps the `deref_array` of the index; `nir_lower_indirect_derefs`
//! makes it an if-ladder that halves the range (`ilt(i, mid)`), and
//! `nir_opt_peephole_select` makes the ladder `bcsel`s (the `ICMP_OR.lt`
//! and `MUX` of the references). The path makes the same `deref_array`
//! (snir/from_ir/aggregates.rs, `Tx::index_read`). These programs write
//! the array at the loop's counter inside the loop's body
//! (`for (..) a[i] = ..;`), a write that aggregates.rs `write` now finds
//! in the block that holds it, not only at the top of `main`.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - every other `deqp_sndyn_*` reference: Mesa's words or a refusal as a
//!   gap, on the path and in the product (`mali_ref::unlisted_changes`,
//!   which prints it).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_sndyn
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
use crate::mali_ref;

use yakogl::shaderc::online::mali::snir::product;

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    /* a local array or matrix written at the loop's counter in the loop,
     * read at uniforms */
    "deqp_sndyn_fs_mat4_uni",
    "deqp_sndyn_fs_vec4_uni",
    "deqp_sndyn_vs_mat3_uni",
    "deqp_sndyn_vs_vec3_uni",
    /* ... read at the counter of a second loop */
    "deqp_sndyn_vs_float_loop",
    "deqp_sndyn_vs_mat2_loop",
    "deqp_sndyn_vs_vec4_loop",
    /* an array varying written at the loop's counter */
    "deqp_sndyn_vs_varying_vec3",
    "deqp_sndyn_fs_struct_uni",
    "deqp_sndyn_vs_struct_loop",
    "deqp_sndyn_vs_nested_calc",
    "deqp_sndyn_vs_struct_uni",
];

/// The product's outcome for `name` with gl_ref.py's struct members set
/// (`differences_members(.., true)`, member order not part of the
/// comparison): the reference was drawn with `--uniform-values`.
fn product_by_members(name: &str) -> mali_ref::Outcome {
    let r = mali_ref::Reference::load(name);
    mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members_but_cap(&r, &pair, true))
}

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(e) => return Err(mali_ref::path_refusal(e)),
    };
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

/// The path's differences from the reference: every one but the FAU
/// words, which the product's record fills after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> yakogl::shaderc::online::store::Serial {
    yakogl::shaderc::online::store::test_lock()
}

#[test]
fn each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        match product_by_members(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A `deqp_sndyn_*` reference that [`LOWERED`] does not name is Mesa's words
/// or refused as a gap, on the path and in the product.
#[test]
fn each_unlisted_reference_is_mesa_s_words_or_a_gap() {
    let _one = serial();
    let bad = mali_ref::unlisted_changes("deqp_sndyn_", LOWERED, &[], path_differences, product_by_members);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
