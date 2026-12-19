// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 14 vertex nested loops of the OK3572-C S3b slice that compile at the
//! tip with more `vs.varying` words than Mesa 26.2.1 (plan #494 item
//! `fix-vsloop-bytes`, tipmeasure-s3b's D-S3B-VSLOOP):
//! `loops.do_while_{uniform,dynamic}_iterations.{nested,nested_sequence,
//! nested_tricky_dataflow_1}_vertex` and
//! `loops.{for,while}_{uniform,dynamic}_iterations.nested_tricky_dataflow_{1,2}_vertex`.
//!
//! The extra words are the kept-loop cap's and nothing else: 3 words per
//! kept loop (the pre-header's `IADD_IMM.i32.reconverge rc, 0x0, #0x1000`,
//! the test's `IADD_IMM.i32 rc, rc^, #0xFFFFFFFF` and `ICMP_OR.s32.lt.m1
//! rs, rc, 0x0, 0x0`), 6 for a nest of two loops and 9 for
//! `nested_sequence`'s three. The cap is the DELIBERATE deviation of every
//! kept loop (docs/notes/mali-loop-board-failures.md: without it a loop
//! past its bound hangs the GPU), so it stays; with its words taken out
//! the program is Mesa's word for word.
//!
//! The references `tools/mali/testdata/deqp_s3b_vsloop_*` were made for
//! this item by `tools/mali/deqp_ref.sh --instrument shim` from the dEQP
//! programs (deqp-es2-programs da11eb6b). Each is, but for its trace name,
//! the reference that an earlier item compares word for word through
//! `CapEdit` ([`PINNED`] names the test): [`fresh_are_pinned`]
//! holds that, so a Mesa or source change that moves one shows here.
//! [`only_the_cap_differs`] compiles each pair and checks that the
//! vertex position program, the fragment program and their facts are
//! Mesa's, and that the varying program is Mesa's length plus the cap's 3
//! words per loop, each of them a cap word Mesa's program does not have.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_s3b_vsloop
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// (this item's reference, the committed reference with the same sources
/// and Mesa words, the test that compares that one with `CapEdit`, the
/// kept loops of Mesa's program).
const PINNED: &[(&str, &str, &str, usize)] = &[
    ("deqp_s3b_vsloop_do_uni_nested", "deqp_loops2_vs_do_uni_nested", "mali_vsloop_dwnest", 2),
    ("deqp_s3b_vsloop_do_dyn_nested", "deqp_loops2_vs_do_dyn_nested", "mali_vsloop_dwnest", 2),
    ("deqp_s3b_vsloop_do_uni_nested_sequence", "deqp_vsloop_do_uni_nested_sequence", "mali_vsloop_dwnest", 3),
    ("deqp_s3b_vsloop_do_dyn_nested_sequence", "deqp_loops2_vs_do_dyn_nested_sequence", "mali_vsloop_dwnest", 3),
    ("deqp_s3b_vsloop_do_uni_tricky1", "deqp_loops2_vs_do_uni_nested_tricky_dataflow_1", "mali_vsloop_dwnest", 2),
    ("deqp_s3b_vsloop_do_dyn_tricky1", "deqp_vsloop2_do_dyn_nested_tricky_dataflow_1", "mali_vsloop_dwnest", 2),
    ("deqp_s3b_vsloop_for_uni_tricky1", "deqp_loops2_vs_for_uni_nested_tricky_dataflow_1", "mali_vsloop_tricky", 2),
    ("deqp_s3b_vsloop_for_uni_tricky2", "deqp_loops2_vs_for_uni_nested_tricky_dataflow_2", "mali_vsloop_tricky", 2),
    ("deqp_s3b_vsloop_for_dyn_tricky1", "deqp_vsloop_for_dyn_nested_tricky_dataflow_1", "mali_vsloop_tricky", 2),
    ("deqp_s3b_vsloop_for_dyn_tricky2", "deqp_loops2_vs_for_dyn_nested_tricky_dataflow_2", "mali_vsloop_tricky", 2),
    ("deqp_s3b_vsloop_wh_uni_tricky1", "deqp_vsloop_wh_uni_nested_tricky_dataflow_1", "mali_vsloop_tricky", 2),
    ("deqp_s3b_vsloop_wh_uni_tricky2", "deqp_loopvs_wh_uni_nested_tricky_dataflow_2", "mali_vsloop_tricky", 2),
    ("deqp_s3b_vsloop_wh_dyn_tricky1", "deqp_loops2_vs_wh_dyn_nested_tricky_dataflow_1", "mali_vsloop_tricky", 2),
    ("deqp_s3b_vsloop_wh_dyn_tricky2", "deqp_vsloop2_wh_dyn_nested_tricky_dataflow_2", "mali_vsloop_tricky", 2),
];

