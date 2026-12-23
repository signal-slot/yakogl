// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A sampler uniform declared after a structure uniform on the Mali's
//! shader NIR path (feature `mali-shader-nir`, issue #11251, the finding
//! on issue #31799): six dEQP-GLES2 programs (`uniform_api.random.*`)
//! stopped at `gl_nir_link_uniforms`: "a sampler uniform after a uniform
//! of a structure type".
//!
//! `gl_nir_link_uniforms` numbers the samplers in the order of the uniform
//! variables, a structure's own first, field by field (`get_next_index`,
//! gl_nir_link_uniforms.c:797-829): a structure with no sampler in it
//! takes no index, so the samplers after it keep theirs. The translation's
//! structure uniforms (nir/from_ir/struct_uniforms.rs) are made whole and
//! never hold a sampler (a structure of samplers is split by tex.rs,
//! `lower@<path>`), so `opaque_indices` (nir/lower_samplers.rs) now steps
//! over them; a structure the shader knows only from a print still
//! refuses a sampler after it. The programs are the harvest's, in
//! tests/fixtures/mali_snir_sampler_after_struct/, with Mesa 26.2.1's
//! words drawn by tools/mali/deqp_ref.sh on the drm-shim
//! (`--instrument shim --zero-uniforms`). tests/mali_snir_sampler_struct.rs
//! is the samplers *in* structures.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_sampler_after_struct
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// Programs that compile through the path to Mesa's words.
const EQUAL: &[&str] = &["sas_random9", "sas_random48", "sas_random49", "sas_random62"];

fn testdata(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/mali_snir_sampler_after_struct")
        .join(name);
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
fn a_sampler_after_a_structure_uniform_is_linked_to_mesa_s_words() {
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

/// No program stops at the link's refusal of a sampler after a structure.
#[test]
fn no_program_stops_at_the_sampler_after_a_structure() {
    for &name in EQUAL {
        let (vs, fs) = pair(name);
        if let Err(e) = compiled(&vs, &fs) {
            assert!(!e.contains("a sampler uniform after"), "{name}: {e}");
        }
    }
}
