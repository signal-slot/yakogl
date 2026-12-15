// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the `tools/mali/testdata/deqp_vsloopvary_*` references
//! (Mesa 26.2.1 drm-shim, `tools/mali/deqp_ref.sh --instrument shim`; plan
//! #494 item `fix-vs-loop-varying`) against the Mali online compiler: a
//! struct local assigned in a run-time vertex loop and stored to a varying,
//! `v_color = vec4(s.a, s.b.xy, s.c)`.
//!
//! | reference | dEQP case (`dEQP-GLES2.functional.shaders.struct.local.`) |
//! |---|---|
//! | `dyn` | `dynamic_loop_assignment_vertex` |
//! | `nested_dyn` | `nested_dynamic_loop_assignment_vertex` |
//!
//! Three lanes of the varying are loop phis of attribute lanes; the fourth
//! is the int member, a loop phi of int uniforms alone, converted to float.
//! It was refused as `VaryingNotFromAttribute`. To Mesa's link it is
//! convergent (`nir_vertex_divergence_analysis`: a header phi with no
//! divergent source in a loop with no divergent break), and
//! `fs_assign_slot_groups` gives it the free word of the interpolated vec4:
//! the vertex shader stores the `S32_TO_F32` as it is, and the fragment
//! shader loads one smooth `.v4` (nir/walk.rs `loop_convergent`).
//!
//! `vs.position` and `fs.fragment` are Mesa's words. `vs.varying` is Mesa's
//! words with the kept-loop cap's ([`Edit`]; the cap is the compiler's
//! deliberate pass counter, `docs/notes/mali-loop-board-failures.md`):
//! [`matches_mesa_with_the_loop_cap`] applies the cap's edits to the
//! reference's words and compares every word.
//!
//! The sources are verbatim from `tools/cts/deqp-es2-programs.sh`'s
//! programs of a host run (VK-GL-CTS 93bca01; each `.license` sibling names
//! its case).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsloopvary
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use yakogl::shaderc::online::mali::isa;

/// One change the kept-loop cap makes to Mesa's `vs.varying` (the unit
/// tests' `CapEdit`, src/shaderc/online/mali/tests.rs). Positions are of
/// the result, the edits applied in order.
#[derive(Clone, Copy, Debug)]
enum Edit {
    /// A word of the cap, inserted here: the counter's start, its step and
    /// its test.
    Add(usize, u64),
    /// Mesa's word here, rewritten: the pre-header word whose `.reconverge`
    /// the counter's start takes, the head test that takes the cap's test
    /// as its third source, a register the counter moved, a branch offset
    /// over the cap's words.
    Fix(usize, u64),
}
use Edit::{Add, Fix};

const DYN: &[Edit] = &[
    Fix(4, 0x0110c700000000c0),  // IADD_IMM.i32 r7, 0x0, #0x0 (Mesa: .reconverge)
    Add(5, 0x5110c800001000c0),  // IADD_IMM.i32.reconverge r8, 0x0, #0x1000
    Add(6, 0x0110c8ffffffff48),  // IADD_IMM.i32 r8, r8^, #0xFFFFFFFF
    Add(7, 0x00f8c90480c0c008),  // ICMP_OR.s32.lt.m1 r9, r8, 0x0, 0x0
    Fix(8, 0x00f8c90280498d07),  // ICMP_OR.s32.ge.m1 r9, r7, u6.w1, r9^ (Mesa: r8, r7, u6.w1, 0x0)
    Fix(9, 0x501fc02000000749),  // BRANCHZ.reconverge r9^.h0, offset:7 (Mesa: r8^.h0)
    Fix(10, 0x00f0c90080c08c07), // ICMP_OR.u32.eq.m1 r9, r7, u6.w0, 0x0 (Mesa: r8)
    Fix(11, 0x0150c4008c44c009), // CSEL.u32.eq r4, r9, 0x0, r4^, u6.w0 (Mesa: r8)
    Fix(12, 0x0150c5000245c009), // CSEL.u32.eq r5, r9, 0x0, r5^, r2 (Mesa: r8)
    Fix(13, 0x0150c6000146c009), // CSEL.u32.eq r6, r9, 0x0, r6^, r1 (Mesa: r8)
    Fix(14, 0x0150c0000340c049), // CSEL.u32.eq r0, r9^, 0x0, r0^, r3 (Mesa: r8^)
    Fix(16, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: offset:-9)
];

