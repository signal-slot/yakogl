// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_irindex_*` (plan #387, item
//! irindex-ref, `docs/notes/mali-deqp-irindex.md`): one reference per shape
//! of the dEQP-GLES2 fragment shaders whose first refusal is the back end's
//! `Defect(IrIndex)` (187 cases at `3497799a`, HOST-ONLY count). Each pair is
//! a representative case's, verbatim from the host measure's `.qpa`;
//! `tests/mali_ref` does the compare. The references were drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (the command is in the note).
//!
//! `pair_hi_unread` and `pair_lo_unread` (124 of the 187 cases) are
//! byte-equal ([`LOWERED`]): `convert_inputs16` converts the varying lanes a
//! live node reads, not those of a dead `bvec2(v)` lane. None meets the
//! defect now (plan #402 item fix-irindex): `load_mat3` compiles with other
//! words than Mesa's ([`DIFFERS`]) and the rest are refused by name, so
//! their byte-compares are `#[ignore]`d with the cause, and
//! `refusals_pinned` (not ignored) asserts each refusal exactly
//! ([`REFUSED`]) and that each of [`DIFFERS`] compiles and differs. A
//! lowering moves a shape to [`LOWERED`] in the same commit and drops the
//! `#[ignore]`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_irindex
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references the fix made byte-equal, without the `deqp_irindex_`
/// prefix: each has a byte-compare test below that is not ignored.
/// `load_vec3_cmp` since plan #402's lower-mixprec3: the compare of the
/// highp varying's lanes kept fp32 (nir_fs.rs `walk_nodes`).
const LOWERED: &[&str] = &["b2f16_pair", "load_vec3_cmp", "pair_hi_unread", "pair_lo_unread", "val16_abs_fold"];

/// The references that compile with other words than Mesa's.
/// `load_mat3` since plan #402's fix-irindex: the second compacted load of
/// the `mat3` varying stands before the two-lane conversion that reads it
/// (nir_fs.rs `move_loads`); Mesa converts each load's lanes apart
/// (`V2F32_TO_V2F16 r1, r2^, r3^`, ours `FADD.f32 r1.h0, r2^, 0x0.neg`
/// first: 34 `fs.fragment` words, Mesa's 30).
const DIFFERS: &[&str] = &["load_mat3"];

/// `mat4_pair_unread` past its defect (a lane no root reads has no slot:
/// `nir_fs.rs` `split_lanes`, and `vectorise`'s `Leaf::Splat` of the live
/// lane): the column sums' operand forms, which no reference draws.
const FS_OPERAND: &str = "Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet";

/// `mat3_uniform_conv` past its defect (a matrix local is not grafted,
/// `nir_fs.rs` `grafted_locals`): the sum of products that share the
/// varying's lane, which Mesa factors (`Fs::shared_factor`).
const ALGEBRAIC: &str = "Valhall: a shape Mesa's algebraic rules rewrite without a reference (max(x, 0.0), clamp(x, -1.0, 1.0), a negated float(bool) in a product) is not lowered yet";

/// `sqrt_op_value` past its defect (the two lanes alone as an operand,
/// `nir_fs.rs` `op`'s `Leaf::Pack`): its highp locals in a mediump shader.
const MIXED: &str =
    "Valhall: a fragment shader that mixes highp and mediump or lowp float values (Mesa's fp32 and fp16) is not lowered yet";

/// Every ignored reference with its whole `MaliError` message: all nine
/// references met `Defect(IrIndex)` at `3497799a` (the note's section 2 names the
/// site of each); none does now.
const REFUSED: &[(&str, &str)] =
    &[("mat3_uniform_conv", ALGEBRAIC), ("mat4_pair_unread", FS_OPERAND), ("sqrt_op_value", MIXED)];

/// `vec2(bvec2(v))`: the two-lane `B2f.16` is one `MUX.v2i16` of the mask
/// (`emit.rs`), folded into its compare (`FCMP_OR.v2f16.ne.f1`).
#[test]
fn b2f16_pair() {
    mali_ref::assert_matches("deqp_irindex_b2f16_pair");
}

#[test]
#[ignore = "differs: the mat3 varying's loads stand before their reader now (nir_fs.rs move_loads), Mesa converts each load's lanes apart; pinned by refusals_pinned"]
fn load_mat3() {
    mali_ref::assert_matches("deqp_irindex_load_mat3");
}

#[test]
fn load_vec3_cmp() {
    mali_ref::assert_matches("deqp_irindex_load_vec3_cmp");
}

#[test]
#[ignore = "refused: a shape Mesa's algebraic rules rewrite (the sum of the uniform columns' products by one varying lane, which Mesa factors)"]
fn mat3_uniform_conv() {
    mali_ref::assert_matches("deqp_irindex_mat3_uniform_conv");
}

#[test]
#[ignore = "refused: a fragment shader operand of a form or in a place no reference draws (the mediump mat4 column sums, past the half-read pair); pinned by refusals_pinned"]
fn mat4_pair_unread() {
    mali_ref::assert_matches("deqp_irindex_mat4_pair_unread");
}

/// `bvec2(v).x`: the conversion is of the lanes a live node reads
/// (`convert_inputs16`), `v.x` alone (`FADD.f32 r0.h0, r0^, 0x0.neg`).
#[test]
fn pair_hi_unread() {
    mali_ref::assert_matches("deqp_irindex_pair_hi_unread");
}

/// `bvec2(v).yyyy`: `v.y` alone, as `pair_hi_unread`.
#[test]
fn pair_lo_unread() {
    mali_ref::assert_matches("deqp_irindex_pair_lo_unread");
}

#[test]
#[ignore = "refused: a fragment shader that mixes highp and mediump or lowp float values (its highp sqrt of a swizzled highp varying; the operand defect of nir_fs.rs `operand` is gone)"]
fn sqrt_op_value() {
    mali_ref::assert_matches("deqp_irindex_sqrt_op_value");
}

/// `abs(a - b) <= eps * abs(b) + eps` of `a` 0.0: the one fp16 `abs(b)`
/// stands at its first reader's place, the sum's (`nir_fs.rs` `walk`).
#[test]
fn val16_abs_fold() {
    mali_ref::assert_matches("deqp_irindex_val16_abs_fold");
}

/// Each refused reference is refused with exactly its text in [`REFUSED`]
/// (the whole `MaliError` message, not a substring), each of [`DIFFERS`]
/// compiles and differs, and the three lists cover every `deqp_irindex_*`
/// reference on disk. A lowering flips this test: a shape that compiles
/// must move to [`LOWERED`] or [`DIFFERS`].
#[test]
fn refusals_pinned() {
    let mut on_disk: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_irindex_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_irindex_* reference has no test here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_irindex_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(_) => changed.push(format!("{name}: now compiles; move it to LOWERED or DIFFERS")),
            Err(e) => {
                if e != *refused {
                    changed.push(format!("{name}: the refusal changed to {e:?}"));
                }
            }
        }
    }
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_irindex_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                if mali_ref::differences(&r, &pair).is_empty() {
                    changed.push(format!("{name}: now byte-equal; move it to LOWERED"));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
