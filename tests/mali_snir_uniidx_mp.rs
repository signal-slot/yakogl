// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251)
//! takes two shapes of a matrix product whose matrix is a uniform array's
//! element at a run-time index that tests/mali_snir_uniidx_mat.rs left
//! refused, as Mesa does:
//!
//! - a mediump (16-bit) matrix array (`uniform mediump matN u_arr[3]`)
//!   read by a 32-bit product: lower_precision's `lowerp =
//!   f162f(u_arr[i])` ahead of the product, split per column, each
//!   column read again at the index and widened by `f2f32`
//!   (src/shaderc/online/nir/from_ir/matrix.rs
//!   `convert_element_at_index`);
//! - the product's vector a local tree grafting moves into it (`highp
//!   vec2 c = a_coords.xy; u_arr[i] * c`): the product then reads the
//!   swizzled variable again for each term, and Mesa's words are those of
//!   `u_arr[i] * a_coords.xy` (matrix.rs `is_stored_lanes_read`, glsl_ir.rs
//!   `grafts`). `graft_mat2_vs` is the same with a plain mat2 uniform.
//!
//! The programs are this test's, in tests/fixtures/mali_snir_uniidx_mp/
//! with Mesa 26.2.1's words drawn by tools/mali/deqp_ref.sh: dEQP-GLES2
//! has no program that reads a matrix uniform array at a run-time index.
//! The index is a uniform's value, so those programs load from the block
//! in memory (`LD_PKA`), which the product's record does not carry yet
//! (snir/product.rs `memory_loads`): the path stops at that record step
//! and never earlier; their words up to there are compared with Mesa's by
//! the library's test
//! `a_mediump_matrix_array_element_or_a_grafted_vector_at_a_uniform_s_index_is_mesa_s_ld_pka`
//! (src/shaderc/online/mali/snir/uniform_index_tests.rs), which is
//! byte-equal. `graft_mat2_vs` loads nothing from memory and is compared
//! here, through the product.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_uniidx_mp
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// Programs whose index is a uniform's value.
const LOADED: &[&str] = &[
    "uniidx_mp2_fs",
    "uniidx_mp2_vs",
    "uniidx_mp3_fs",
    "uniidx_mp3_vs",
    "uniidx_mp4_fs",
    "uniidx_mp4_vs",
    "uniidx_graft_highp_fs",
    "uniidx_graft_highp_vs",
    "uniidx_graft_mediump_fs",
    "uniidx_graft_mediump_vs",
];

/// Programs the product compiles whole.
const COMPILED: &[&str] = &["graft_mat2_vs"];

/// The product's refusal of a program that loads from the block in
/// memory: the one step after the selection a loaded program may stop at.
const RECORD: &str = "the product's shader NIR program: a uniform load from memory (the record's block layout is \
                      not made)";

fn testdata(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_uniidx_mp").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The value after `"key":` in `s`.
fn after<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("\"{key}\":");
    s.find(&k).map(|i| s[i + k.len()..].trim_start())
}

/// The words of region `name` of a reference (an array of hex strings).
fn region_words(json: &str, name: &str) -> Option<Vec<u64>> {
    let r = after(json, name)?;
    let w = after(r, "words")?;
    let end = w.find(']')?;
    Some(w[1..end].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect())
}

fn trim(w: &[u64]) -> Vec<u64> {
    let mut v = w.to_vec();
    while v.last() == Some(&0) {
        v.pop();
    }
    v
}

/// The program through the path: both stages' words, or the refusal.
fn compiled(vs: &str, fs: &str) -> Result<(Vec<u64>, Vec<u64>), String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(p) => Ok((p.vs.code.to_vec(), p.fs.code.to_vec())),
        Err(PassError::Refused { pass, shape }) => Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => Err(format!("{e:?}")),
    }
}

/// The differences of the path's words from Mesa's: the vertex shader's
/// position then varying program (the varying one at the reference's
/// `secondary_offset`, in bytes), the fragment shader's.
fn differences(name: &str, vs: &[u64], fs: &[u64]) -> Vec<String> {
    let json = testdata(&format!("{name}.expect.json"));
    let mut want_vs = region_words(&json, "vs.position").expect("the reference has vs.position");
    if let Some(var) = region_words(&json, "vs.varying") {
        let off = after(&json, "secondary_offset")
            .and_then(|t| t.split(',').next()?.trim().parse::<usize>().ok())
            .expect("a reference with a varying program has its secondary_offset");
        want_vs.resize(off / 8, 0);
        want_vs.extend(var);
    }
    let want_fs = region_words(&json, "fs.fragment").expect("the reference has fs.fragment");
    let mut d = Vec::new();
    for (stage, ours, theirs) in [("vertex", trim(vs), trim(&want_vs)), ("fragment", trim(fs), trim(&want_fs))] {
        if ours != theirs {
            let at = ours.iter().zip(&theirs).position(|(a, b)| a != b).unwrap_or(ours.len().min(theirs.len()));
            d.push(format!(
                "{name} {stage}: {} words ours, {} Mesa's; first difference at word {at}: {:x?} ours, {:x?} Mesa's",
                ours.len(),
                theirs.len(),
                ours.get(at),
                theirs.get(at)
            ));
        }
    }
    d
}

fn pair(name: &str) -> (String, String) {
    (testdata(&format!("{name}.vert")), testdata(&format!("{name}.frag")))
}

#[test]
fn a_mediump_matrix_array_or_a_grafted_vector_at_a_uniform_s_index_is_taken_up_to_the_record() {
    let mut bad = Vec::new();
    for &name in LOADED {
        let (vs, fs) = pair(name);
        match compiled(&vs, &fs) {
            Ok((v, f)) => bad.extend(differences(name, &v, &f)),
            Err(e) if e == RECORD => {}
            Err(e) => bad.push(format!("{name}: refused before the record: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A grafted vector of a plain matrix uniform's product is Mesa's words
/// through the product.
#[test]
fn a_grafted_vector_of_a_matrix_product_is_mesa_s_words() {
    let mut bad = Vec::new();
    for &name in COMPILED {
        let (vs, fs) = pair(name);
        match compiled(&vs, &fs) {
            Ok((v, f)) => bad.extend(differences(name, &v, &f)),
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// No program stops at the two refusals these shapes met before.
#[test]
fn no_program_stops_at_the_16_bit_array_or_the_grafted_local() {
    for &name in LOADED.iter().chain(COMPILED) {
        let (vs, fs) = pair(name);
        if let Err(e) = compiled(&vs, &fs) {
            assert!(
                !e.contains("16-bit matrix array") && !e.contains("grafted local read by a matrix product"),
                "{name}: {e}"
            );
        }
    }
}
