// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mediump fragment int select of computed arms (plan #494 item
//! fix-fs-probe-bcsel): dEQP-GLES2's fragment dynamic-loop probe
//! (`s_fragmentDynamicLoopsSupported` of VK-GL-CTS's gluContextInfo.cpp,
//! `int numIters = a < b ? int(3.0*b) : int(v_color.x);`), against the Mesa
//! 26.2.1 drm-shim reference `tools/mali/testdata/deqp_probe_bcsel`. When a
//! dynamic-loop case's own program fails, `ShaderLoopCase::init` asks this
//! probe and reports NotSupported ('Loop type is not supported') if it
//! fails too. The select was refused as Arithmetic at the Bcsel arm of
//! nir_fs/instr_int.rs; it is now Mesa's: both arms `F16_TO_S32.rtz` /
//! `F32_TO_S32.rtz` at 32 bits, the fp16 compare's mask widened
//! (`FCMP_OR.v2f16.lt.m1`, `S16_TO_S32`) and one `CSEL.u32.eq` (the
//! `select_iteration_count` loops' twin of it is in tests/mali_deqp_loops2.rs).
//!
//! The rest of the fragment program is not Mesa's words yet: Mesa carries
//! `gl_FragColor`'s shadow, a highp output temporary, across the kept loop
//! as four fp32 phis, narrowed to fp16 and widened back in every pass
//! (`FADD.f32 .h0`, `MKVEC.v2i16`, `FADD_IMM.v2f16`, `F16_TO_F32`); ours
//! carries it as two fp16 pairs (the same values). [`PROBE_FRAGMENT`] pins
//! that difference, so the change that carries an output's shadow as Mesa
//! does moves this test to a byte compare (with the loop cap's `CapEdit`s).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_probe_bcsel
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The one difference from Mesa's words: the fragment program's length,
/// ours and Mesa's (the fp16-carried output shadow and the loop cap).
const PROBE_FRAGMENT: &str = "fs.fragment: 28 words ours, 39 reference";

/// The mnemonic of each word of `code`.
fn ops(code: &[u64]) -> Vec<String> {
    code.iter()
        .map(|&w| {
            let mut s = String::new();
            yakogl::shaderc::online::mali::isa::describe_word(w, &mut s).expect("a word");
            s.split(' ').next().unwrap_or_default().to_string()
        })
        .collect()
}

/// The words of `fs.fragment` in a reference's JSON.
fn fragment_words(json: &str) -> Vec<u64> {
    let at = json.find("\"fs.fragment\"").expect("fs.fragment");
    let start = at + json[at..].find("\"words\": [").expect("words") + "\"words\": [".len();
    let end = start + json[start..].find(']').expect("the words' end");
    json[start..end].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect()
}

/// The probe compiles and links, its vertex program and facts are Mesa's,
/// and its select is Mesa's three words in Mesa's order.
#[test]
fn probe_select_is_mesa() {
    let r = mali_ref::Reference::load("deqp_probe_bcsel");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("deqp_probe_bcsel: refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(
        d.len() == 1 && d[0].starts_with(PROBE_FRAGMENT),
        "expected only `{PROBE_FRAGMENT}`, got:\n{}",
        d.join("\n")
    );
    let select = ["FCMP_OR.v2f16.lt.m1", "S16_TO_S32", "CSEL.u32.eq"];
    let has = |code: &[u64]| ops(code).windows(3).any(|w| w == select);
    assert!(has(&fragment_words(&r.json)), "Mesa's select");
    assert!(has(&pair.fs.code), "ours:\n{}", ops(&pair.fs.code).join("\n"));
    for conv in ["F16_TO_S32.rtz", "F32_TO_S32.rtz"] {
        assert!(ops(&pair.fs.code).iter().any(|o| o == conv), "the arm {conv}");
    }
}
