// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251)
//! takes an int, ivecN, bool or bvecN uniform array's element read at a
//! run-time index (`u_arr[i]`, the IR's `LoadUniformIdx`) as it takes a
//! float array's (tests/mali_snir_uniidx.rs), and as Mesa does:
//! glsl_to_nir's `deref_array` of the array by the index
//! (src/shaderc/online/nir/from_ir/uniform_index.rs), `nir_lower_io`'s
//! offset `index * stride` with the stride of the element's dwords (one
//! per component, panfrost's packed uniforms) and, for a bool, the 32-bit
//! load narrowed by `b2b1` (nir_lower_io.c:543-549, nir/io_link.rs
//! `lower_uniforms`); the front end's `I2b` of the block's word
//! (lower.rs `bool_from_block`) is that load's (from_ir/int_bool.rs
//! `bool_uniform`).
//!
//! The programs are this test's, in tests/fixtures/mali_snir_uniidx_types/
//! with Mesa 26.2.1's words drawn by tools/mali/deqp_ref.sh: dEQP-GLES2
//! writes its `shaders.indexing.uniform_array.*` cases for float arrays
//! only, and no dEQP-GLES2 program reads an int, bool or matrix uniform
//! array at a run-time index (tools/mali/snir_deqp.py at f1e38f514):
//!
//! - an index a loop counts (`uniidx_loop_*`): Mesa unrolls the loop and
//!   the reads are at constant offsets; the program compiles through the
//!   path to Mesa's words in both stages;
//! - an index read from a uniform (`u_arr[ui_one]`): the program loads the
//!   element from the block in memory (`LD_PKA`), which the product's
//!   record does not carry yet (snir/product.rs `memory_loads`): the path
//!   refuses it only at that record step, never earlier. Its words are
//!   compared with Mesa's by the library's test
//!   (src/shaderc/online/mali/snir/uniform_index_tests.rs
//!   `an_int_or_bool_element_at_a_uniform_s_index_is_mesa_s_ld_pka`).
//!
//! Not taken yet, refused by name: a matrix array (the front end reads it
//! as a select among every element's columns, from_ir/aggregates.rs) and
//! a struct's array or an array of structs (no struct uniform is a
//! variable on the path yet).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_uniidx_types
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// Programs whose index a loop counts: Mesa's words through the path.
const UNROLLED: &[&str] = &[
    /* ivec3 u_arr[4], the sum of the elements */
    "uniidx_loop_ivec3_fs",
    "uniidx_loop_ivec3_vs",
    /* bool u_arr[4], each element an if's condition */
    "uniidx_loop_bool_fs",
    /* bvec3 u_arr[3], a lane of each element an if's condition */
    "uniidx_loop_bvec3_vs",
];

/// Programs whose index is a uniform's value: an `LD_PKA` of the element.
const LOADED: &[&str] = &[
    "uniidx_int_fs",
    "uniidx_int_vs",
    "uniidx_ivec4_fs",
    "uniidx_ivec4_vs",
    "uniidx_bool_fs",
    "uniidx_bool_vs",
    "uniidx_bvec2_fs",
    "uniidx_bvec2_vs",
];

/// The product's refusal of a program that loads from the block in
/// memory: the one step after the selection a loaded program may stop at.
const RECORD: &str = "the product's shader NIR program: a uniform load from memory (the record's block layout is \
                      not made)";

fn testdata(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_uniidx_types").join(name);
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
fn an_index_a_loop_counts_compiles_to_mesa_s_words() {
    let mut bad = Vec::new();
    for &name in UNROLLED {
        let (vs, fs) = pair(name);
        match compiled(&vs, &fs) {
            Ok((v, f)) => bad.extend(differences(name, &v, &f)),
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn an_index_read_from_a_uniform_is_taken_up_to_the_record() {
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

/// No program stops at the classifier's or the translation's refusal of
/// a run-time index, which named these types before.
#[test]
fn no_program_stops_at_the_run_time_index() {
    for &name in UNROLLED.iter().chain(LOADED) {
        let (vs, fs) = pair(name);
        if let Err(e) = compiled(&vs, &fs) {
            assert!(!e.contains("run-time index"), "{name}: {e}");
        }
    }
}