const NESTED_DYN: &[Edit] = &[
    Fix(3, 0x0110c600000000c0),  // IADD_IMM.i32 r6, 0x0, #0x0 (Mesa: .reconverge)
    Add(4, 0x5110c700001000c0),  // IADD_IMM.i32.reconverge r7, 0x0, #0x1000
    Add(5, 0x0110c7ffffffff47),  // IADD_IMM.i32 r7, r7^, #0xFFFFFFFF
    Add(6, 0x00f8c80480c0c007),  // ICMP_OR.s32.lt.m1 r8, r7, 0x0, 0x0
    Fix(7, 0x00f8c80280488d06),  // ICMP_OR.s32.ge.m1 r8, r6, u6.w1, r8^ (Mesa: r7, r6, u6.w1, 0x0)
    Fix(8, 0x501fc02000000648),  // BRANCHZ.reconverge r8^.h0, offset:6 (Mesa: r7^.h0)
    Fix(9, 0x00f0c80080c08c06),  // ICMP_OR.u32.eq.m1 r8, r6, u6.w0, 0x0 (Mesa: r7)
    Fix(10, 0x0150c1000241c008), // CSEL.u32.eq r1, r8, 0x0, r1^, r2 (Mesa: r7)
    Fix(11, 0x0150c4000344c008), // CSEL.u32.eq r4, r8, 0x0, r4^, r3 (Mesa: r7)
    Fix(12, 0x0150c5008b45c048), // CSEL.u32.eq r5, r8^, 0x0, r5^, u5.w1 (Mesa: r7^)
    Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: offset:-8)
];

const CASES: &[(&str, &[Edit])] = &[("dyn", DYN), ("nested_dyn", NESTED_DYN)];

fn text(w: u64) -> String {
    let mut s = String::new();
    isa::describe_word(w, &mut s).unwrap_or_else(|e| panic!("{w:016x}: {e:?}"));
    s
}

/// The words of region `name` in an expect.json.
fn words(json: &str, name: &str) -> Vec<u64> {
    let r = &json[json.find(&format!("\"{name}\"")).unwrap_or_else(|| panic!("no region {name}"))..];
    let r = &r[r.find("\"words\"").expect("the region has words")..];
    let r = &r[r.find('[').unwrap() + 1..r.find(']').unwrap()];
    r.split(',').map(|w| u64::from_str_radix(w.trim().trim_matches('"'), 16).expect("a hex word")).collect()
}

#[test]
fn references_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_vsloopvary_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = CASES.iter().map(|(n, _)| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_vsloopvary_* reference has a test");
    for name in &listed {
        for ext in ["vert.license", "frag.license"] {
            let p = dir.join(format!("deqp_vsloopvary_{name}.{ext}"));
            let t = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            assert!(t.contains("dEQP-GLES2.functional.shaders.struct.local."), "{}: names its case", p.display());
        }
    }
}

/// Each pair compiles; `vs.position`, `fs.fragment` and every fact (work
/// registers, preload, FAU, the varying program's offset) are the
/// reference's, and `vs.varying` is the reference's words with the cap's
/// edits, word for word.
#[test]
fn matches_mesa_with_the_loop_cap() {
    let mut bad = Vec::new();
    for &(name, edits) in CASES {
        let full = format!("deqp_vsloopvary_{name}");
        let r = mali_ref::Reference::load(&full);
        let p = match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(p) => p,
            Err(e) => {
                bad.push(format!("{full}: refused with: {e}"));
                continue;
            }
        };
        let mut want = words(&r.json, "vs.varying");
        for &e in edits {
            match e {
                Add(at, w) => {
                    let t = text(w);
                    let cap = (t.starts_with("IADD_IMM.i32.reconverge ") && t.ends_with(", 0x0, #0x1000"))
                        || (t.starts_with("IADD_IMM.i32 ") && t.ends_with("^, #0xFFFFFFFF"))
                        || (t.starts_with("ICMP_OR.s32.lt.m1 ") && t.ends_with(", 0x0, 0x0"));
                    assert!(cap, "{full} {e:?}: `{t}` is not a word of the loop cap");
                    want.insert(at, w);
                }
                Fix(at, w) => {
                    assert_ne!(want[at], w, "{full} {e:?}: the reference already has the word");
                    want[at] = w;
                }
            }
        }
        /* everything but the varying program's words is the reference's */
        let d = mali_ref::differences(&r, &p);
        let only = format!("vs.varying: {} words ours, ", want.len());
        if d.len() != 1 || !d[0].starts_with(&only) {
            bad.push(format!("{full}: expected only `{only}..`, got:\n{}", d.join("\n")));
            continue;
        }
        let (off, ..) = p.vs.secondary.expect("a varying program");
        let mut ours = p.vs.code[off as usize / 8..].to_vec();
        while ours.last() == Some(&0) {
            ours.pop();
        }
        if let Some(m) = mali_ref::word_diff("vs.varying (Mesa's with the loop cap)", &ours, &want) {
            bad.push(format!("{full}: {m}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
