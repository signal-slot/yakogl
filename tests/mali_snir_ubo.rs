// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251)
//! lays the uniform block and loads it as Mesa does in three shapes its
//! selection and layout refused (the finding of issue #31799):
//!
//! - a uniform array the link cuts (`ubo_uapi_random_*`, dEQP-GLES2
//!   uniform_api.random.4, .34, .42, .60, .76, .80): the link sizes an
//!   array to the highest element any stage reads, plus one
//!   (`update_array_sizes`, gl_nir_link_uniforms.c:196-262), and lays the
//!   block with that type, so the uniform after it starts inside the
//!   declared array (`int u_var2[4]` read at `[2]` takes three words). The
//!   layout cuts the array's row to the variable's elements (snir/select.rs
//!   `trimmed_arrays`). The refusal was "a uniform other than a float,
//!   vec2, vec3, vec4 or mat4" (`MaliError::UniformType`, the uniform in a
//!   word an earlier one's rows take).
//! - a 64-bit `load_ubo` (`ubo_a8_*`, texture.format.a8_2d_npot and
//!   a8_cube_npot): `nir_opt_load_store_vectorize` joins two vec4 fp16
//!   uniforms into one `64x2 load_ubo` read by `unpack_64_4x16`
//!   (bifrost_nir.c:182-199 `mem_vectorize_cb`, :310); `bi_emit_load_ubo`
//!   loads its `num_components * bit_size` bits and splits them into words
//!   (bifrost_compile.c:869-884, :983-995). The refusal was "a load_ubo of
//!   1, 8 or 64 bits".
//! - a uniform the link moves into the vertex shader (`ubo_ce_array_fragment`,
//!   `ubo_const_float_input_fragment`: shaders.constant_expressions.
//!   complex_types.array_fragment, shaders.constants.float_input_fragment):
//!   `nir_opt_varyings` moves the fragment shader's uniform-only
//!   `eps * abs(ref_out0) + eps` into the vertex shader, which then reads
//!   `ref_out0`, a uniform its source does not declare. The refusal was
//!   "UboLayout::from_loads: a uniform the shader does not declare (moved
//!   by the link)".
//!
//!   The vertex record names the moved uniform (snir/product.rs
//!   `with_moved_rows`) at the dword the vertex layout gave it, after the
//!   vertex shader's own block (snir/select.rs `moved_dword`), so the GL
//!   core writes it into the vertex block too.
//!
//! A fourth shape is a load past the FAU's 128 words (`deqp_snir_ubo_r21`,
//! dEQP-GLES2 uniform_api.random.21, its pair and Mesa's words in
//! tools/mali/testdata/, drawn with `--zero-uniforms`: a struct uniform
//! holds a sampler). Mesa's `bi_pick_ubo` stops pushing at the first load
//! that does not fit, and every load from there on stays an `LD_PKA` from
//! uniform buffer 0 (bi_opt_push_ubo.c:120-147, :183-186), `u_var3`, a
//! mediump float alone in its word, an `LD_PKA.i16`. The refusal was "a
//! uniform past the FAU's 128 words" (`MaliError::UboFallback`): the path
//! kept no block for a program that loads one (mod.rs
//! `finish_passes_nir`), and `fau.rs`
//! `keep_loads` loaded no 16-bit word.
//!
//! The programs are dEQP-GLES2's, in tests/fixtures/mali_snir_ubo/, with
//! Mesa 26.2.1's words drawn by tools/mali/deqp_ref.sh on the drm-shim
//! (`--uniform-values`). Each is compiled twice: by
//! `snir::product::compile_program` (the words), and by the product's
//! entry at glLinkProgram, `mali::compile_program_stage`, whose records
//! are compared with the reference's words and facts, the FAU words'
//! values read through each record's uniform table included
//! (tests/mali_ref `differences`): the uniform block the GL core fills is
//! the one the program reads.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_ubo
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]

