// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `nir_opt_varyings` on the Mali's shader NIR path (feature
//! `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md) moves a
//! fragment expression into the vertex shader through a uniform array's
//! element or a structure's member, as Mesa's nir_opt_varyings.c does
//! (src/shaderc/online/nir/opt_varyings.rs): an element takes its array's
//! and its index's flags and a member its structure's
//! (`update_movable_flags`, :3927-3998), the moved expression's loads
//! include an element's index (`gather_used_input_loads`, :4059-4079), and
//! the clone in the vertex shader rebuilds the deref chain from the
//! variable (`clone_ssa_impl`, :2748-2787).
//!
//! The programs are the dEQP-GLES2 harvest's (tools/cts/deps.toml
//! `DEQP_ES2_PROGRAMS`, VK-GL-CTS 93bca01) verbatim, each case named in its
//! `.license`, in tests/fixtures/mali_snir_varyings_uniarray/, with Mesa
//! 26.2.1's words drawn by
//! `tools/mali/deqp_ref.sh <vert> <frag> <name> --instrument shim`:
//!
//! - array elements at constant indices
//!   (`uniform_api.value.initial.get_uniform.basic_array.*`): float
//!   (`arr_float`), vec4 (`arr_vec4`), mat4 (`arr_mat4`) and int
//!   (`arr_int`) arrays;
//! - structure members (`get_uniform.basic_struct.int_ivec4_both`,
//!   `struct_int_ivec4`; `shaders.linkage.uniform_struct_partial_vec4_float`,
//!   `usp_vec4_float`; `shaders.linkage.uniform_struct_use_case_rip`,
//!   `struct_rip`);
//! - chains of both: nested structures with arrays
//!   (`get_uniform.nested_structs_arrays.int_ivec4_both`, `struct_nested`),
//!   an array of structures (`get_uniform.struct_in_array.int_ivec4_both`,
//!   `struct_in_array`) and arrays in a structure
//!   (`get_uniform.array_in_struct.int_ivec4_both`, `array_in_struct`).
//!
//! Every one is Mesa's words in both stages on the path.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_varyings_uniarray
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The refusal the code motion gave before it went through an element or
/// a member.
const UELEM: &str = "a code motion through a uniform array or structure element";

/// Array elements at constant indices.
const ELEMENTS: &[&str] = &["arr_float", "arr_vec4", "arr_mat4", "arr_int"];

/// Structure members.
const MEMBERS: &[&str] = &["struct_int_ivec4", "usp_vec4_float", "struct_rip"];

/// Chains of elements and members.
const CHAINS: &[&str] = &["struct_nested", "struct_in_array", "array_in_struct"];

fn testdata(name: &str) -> String {
    let p =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_varyings_uniarray").join(name);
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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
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

/// Each program of `names` compiles through the path to Mesa's words.
fn mesa_s_words(names: &[&str]) {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in names {
        let (vs, fs) = (testdata(&format!("{name}.vert")), testdata(&format!("{name}.frag")));
        match compiled(&vs, &fs) {
            Ok((v, f)) => bad.extend(differences(name, &v, &f)),
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn a_motion_through_an_array_element_is_mesa_s_words() {
    mesa_s_words(ELEMENTS);
}

#[test]
fn a_motion_through_a_structure_member_is_mesa_s_words() {
    mesa_s_words(MEMBERS);
}

#[test]
fn a_motion_through_a_chain_of_elements_and_members_is_mesa_s_words() {
    mesa_s_words(CHAINS);
}

/// No program stops at the refusal the code motion gave before.
#[test]
fn no_program_stops_at_the_element_or_member() {
    let _one = serial();
    for &name in ELEMENTS.iter().chain(MEMBERS).chain(CHAINS) {
        let (vs, fs) = (testdata(&format!("{name}.vert")), testdata(&format!("{name}.frag")));
        if let Err(e) = compiled(&vs, &fs) {
            assert!(!e.contains(UELEM), "{name}: {e}");
        }
    }
}
