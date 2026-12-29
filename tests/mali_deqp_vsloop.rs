// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsloop_*` reference (Mesa
//! 26.2.1 drm-shim, plan #402 item `ref-vsloop`,
//! `docs/notes/mali-deqp-vsloop.md`) against the Mali online compiler: the
//! vertex-shader loops of the refusal "Valhall: a loop in a vertex shader is
//! not lowered yet" (176 Fail + 20 NotSupported in the NanoPC-T6 slices
//! `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055/`) whose shapes no
//! earlier reference holds. The ones a lowering takes run ([`MATCHED`]);
//! the rest are `#[ignore]`d. `contract` checks every `deqp_vsloop_*`
//! reference on disk (`mali_ref::assert_contract`): [`MATCHED`] stays
//! byte-equal, and every other one compiles or is refused as a gap, never a
//! back-end defect or a panic. Plan #402's `lower-vsloop` (step 1,
//! `nir.rs` `vs_put_jloop` and `vs_dead_loop`) makes all eight byte-equal:
//! the loops are unrolled with their jumps, each jump's condition folded
//! in each pass, and the loop with no effect is removed.
//!
//! The G310 shapes at the bottom (`G310_SHAPES`) are not byte-equal yet and
//! share the one `#[ignore]`d `g310_shapes_compare`: `Tip::Refused` ones are
//! refused as a gap or compile (`g310_shapes_pinned` prints a move), and
//! `Tip::Compiled` ones compile and differ from Mesa only by the cap's words
//! (a tolerant compare in `g310_shapes_pinned`).
//!
//! Every reference is drawn once on Mesa's drm-shim (`tools/mali/deqp_ref.sh
//! --instrument shim`, `--uniform-values`). Mesa leaves no loop in any of
//! them (shaderdb "0 loops" in all three programs): the constant-bound ones
//! are unrolled and their guards fold, the `break`-last loop runs once,
//! the `continue`-only loop is deleted, the functions are inlined and fold
//! to `-in0`. The four `con_*` programs are the same words (two `yzwx`
//! rotations folded into the store order), as are the two `fn_*`.
//!
//! | shape | the dEQP case drawn | cases (8ff01055) | covers |
//! |---|---|---|---|
//! | `con_cond_break` | `loops.for_constant_iterations.conditional_break_vertex` | 24 Fail | constant bound, a guard that folds: `conditional_{body,break,continue}`, `double_continue`, `mixed_break_continue`, `unconditional_{break,continue}`, `infinite_with_conditional_break`, each `for`/`while`/`do_while` |
//! | `con_mixed` | `loops.for_constant_iterations.mixed_break_continue_vertex` | (in the 24) | the `continue` and `break` of one `if`/`else if` |
//! | `con_double_continue` | `loops.while_constant_iterations.double_continue_vertex` | (in the 24) | two `continue`s, a `while` |
//! | `con_inf_cond_break` | `loops.do_while_constant_iterations.infinite_with_conditional_break_vertex` | (in the 24) | `do {..} while (true)` left by a constant-decided `break` |
//! | `uni_inf_break_last` | `loops.do_while_uniform_iterations.infinite_with_unconditional_break_last_vertex` | 18 Fail | `infinite_with_unconditional_break_{first,last}`, every loop type and count |
//! | `uni_only_continue` | `loops.do_while_uniform_iterations.only_continue_vertex` | 9 Fail | `only_continue`, every loop type and count |
//! | `fn_after_break` | `functions.control_flow.return_after_break_vertex` | 2 Fail | a constant loop with a `break` or `continue` in a function (`return_after_{break,continue}`) |
//! | `fn_nested` | `functions.control_flow.return_in_nested_loop_vertex` | 1 Fail | `return` inside nested constant loops in a function |
//!
//! Of the other 142 cases, 139 are shapes of earlier references (`deqp_loops_vs_*`,
//! `deqp_loops2_vs_*`, `deqp_loops3_vs_*`: the kept uniform and dynamic
//! loops, the 101-pass and nested constant ones, `return.*`, `invariance.*`,
//! `vector_subscript`'s dynamic loops, three `functions.control_flow`
//! cases); `functions.control_flow.return_in_loop_if_vertex` (1 Fail) and
//! `struct.uniform.{dynamic_,}loop_nested_struct_array_vertex` (1 Fail,
//! 1 NotSupported) have no reference (the eight slots are used).
//!
//! Every source is verbatim from the `.qpa` of the HOST-ONLY measure at
//! `63c6418d` (`tools/mali/deqp-host-measure.sh --cases`, the 196 cases).
//! There, 179 cases still stop at LoopVertex, 8 dynamic nested loops at
//! UniformType, one struct case at a non-finite constant op, and 8 constant
//! nested `for`/`while` loops compile. The note has the full table.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsloop
//! ```
//!
//! With the shader NIR path in the product (feature `mali-shader-nir`, the
//! second gate row) the G310 shapes of `SNIR_EQUAL` are compiled by that
//! path to Mesa's words, the kept loops among them with the pass counter
//! of every kept loop of this back end (`snir/loop_cap.rs`, plan #185
//! loop-cap). `g310_shapes_pinned` pins them there as Mesa's but for the
//! counter (`mali_ref::differences_but_cap`).
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references the vertex walk makes byte-equal (plan #402
/// `lower-vsloop`): every one.
const MATCHED: &[&str] = &[
    "con_cond_break",
    "con_double_continue",
    "con_inf_cond_break",
    "con_mixed",
    "fn_after_break",
    "fn_nested",
    "uni_inf_break_last",
    "uni_only_continue",
];

/// The four constant-bound shapes are one program in Mesa: whatever the
/// guard, two passes rotate `res`, folded into the store order.
#[test]
fn constant_shapes_are_one_program() {
    let words = |n: &str| {
        let r = mali_ref::Reference::load(&format!("deqp_vsloop_{n}"));
        r.json.split("\"trace\"").nth(1).unwrap().split_once('\n').unwrap().1.to_string()
    };
    let first = words("con_cond_break");
    for n in ["con_mixed", "con_double_continue", "con_inf_cond_break"] {
        assert_eq!(words(n), first, "{n}: Mesa's program is con_cond_break's");
    }
    assert_eq!(words("fn_nested"), words("fn_after_break"), "fn_nested: Mesa's program is fn_after_break's");
}

#[test]
fn con_cond_break() {
    mali_ref::assert_matches("deqp_vsloop_con_cond_break");
}

#[test]
fn con_mixed() {
    mali_ref::assert_matches("deqp_vsloop_con_mixed");
}

#[test]
fn con_double_continue() {
    mali_ref::assert_matches("deqp_vsloop_con_double_continue");
}

#[test]
fn con_inf_cond_break() {
    mali_ref::assert_matches("deqp_vsloop_con_inf_cond_break");
}

#[test]
fn uni_inf_break_last() {
    mali_ref::assert_matches("deqp_vsloop_uni_inf_break_last");
}

#[test]
fn uni_only_continue() {
    mali_ref::assert_matches("deqp_vsloop_uni_only_continue");
}

#[test]
fn fn_after_break() {
    mali_ref::assert_matches("deqp_vsloop_fn_after_break");
}

#[test]
fn fn_nested() {
    mali_ref::assert_matches("deqp_vsloop_fn_nested");
}

// Plan #387 item `vsloop-refs` (docs/notes/mali-vsloop-lowering.md): the
// shapes of the G310 vertex-loop family (179 lines of "a loop in a vertex
// shader" in the Verdin iMX95 run at e63ab28e, and 8 dynamic nested loops
// behind an int-uniform refusal there) that no committed reference held
// exactly. Their sources are dEQP's generators rebuilt (each `.license`
// says how); Mesa 26.2.1 drm-shim drew them, as every reference here.

/// `MaliError::LoopVertex`, for the tables below. (Kept apart from
/// `LOOP_VERTEX` above, which plan #402 `lower-vsloop` removes with that
/// table's last pin.)
const VS_LOOP: &str = "a loop in a vertex shader";

/// A reference's outcome at the tip.
#[derive(Clone, Copy, Debug)]
enum Tip {
    /// Refused at the gap this text names when drawn: refused as a gap or
    /// compiled, a move printed ([`g310_shapes_pinned`]).
    Refused(&'static str),
    /// Compiles, and `vs.varying` is the one region that differs: `ours`
    /// words against Mesa's `mesa` when drawn (the kept loop's pass cap, a
    /// deliberate deviation compared by `CapEdit` in
    /// src/shaderc/online/mali/tests.rs, and what the note says besides);
    /// counts that moved are printed ([`g310_shapes_pinned`]).
    Compiled { ours: usize, mesa: usize },
}

/// Every new reference (without `deqp_vsloop_`), its step in the note's
/// section 4 and its outcome at the tip.
const G310_SHAPES: &[(&str, &str, Tip)] = &[
    ("do_con_conditional_body", "V1", Tip::Refused(VS_LOOP)),
    ("fn_return_in_loop_if", "V1", Tip::Refused(VS_LOOP)),
    ("for_dyn_infinite_with_unconditional_break_last", "V1", Tip::Refused(VS_LOOP)),
    ("ret_dynamic_loop_always", "V1", Tip::Refused(VS_LOOP)),
    ("for_con_101_iterations", "V2", Tip::Compiled { ours: 27, mesa: 24 }),
    ("do_dyn_basic_mediump_float", "V2", Tip::Compiled { ours: 31, mesa: 27 }),
    ("for_dyn_double_continue", "V3", Tip::Compiled { ours: 37, mesa: 34 }),
    ("do_uni_double_continue", "V3", Tip::Compiled { ours: 31, mesa: 28 }),
    ("for_uni_infinite_with_conditional_break", "V3", Tip::Compiled { ours: 28, mesa: 24 }),
    ("do_dyn_infinite_with_conditional_break", "V3", Tip::Compiled { ours: 33, mesa: 29 }),
    ("wh_dyn_mixed_break_continue", "V4", Tip::Compiled { ours: 38, mesa: 38 }),
    ("do_uni_mixed_break_continue", "V4", Tip::Refused(VS_LOOP)),
    ("do_uni_nested_sequence", "V5", Tip::Compiled { ours: 48, mesa: 39 }),
    ("wh_uni_nested_tricky_dataflow_1", "V5", Tip::Compiled { ours: 42, mesa: 36 }),
    ("for_dyn_nested_tricky_dataflow_1", "V5", Tip::Compiled { ours: 48, mesa: 42 }),
    ("do_dyn_nested_tricky_dataflow_2", "V5", Tip::Compiled { ours: 43, mesa: 37 }),
];

/// The G310 shapes (without `deqp_vsloop_`) the shader NIR path
/// (`mali-shader-nir`) compiles to Mesa's words but for the loop cap's:
/// every `Tip::Compiled` one (kept loops) and the `Tip::Refused` ones it
/// takes (all but `ret_dynamic_loop_always`).
const SNIR_EQUAL: &[&str] = &[
    "do_con_conditional_body",
    "fn_return_in_loop_if",
    "for_dyn_infinite_with_unconditional_break_last",
    "for_con_101_iterations",
    "do_dyn_basic_mediump_float",
    "for_dyn_double_continue",
    "do_uni_double_continue",
    "for_uni_infinite_with_conditional_break",
    "do_dyn_infinite_with_conditional_break",
    "wh_dyn_mixed_break_continue",
    "do_uni_mixed_break_continue",
    "do_uni_nested_sequence",
    "wh_uni_nested_tricky_dataflow_1",
    "for_dyn_nested_tricky_dataflow_1",
    "do_dyn_nested_tricky_dataflow_2",
];

/// New references whose Mesa words (all three programs) are an earlier
/// reference's: the loop type or the bound kind does not change Mesa's
/// program, so the lowering that takes the earlier one takes these.
const SAME_WORDS: &[(&str, &str)] = &[
    ("deqp_vsloop_do_con_conditional_body", "deqp_vsloop_con_cond_break"),
    ("deqp_vsloop_fn_return_in_loop_if", "deqp_vsloop_fn_after_break"),
    ("deqp_vsloop_for_dyn_infinite_with_unconditional_break_last", "deqp_vsloop_uni_inf_break_last"),
    ("deqp_vsloop_ret_dynamic_loop_always", "deqp_loops2_vs_ret_static_loop_always"),
    ("deqp_vsloop_for_uni_infinite_with_conditional_break", "deqp_loops2_vs_do_uni_infinite_with_conditional_break"),
    ("deqp_vsloop_do_dyn_infinite_with_conditional_break", "deqp_vsloop2_wh_dyn_infinite_with_conditional_break"),
];

/// Mesa's words of a reference: its expect.json after the `trace` line.
fn mesa_words(name: &str) -> String {
    let r = mali_ref::Reference::load(name);
    r.json.split("\"trace\"").nth(1).unwrap().split_once('\n').unwrap().1.to_string()
}

#[test]
fn g310_shapes_pinned() {
    let mut moved = Vec::new();
    for &(name, _, tip) in G310_SHAPES {
        let full = format!("deqp_vsloop_{name}");
        let r = mali_ref::Reference::load(&full);
        let got = mali_ref::compile_pair(&r.vs, &r.fs);
        if cfg!(mali_snir) && SNIR_EQUAL.contains(&name) {
            match got {
                Ok(p) if mali_ref::differences_but_cap(&r, &p).is_empty() => {}
                Ok(p) => moved.push(format!(
                    "{full}: expected Mesa's words but for the loop cap's, got:\n{}",
                    mali_ref::differences(&r, &p).join("\n")
                )),
                Err(e) => moved.push(format!("{full}: expected Mesa's words, refused with: {e}")),
            }
            continue;
        }
        match (tip, got) {
            /* a refused shape is a gap's: refused as one, or compiling (printed) */
            (Tip::Refused(t), Err(e)) if mali_ref::is_gap(&e) => {
                if !e.contains(t) {
                    println!("{full}: refused at another gap than {t:?}: {e}");
                }
            }
            (Tip::Refused(_), Ok(p)) => {
                println!("{full}: compiles now; differences {:?}", mali_ref::differences(&r, &p));
            }
            /* vs.varying is the one region that differs; its word count
             * is the program's total, which a pass moves (printed) */
            (Tip::Compiled { ours, mesa }, Ok(p)) => {
                let d = mali_ref::differences(&r, &p);
                let want = format!("vs.varying: {ours} words ours, {mesa} reference");
                if d.len() != 1 || !d[0].starts_with("vs.varying: ") {
                    moved.push(format!("{full}: expected only vs.varying to differ, got:\n{}", d.join("\n")));
                } else if !d[0].starts_with(&want) {
                    println!("{full}: {} (was `{want}`)", d[0].lines().next().unwrap_or(""));
                }
            }
            (tip, Err(e)) => moved.push(format!("{full}: pinned {tip:?}, refused with: {e}")),
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

#[test]
fn g310_same_words() {
    for (new, old) in SAME_WORDS {
        assert_eq!(mesa_words(new), mesa_words(old), "{new}: Mesa's program is {old}'s");
    }
}

/// The byte compare of every new reference: the step that takes one turns
/// its entry into a match (`Tip::Compiled` ones through `CapEdit`).
#[test]
#[ignore = "the vertex loop steps V1-V5 of docs/notes/mali-vsloop-lowering.md are not all lowered"]
fn g310_shapes_compare() {
    let failed: Vec<&str> = G310_SHAPES
        .iter()
        .filter(|(name, _, _)| {
            std::panic::catch_unwind(|| mali_ref::assert_matches(&format!("deqp_vsloop_{name}"))).is_err()
        })
        .map(|s| s.0)
        .collect();
    assert!(failed.is_empty(), "differ from Mesa: {failed:?}");
}

/// The contract of every `deqp_vsloop_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_vsloop_", MATCHED, &[]);
}