mod mali_ref;

use mali_ref::{Pair, Reference};
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::{compile_program_stage, MaliShader};
use yakogl::shaderc::online::store;
use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// uniform_api.random.*: an array the link cuts.
const CUT: &[&str] = &[
    "ubo_uapi_random_4",
    "ubo_uapi_random_34",
    "ubo_uapi_random_42",
    "ubo_uapi_random_60",
    "ubo_uapi_random_76",
    "ubo_uapi_random_80",
];

/// texture.format.a8_*: a 64-bit load_ubo.
const WIDE: &[&str] = &["ubo_a8_2d_npot", "ubo_a8_cube_npot"];

/// A uniform the link moves into the vertex shader.
const MOVED: &[&str] = &["ubo_ce_array_fragment", "ubo_const_float_input_fragment"];

/// The three refusals none of these programs may stop at.
const STOPS: &[&str] = &[
    "a uniform other than a float, vec2, vec3, vec4 or mat4",
    "a load_ubo of 1, 8 or 64 bits",
    "a uniform the shader does not declare (moved by the link)",
];

fn testdata(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_ubo").join(name);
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
        Err(PassError::Mali(e)) => Err(e.message().to_string()),
    }
}

/// The differences of the path's words from Mesa's: the vertex shader's
/// position then varying program (the varying one at the reference's
/// `secondary_offset`, in bytes), the fragment shader's.
fn differences(name: &str, vs: &[u64], fs: &[u64]) -> Vec<String> {
    differences_from(name, &testdata(&format!("{name}.expect.json")), vs, fs)
}

