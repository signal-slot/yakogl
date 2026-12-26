// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251)
//! takes a program with more than 128 loads of the uniform block, as Mesa
//! does. The layout's table of loads (snir/select.rs `ubo_layout`,
//! select.rs `UboLayout::from_loads`) held 128, and a program with more
//! stopped at "UboLayout::from_loads: more than 128 loads of the uniform
//! block" (dEQP-GLES2 uniform_api.random.23 meets it once its earlier
//! stops are gone).
//!
//! Mesa counts no loads: `bi_analyze_ranges` keeps a range per word of the
//! block (bi_opt_push_ubo.c:37-41, :49-88), and `bi_pick_ubo` pushes them
//! in word order while the FAU has room for the next one; at the first
//! that does not fit it stops, and that load and every one after it stay
//! `LD_PKA`s of uniform buffer 0 (:120-147, :183-186). fau.rs `push_ubo`
//! and `keep_loads` are that push; the table now holds every load the
//! push reads (`fau::UBO_WORDS`).
//!
//! The pair `snir_ubo_loads130` (tools/mali/testdata/) is a highp fragment
//! shader that reads the x of each of the 130 elements of `vec2 u_v[130]`:
//! 130 loads of one word at word 2 i, none joined (the unread y is a hole,
//! bifrost_nir.c `mem_vectorize_cb`). After the four blend constants the
//! FAU has 124 words: the loads of u_v[0..124] are pushed and the six of
//! u_v[124..130] stay `LD_PKA.i32` at byte 8 i, their offsets
//! `IADD_IMM.i32`s (no FAU word left for a constant: fau.rs
//! `lower_constants`). Mesa 26.2.1's words of the pair are beside it,
//! drawn by tools/mali/deqp_ref.sh with the pan_shc instrument (a highp
//! pair, README-deqp_ref.md), and both stages are compared with them: by
//! `snir::product::compile_program` (the words), and through the
//! product's entry at glLinkProgram, `mali::compile_program_stage`, whose
//! records are compared with the reference's words and facts
//! (tests/mali_ref `differences`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_ubo_loads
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

const NAME: &str = "snir_ubo_loads130";

fn pair() -> (String, String) {
    let r = Reference::load(NAME);
    (r.vs, r.fs)
}

/// The value after `"key":` in `s`.
fn after<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("\"{key}\":");
    s.find(&k).map(|i| s[i + k.len()..].trim_start())
}

/// The words of region `name` of the reference, the zeros after the last
/// instruction left out.
fn region_words(json: &str, name: &str) -> Vec<u64> {
    let w = after(json, name).and_then(|r| after(r, "words")).unwrap_or_else(|| panic!("{NAME}: no region {name}"));
    let end = w.find(']').expect("the words end");
    let mut v: Vec<u64> =
        w[1..end].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect();
    while v.last() == Some(&0) {
        v.pop();
    }
    v
}

/// The program through the path: both stages' words, or the refusal.
fn compiled(vs: &str, fs: &str) -> Result<(Vec<u64>, Vec<u64>), String> {
    let _keep = store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(p) => Ok((p.vs.code.to_vec(), p.fs.code.to_vec())),
        Err(PassError::Refused { pass, shape }) => Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => Err(e.message().to_string()),
    }
}

/// The pair compiles on the path: the 130 loads are no refusal.
#[test]
fn more_than_128_loads_of_the_block_compile() {
    let (vs, fs) = pair();
    let loads = fs.matches("u_v[").count() - 1;
    assert!(loads > 128, "{NAME} reads {loads} elements");
    if let Err(e) = compiled(&vs, &fs) {
        panic!("{NAME}: refused: {e}");
    }
}

/// The path gives Mesa's words in both stages: the first 124 loads read
/// from the FAU, the last six from memory.
#[test]
fn the_loads_split_as_mesa_s_and_give_its_words() {
    let r = Reference::load(NAME);
    let (mut v, mut f) = compiled(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{NAME}: refused: {e}"));
    for w in [&mut v, &mut f] {
        while w.last() == Some(&0) {
            w.pop();
        }
    }
    assert!(r.json.contains("\"secondary_offset\": null"), "{NAME}: the vertex shader has no varying program");
    let mut bad = Vec::new();
    for (stage, ours, region) in [("vertex", &v, "vs.position"), ("fragment", &f, "fs.fragment")] {
        bad.extend(mali_ref::word_diff(&format!("{NAME} {stage}"), ours, &region_words(&r.json, region)));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Through the product's entry at glLinkProgram the fragment record keeps
/// the block its program loads from memory (the loads the FAU had no room
/// for), the vertex record, which loads none, keeps none, and both give
/// Mesa's words and facts.
#[test]
fn the_fragment_record_keeps_the_block_of_the_loads_left() {
    let r = Reference::load(NAME);
    let _keep = store::test_keep();
    let src = product::Sources { vs: r.vs.as_bytes(), fs: r.fs.as_bytes(), map: None };
    let mut stages = [SHC_STAGE_VERTEX, SHC_STAGE_FRAGMENT].map(|stage| {
        store::with_scratch(|scratch| {
            let (sh, _) = compile_program_stage(stage, src, 1, scratch, store::keep())
                .unwrap_or_else(|e| panic!("{NAME}: the shader NIR path refuses stage {stage}: {e:?}"));
            let rec = MaliShader::of(&sh).expect("a Mali record");
            assert_eq!(!rec.ubo.is_empty(), stage == SHC_STAGE_FRAGMENT, "{NAME}: stage {stage}'s kept block");
            mali_ref::stage_of(&sh)
        })
    });
    let p = Pair { vs: stages[0].take().expect("the vertex stage"), fs: stages[1].take().expect("the fragment stage") };
    let d = mali_ref::differences(&r, &p);
    assert!(d.is_empty(), "{NAME}: {}", d.join("\n"));
}
