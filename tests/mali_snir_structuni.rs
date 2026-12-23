// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251)
//! takes structure uniforms as Mesa does
//! (src/shaderc/online/nir/from_ir/struct_uniforms.rs): one variable of
//! the structure's type for the declaration, a member's read its chain
//! `deref_var`, `deref_struct`, `deref_array` and `load_deref`
//! (glsl_to_nir.cpp:2878-2929), and `nir_lower_io` places each leaf after
//! the fields before it in Mesa's packed uniforms (`get_io_offset`,
//! nir_lower_io.c:279-290, `glsl_count_dword_slots`; nir/io_offset.rs,
//! nir/io_link.rs `lower_uniforms`). A structure is 32-bit whatever its
//! members' qualifiers (lower_precision.cpp:1022-1031): a mediump member's
//! read is converted where a lowered tree reads it.
//!
//! The programs are this test's, in tests/fixtures/mali_snir_structuni/,
//! with Mesa 26.2.1's words drawn by tools/mali/deqp_ref.sh on the
//! drm-shim, written in the forms of dEQP-GLES2's `shaders.struct.uniform`
//! and `uniform_api` cases:
//!
//! - scalars and vectors (`structuni_basic_*`, with a uniform declared
//!   before and after the structure in the vertex shader's), matrices read
//!   by column and a matrix member passed to a matrix parameter
//!   (`structuni_mat_vs`, Mesa's `copy_deref(param, u.m3)`), a highp
//!   matrix product of a member (`structuni_matprod_vs`), nested
//!   structures and arrays of structures at constant indices
//!   (`structuni_nested_*`), bool and int members (`structuni_bool_vs`):
//!   Mesa's words in both stages;
//! - a member's array read at a run-time index (`s.b[ui_one]`,
//!   `structuni_dynidx_fs`): the program loads the element from the block
//!   in memory (`LD_PKA`), which the product's record does not carry yet
//!   (snir/product.rs `memory_loads`): the path refuses it only at that
//!   record step, never earlier.
//!
//! Not taken yet, refused by name: an element of an array of structures
//! read at a run-time index (`s[i].a`: the front end makes it a select
//! among the elements' rows), a structure holding a sampler and a value of
//! the block, `gl_DepthRange`, a member matrix copied or converted whole
//! (`mat2 t = s.m;`, a mediump product), and a fragment shader's uniform-only
//! expression of a member that `nir_opt_varyings` would move into the
//! vertex shader (its deref chain is not cloned across the stages).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_structuni
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// Programs that compile through the path to Mesa's words.
const EQUAL: &[&str] = &[
    "structuni_basic_fs",
    "structuni_basic_vs",
    "structuni_mat_vs",
    "structuni_matprod_vs",
    "structuni_nested_fs",
    "structuni_nested_vs",
    "structuni_bool_vs",
];

/// Programs whose member array is read at a uniform's value: an `LD_PKA`.
const LOADED: &[&str] = &["structuni_dynidx_fs"];

/// The product's refusal of a program that loads from the block in
/// memory: the one step after the selection a loaded program may stop at.
const RECORD: &str = "the product's shader NIR program: a uniform load from memory (the record's block layout is \
                      not made)";

fn testdata(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_structuni").join(name);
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
fn structure_uniforms_compile_to_mesa_s_words() {
    let mut bad = Vec::new();
    for &name in EQUAL {
        let (vs, fs) = pair(name);
        match compiled(&vs, &fs) {
            Ok((v, f)) => bad.extend(differences(name, &v, &f)),
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn a_member_array_at_a_uniform_s_index_is_taken_up_to_the_record() {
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

/// No program stops at the translation's refusal of a structure uniform,
/// which every read of a member met before.
#[test]
fn no_program_stops_at_the_structure_uniform() {
    for &name in EQUAL.iter().chain(LOADED) {
        let (vs, fs) = pair(name);
        if let Err(e) = compiled(&vs, &fs) {
            assert!(!e.contains("a struct or built-in uniform") && !e.contains("structure uniform"), "{name}: {e}");
        }
    }
}