/// [`differences`] against the reference `json`.
fn differences_from(name: &str, json: &str, vs: &[u64], fs: &[u64]) -> Vec<String> {
    let json = json.to_string();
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

fn mesa_s_words(names: &[&str]) {
    let mut bad = Vec::new();
    for &name in names {
        let (vs, fs) = pair(name);
        match compiled(&vs, &fs) {
            Ok((v, f)) => bad.extend(differences(name, &v, &f)),
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn an_array_the_link_cuts_gives_mesa_s_words() {
    mesa_s_words(CUT);
}

#[test]
fn a_64_bit_load_ubo_gives_mesa_s_words() {
    mesa_s_words(WIDE);
}

#[test]
fn a_uniform_the_link_moves_gives_mesa_s_words() {
    mesa_s_words(MOVED);
}

/// None of the programs stops at one of the three refusals.
#[test]
fn no_program_stops_at_the_three_refusals() {
    for &name in CUT.iter().chain(WIDE).chain(MOVED) {
        let (vs, fs) = pair(name);
        if let Err(e) = compiled(&vs, &fs) {
            assert!(!STOPS.iter().any(|s| e.contains(s)), "{name}: {e}");
        }
    }
}

/// The program of fixture `name` through the product's entry at
/// glLinkProgram, both stages' records.
fn records(name: &str) -> (Reference, Pair) {
    let (vs, fs) = pair(name);
    let r =
        Reference { name: name.into(), vs, fs, json: testdata(&format!("{name}.expect.json")), uniform_values: true };
    let _keep = store::test_keep();
    let src = product::Sources { vs: r.vs.as_bytes(), fs: r.fs.as_bytes(), map: None };
    let mut stages = [SHC_STAGE_VERTEX, SHC_STAGE_FRAGMENT].map(|stage| {
        store::with_scratch(|scratch| {
            let (sh, _) = compile_program_stage(stage, src, 1, scratch, store::keep())
                .unwrap_or_else(|e| panic!("{name}: the shader NIR path refuses stage {stage}: {e:?}"));
            assert_eq!(MaliShader::of(&sh).expect("a Mali record").program, 1, "{name}: the stage is the program's");
            mali_ref::stage_of(&sh)
        })
    });
    let p = Pair { vs: stages[0].take().expect("the vertex stage"), fs: stages[1].take().expect("the fragment stage") };
    (r, p)
}

/// The records give Mesa's words and facts, the FAU words' values through
/// the records' uniform tables.
#[test]
fn the_records_read_the_uniforms_mesa_s_program_reads() {
    let mut bad = Vec::new();
    for &name in CUT.iter().chain(WIDE).chain(MOVED) {
        let (r, p) = records(name);
        bad.extend(mali_ref::differences_members(&r, &p, true).into_iter().map(|d| format!("{name}: {d}")));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The vertex record of a program whose link moved a uniform names it, at
/// a dword past the vertex shader's own block; a program whose link moved
/// none keeps its vertex table as the source declares it.
#[test]
fn the_vertex_record_names_the_moved_uniform() {
    for &name in MOVED {
        let (_, p) = records(name);
        let row = p.vs.uniforms.iter().find(|u| u.0 == "ref_out0");
        assert!(row.is_some(), "{name}: the vertex record names ref_out0: {:?}", p.vs.uniforms);
    }
    for &name in CUT.iter().chain(WIDE) {
        let (r, p) = records(name);
        for u in &p.vs.uniforms {
            assert!(
                r.vs.contains(u.0.split(['.', '[']).next().unwrap_or("")),
                "{name}: {} is the vertex source's",
                u.0
            );
        }
    }
}

/// uniform_api.random.21: the reference in tools/mali/testdata, drawn
/// without uniform values (every uniform word is 0).
const PAST_FAU: &str = "deqp_snir_ubo_r21";

fn past_fau() -> Reference {
    Reference { uniform_values: false, ..Reference::load(PAST_FAU) }
}

/// Both stages of uniform_api.random.21 load the words past the FAU's 128
/// from uniform buffer 0 and give Mesa's words.
#[test]
fn a_load_past_the_fau_gives_mesa_s_words() {
    let r = past_fau();
    let d = match compiled(&r.vs, &r.fs) {
        Ok((v, f)) => differences_from(PAST_FAU, &r.json, &v, &f),
        Err(e) => vec![format!("{PAST_FAU}: refused: {e}")],
    };
    assert!(d.is_empty(), "{}", d.join("\n"));
}

/// The records of uniform_api.random.21 give Mesa's words and facts, and
/// each keeps the uniform block its program loads from memory.
///
/// Compiled in a scratch of its own: when this was written the path's
/// runs held more than the product's `store::SCRATCH_BYTES` (4 MiB) for
/// this program ("the scratch arena ran out"), which is the scratch's
/// question, not the block's; tests/mali_snir_routegap.rs has the
/// program in the product's scratch.
#[test]
fn the_records_keep_the_block_past_the_fau() {
    let r = past_fau();
    let _keep = store::test_keep();
    let src = product::Sources { vs: r.vs.as_bytes(), fs: r.fs.as_bytes(), map: None };
    let mut stages = [SHC_STAGE_VERTEX, SHC_STAGE_FRAGMENT].map(|stage| {
        let mut buf = vec![0u8; 64 << 20];
        let scratch = yakogl::shaderc::online::arena::Arena::new(&mut buf);
        let (sh, _) = compile_program_stage(stage, src, 1, &scratch, store::keep())
            .unwrap_or_else(|e| panic!("{PAST_FAU}: the shader NIR path refuses stage {stage}: {e:?}"));
        let rec = MaliShader::of(&sh).expect("a Mali record");
        assert!(!rec.ubo.is_empty(), "{PAST_FAU}: stage {stage} keeps the block it loads");
        Some(mali_ref::stage_of(&sh))
    });
    let p = Pair { vs: stages[0].take().expect("the vertex stage"), fs: stages[1].take().expect("the fragment stage") };
    let d = mali_ref::differences_members(&r, &p, true);
    assert!(d.is_empty(), "{PAST_FAU}: {}", d.join("\n"));
}