/// The words of the cap, whatever their registers.
fn cap_word(w: u64) -> bool {
    let start = w & 0xffff_00ff_ffff_ffff == 0x5110_0000_0010_00c0;
    let step = w & 0xffff_00ff_ffff_ff00 == 0x0110_00ff_ffff_ff00;
    let stop = w & 0xffff_00ff_ffff_ff00 == 0x00f8_0004_80c0_c000;
    start || step || stop
}

/// The words of `json`'s `region`.
fn region_words(json: &str, region: &str) -> Vec<u64> {
    let at = json.find(&format!("\"{region}\"")).unwrap_or_else(|| panic!("a {region} region"));
    let open = at + json[at..].find("\"words\": [").expect("its words") + "\"words\": [".len();
    let close = open + json[open..].find(']').expect("the end of its words");
    json[open..close].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect()
}

/// `json` without its `"trace"` line, the one line a reference's name is in.
fn untraced(json: &str) -> String {
    json.lines().filter(|l| !l.trim_start().starts_with("\"trace\":")).collect::<Vec<_>>().join("\n")
}

/// Each reference of this item has the sources and the Mesa words of the
/// committed reference whose `CapEdit` compare pins it word for word.
#[test]
fn fresh_are_pinned() {
    for &(fresh, pinned, test, _) in PINNED {
        let f = mali_ref::Reference::load(fresh);
        let p = mali_ref::Reference::load(pinned);
        assert_eq!(f.vs, p.vs, "{fresh}: its vertex shader is not {pinned}'s");
        assert_eq!(f.fs, p.fs, "{fresh}: its fragment shader is not {pinned}'s");
        assert_eq!(untraced(&f.json), untraced(&p.json), "{fresh}: Mesa's program is not {pinned}'s (tests/{test}.rs)");
    }
}

/// Each pair compiles; everything but the varying program's words and
/// facts is Mesa's, and those words are Mesa's with 3 cap words per loop.
#[test]
fn only_the_cap_differs() {
    for &(name, _, test, loops) in PINNED {
        let r = mali_ref::Reference::load(name);
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
        let d: Vec<String> = mali_ref::differences(&r, &pair)
            .into_iter()
            .filter(|d| !d.starts_with("vs.varying") && !d.starts_with("secondary_offset"))
            .collect();
        assert!(d.is_empty(), "{name}: differs from Mesa outside the varying program:\n{}", d.join("\n"));

        let mesa = region_words(&r.json, "vs.varying");
        let (off, ..) = pair.vs.secondary.unwrap_or_else(|| panic!("{name}: no varying program"));
        let mut ours = pair.vs.code[off as usize / 8..].to_vec();
        while ours.last() == Some(&0) {
            ours.pop();
        }
        assert_eq!(
            ours.len(),
            mesa.len() + 3 * loops,
            "{name}: the varying program is not Mesa's {} words + 3 per loop",
            mesa.len()
        );
        let caps = |w: &[u64]| w.iter().filter(|&&w| cap_word(w)).count();
        assert_eq!(caps(&mesa), 0, "{name}: Mesa's program has a word of the cap's form");
        assert_eq!(caps(&ours), 3 * loops, "{name}: not 3 cap words per loop (word for word: tests/{test}.rs)");
    }
}
