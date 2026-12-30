// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES2 cases the NanoPC-T6 refused with `Defect(IrIndex)`
//! ("an invariant of the pipeline did not hold (IrIndex)"), compiled again
//! through the product's route (plan #543, item irindex; issue #11251).
//!
//! `tests/fixtures/mali_irindex_programs.tsv` holds every case whose first
//! refusal in the T6 slices' `refusals.tsv` is that text
//! (`tools/cts/log/2026-11-24-t6-gles2-S2-8ff01055` and
//! `2026-11-26-t6-gles2-R406-c8fbf34e`), each with its program verbatim from
//! the `DEQP_ES2_PROGRAMS` harvest (VK-GL-CTS 93bca01). The later T6 slices
//! (`1258e7c7`, `e0a6a1c4`) record no such case in `refusals.tsv`; the one
//! IrIndex line of `2026-12-11-t6-gles2-R326-1258e7c7` (chunk `T6S1R10`,
//! `state_query.shader.program_active_uniform_types`, a 94-byte fragment
//! shader: `uniform highp float uniformValue;` splat to `gl_FragColor`)
//! logs no source in dEQP; its shaders are pinned by
//! `tests/mali_deqp_d/mali_deqp_stateq_uniform_types.rs` and
//! `deqp_defects_widelane_uniftype_float` (`tests/mali_deqp_b/mali_deqp_defects.rs`).
//!
//! The defect's causes were fixed by earlier commits, each with its own
//! references and tests; the causes and their cases are those of
//! docs/notes/mali-deqp-irindex.md, `mali-deqp-irindex23.md`,
//! `mali-deqp-irindex4.md` and `mali-irdef.md` (sections 3 and 5a):
//!
//! | cause | fix |
//! |---|---|
//! | the unread lane of a highp pair (`pair_hi_unread`, `pair_lo_unread`: `swizzles.vector_swizzles`, `conversions.vector_*`) | `65a9ba11` |
//! | the two-lane `B2f.16`, a one-lane fp16 value at its first reader (`b2f16_pair`, `val16_abs_fold`) | `85ef7ea6` |
//! | R1 an unread lane paired in the mediump lane tree, R2 a compact `mat3` load sunk past its conversion, R3 the colour lanes not refreshed after `vectorize16` | plan #402's fix-irindex |
//! | R4 an int uniform's float read by a lone product (refused by name there, compiled since) | `23c7bfba` |
//! | a colour store of a `WideLane` leaf without its `F2f16` (`program_active_uniform_types`) | `e35b0bab` |
//!
//! At `b3d5a3c0` no program of the harvest (10,599) is refused with
//! `Defect(IrIndex)` on the host (`tools/mali/route.sh measure` over its
//! `programs/`), and every program of this fixture compiles. The test holds
//! the contract: each compiles or is refused as a gap (`mali_ref::is_gap`),
//! never a back-end defect or a panic. Which of them compile is printed,
//! not pinned.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_irindex -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

static PROGRAMS: &str = include_str!("fixtures/mali_irindex_programs.tsv");

/// A source column of the fixture: `\\`, `\t` and `\n` unescaped.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            other => panic!("mali_irindex_programs.tsv: a bad escape \\{other:?}"),
        }
    }
    out
}

/// The fixture's rows: (case, vertex source, fragment source).
fn programs() -> Vec<(&'static str, String, String)> {
    PROGRAMS
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 3, "mali_irindex_programs.tsv: not a row: {l}");
            (f[0], unescape(f[1]), unescape(f[2]))
        })
        .collect()
}

#[test]
fn the_fixture_reads() {
    let rows = programs();
    assert!(!rows.is_empty(), "mali_irindex_programs.tsv has no row");
    for (case, vs, fs) in &rows {
        assert!(case.starts_with("dEQP-GLES2."), "not a dEQP-GLES2 case: {case}");
        assert!(vs.contains("main") && fs.contains("main"), "{case}: a source without main");
    }
}

/// Every case the T6 refused with `Defect(IrIndex)` compiles or is refused
/// as a gap: never a back-end defect, never a panic.
#[test]
fn no_irindex_case_meets_a_defect() {
    /* dEQP's generated shaders recurse past a test thread's 2 MiB in a
     * debug build (tests/mali_ref measure_list) */
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(|| {
            let mut bad = Vec::new();
            let mut compiled = 0usize;
            let rows = programs();
            for (case, vs, fs) in &rows {
                let r = std::panic::catch_unwind(|| mali_ref::compile_pair(vs, fs).map(|_| ()));
                match r {
                    Ok(Ok(())) => compiled += 1,
                    Ok(Err(e)) if mali_ref::is_gap(&e) => println!("{case}: refused as a gap: {e}"),
                    Ok(Err(e)) => bad.push(format!("{case}: refused with no gap's message: {e}")),
                    Err(_) => bad.push(format!("{case}: the compiler panicked")),
                }
            }
            println!("{compiled} of {} compile", rows.len());
            assert!(bad.is_empty(), "{}", bad.join("\n"));
        })
        .expect("the test's thread")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}
