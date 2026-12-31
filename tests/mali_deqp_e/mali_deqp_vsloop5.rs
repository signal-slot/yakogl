// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex-shader loops of the refusal "Valhall: a loop in a vertex
//! shader is not lowered yet" (`MaliError::LoopVertex`) left in the T6
//! baseline slice `tools/cts/log/2026-12-18-t6-gles2-78864907-base/`
//! (19 cases), rebuilt on the host from the dEQP-GLES2 program store
//! (`tools/cts/deqp-es2-programs.sh`, VK-GL-CTS 93bca01) and measured on
//! the product's route (`tests/mali_ref/mod.rs` `measure_list`, as
//! `tools/mali/route.sh` runs it). Plan #543 item `loopvertex`.
//!
//! Every program but the two `struct.local.dynamic_loop_*` ones is
//! byte-for-byte the sources of a reference already in
//! `tools/mali/testdata/` (Mesa 26.2.1 drm-shim, `tools/mali/deqp_ref.sh
//! --instrument shim`; drawn again here, the same regions), so this test
//! names those references.
//!
//! Lowered here ([`LOWERED`]), both `return.*` loops whose `return` is an
//! `if` of a constant condition. The front end inlines the function with a
//! result slot and a flag stored before the `break` that stands for the
//! `return` (`Lower::inline_with_slot`):
//!
//! - `return_in_dynamic_loop_never`: the `if (false)` side is dropped, and
//!   its stores no longer count as carried (nir/kept.rs `vs_visit_live`):
//!   Mesa's kept loop of `coords` and the counter, with the cap's 3 words
//!   (`CapEdit` unit test
//!   `deqp_loops2_vs_ret_dynamic_loop_never_is_mesa_26_2_1_with_the_loop_cap`
//!   in src/shaderc/online/mali/tests.rs);
//! - `return_in_dynamic_loop_always`: the `if (true)` side ending in the
//!   `break` is the pass's unconditional `break`, one guarded pass
//!   (nir/step_loops.rs `vs_folded_break`). The flattened `if` leaves the
//!   result slot undefined on its other side, and that undef source drops
//!   as `nir_opt_remove_phis` drops it (nir/ifs.rs `vs_join`). Byte-equal:
//!   Mesa removes this loop too.
//!
//! The shader NIR path (`cfg(mali_snir)`, the default build) compiles the
//! other nine references to Mesa's words but for the kept loops' pass
//! counter. [`compares`] holds those no other test compares; the others are
//! compared in `mali_deqp_loops2` (`do_dyn_mixed_break_continue`),
//! `mali_deqp_loops3` (the two `fn_*`), `mali_deqp_vsloop`
//! (`do_uni_mixed_break_continue`) and `mali_deqp_vsloop2`
//! (`struct_dyn_nested_array`).
//!
//! The old walks compile the three `conditional_break` and
//! `mixed_break_continue` `loops2` references and
//! `deqp_vsloop_do_uni_mixed_break_continue` with other words than Mesa's,
//! and still refuse these ([`STILL_REFUSED`], printed when one moves):
//!
//! | reference | cases | where it stops |
//! |---|---|---|
//! | `deqp_loops2_vs_ret_dyn` | `return.return_in_dynamic_loop_dynamic` | kept loop: an exit `if` that stores the result slot and flag before its `break` (Mesa merges both exits into one terminator) |
//! | `deqp_loops2_vs_ret_static_dyn` | `return.return_in_static_loop_dynamic` | unrolled pass: an exit test that does not fold |
//! | `deqp_loops3_vs_fn_after_seq` | `functions.control_flow.return_after_loop_sequence` | a second loop on the first loop's counter (Mesa keeps it) |
//! | `deqp_loops3_vs_fn_mixed` | `functions.control_flow.mixed_return_break_continue` | a jump three `if`s deep (Mesa keeps it) |
//! | `deqp_vsloop2_struct_dyn_nested_array` | `struct.uniform.dynamic_loop_nested_struct_array` and the two `struct.local.dynamic_loop_*` (no reference) | Mesa limits the trip count by the arrays' size and unrolls |
//!
//! The six `loops.{while,do_while}_*_iterations.nested{,_sequence,_tricky_dataflow_2}`
//! cases compile at the tip and differ from Mesa by the kept loops' caps
//! (their references' own tests).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_vsloop5::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The gap these programs were refused at.
#[cfg(not(mali_snir))]
const VS_LOOP: &str = "a loop in a vertex shader";

/// The references lowered here: the name, and `None` when byte-equal or
/// the words of `vs.varying`, ours and Mesa's, when the one difference is
/// the kept loop's cap (compared word by word by its `CapEdit` unit test).
const LOWERED: &[(&str, Option<(usize, usize)>)] =
    &[("deqp_vsloop_ret_dynamic_loop_always", None), ("deqp_loops2_vs_ret_dynamic_loop_never", Some((27, 24)))];

/// The references of the baseline's LoopVertex cases that the old walks still
/// refuse.
#[cfg(not(mali_snir))]
const STILL_REFUSED: &[&str] = &[
    "deqp_loops2_vs_ret_dyn",
    "deqp_loops2_vs_ret_static_dyn",
    "deqp_loops3_vs_fn_after_seq",
    "deqp_loops3_vs_fn_mixed",
    "deqp_vsloop2_struct_dyn_nested_array",
];

#[test]
fn lowered() {
    let mut moved = Vec::new();
    for &(name, cap) in LOWERED {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(p) => {
                let d = mali_ref::differences(&r, &p);
                match cap {
                    None if !d.is_empty() => moved.push(format!("{name}: differs:\n{}", d.join("\n"))),
                    None => {}
                    Some((ours, mesa)) => {
                        let want = format!("vs.varying: {ours} words ours, {mesa} reference");
                        if d.len() != 1 || !d[0].starts_with(&want) {
                            moved.push(format!("{name}: expected only `{want}`, got:\n{}", d.join("\n")));
                        }
                    }
                }
            }
            Err(e) => moved.push(format!("{name}: refused with: {e}")),
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// Each still refused as a gap, or compiling (printed: the change that
/// lowers one moves it to [`LOWERED`]); never a defect or a panic.
#[cfg(not(mali_snir))]
#[test]
fn still_refused() {
    let broken: Vec<String> = STILL_REFUSED.iter().filter_map(|n| mali_ref::refusal_change(n, VS_LOOP)).collect();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// The references the shader NIR path compiles that no other test compares
/// with Mesa's words, a kept loop's pass counter left out
/// (`mali_ref::assert_matches`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: other words than Mesa's, or refused and pinned by still_refused")]
fn compares() {
    for name in [
        "deqp_loops2_vs_do_uni_conditional_break",
        "deqp_loops2_vs_do_dyn_conditional_break",
        "deqp_loops2_vs_ret_dyn",
        "deqp_loops2_vs_ret_static_dyn",
    ] {
        mali_ref::assert_matches(name);
    }
}
