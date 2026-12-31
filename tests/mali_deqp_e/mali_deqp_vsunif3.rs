// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsunif3_*` reference (Mesa
//! 26.2.1 drm-shim, plan #402 item `ref-vsunif3`,
//! `docs/notes/mali-deqp-vsunif3.md`) against the Mali online compiler: the
//! vertex-shader uniform-type shapes that no `deqp_vsunif_*`, `deqp_vsunif2_*`,
//! `deqp_unitype_*`, `deqp_unif2_*` or other `deqp_*` reference holds.
//!
//! HOST-ONLY at `14e7a7421` (`tools/mali/deqp-host-measure.sh`, the 463 cases
//! of `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055/refusals.tsv` whose
//! first refusal is the vertex "a uniform other than a float, vec2, vec3,
//! vec4 or mat4"): 2 still stop at a vertex uniform refusal, the rest moved
//! on (lower-vsunif and the earlier lowerings) or compile. One shape is
//! uncovered:
//!
//! | shape | reference | cases | refusal at the tip | covered by |
//! |---|---|---:|---|---|
//! | `struct_arr_dynidx`: `uniform S s[2]`, `S` holding a `T b[3]` of `mediump float` and `vec2 b[2]`, read at `uniform int` indices | `struct_arr_dynidx` | 1 NotSupported (`shaders.struct.uniform.nested_struct_array_dynamic_index_vertex`) | `UniformPrecision` | none: `deqp_unif2_arr_struct_array` reads the same struct at constant indices (the other case, `nested_struct_array_vertex`), `deqp_t3gap_vsunif_nested_struct_array_dynidx` is a local struct |
//!
//! Plan #402's `lower-vsuniarr` lifts the `UniformPrecision` refusal (a
//! struct member is fp32 in the block whatever its precision, an array on
//! its path or not: mod.rs, nir.rs `vs_is_member32`): `struct_arr_dynidx`
//! now compiles but differs ([`DIFFERS`]; the first difference is in its
//! test's comment), as `deqp_vsunif_struct_dynidx` does: Mesa addresses the
//! struct array with `LD_PKA` where ours is a select tree. That is the old
//! walks'; the shader NIR path is byte-equal ([`SNIR_LOWERED`]).
//! `contract` checks every `deqp_vsunif3_*` reference on disk (`mali_ref::assert_contract`):
//! each of [`MATCHED`] stays byte-equal, each of [`DIFFERS`] keeps compiling,
//! and every other one compiles or is refused as a gap, never a back-end
//! defect or a panic.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_vsunif3::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references the old walks make byte-equal. None yet.
const MATCHED: &[&str] = &[];

/// The references that the old walks compile with other words than Mesa's.
const DIFFERS: &[&str] = &["struct_arr_dynidx"];

/// The references the shader NIR path (`cfg(mali_snir)`, the default build)
/// compiles byte-equal to Mesa's and the old walks do not: their tests run
/// there and are ignored on the old walks, whose outcome the other lists and
/// the test comments describe.
const SNIR_LOWERED: &[&str] = &["struct_arr_dynidx"];

/// The outcome of a reference whose draw set its struct members
/// (`--uniform-values`, not in `mali_ref::STRUCT_VALUES`): its FAU words are
/// compared with the members' values.
fn outcome(name: &str) -> mali_ref::Outcome {
    let r = mali_ref::Reference::load(name);
    mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members_but_cap(&r, &pair, true))
}

/// The contract of every `deqp_vsunif3_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let snir: &[&str] = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    mali_ref::assert_contract_with("deqp_vsunif3_", &[MATCHED, snir].concat(), DIFFERS, outcome);
}

/// On the old walks: compiles, `vs.position` differs in its FAU words alone.
/// The first
/// differing instruction of `vs.varying` is `[0]`: ours `IADD_IMM.i32` of
/// an index and an `ICMP_OR.u32.eq` / `CSEL.u32.eq` select tree over the
/// struct array's words, Mesa's `IMUL.i32` / `LSHIFT_OR.i32` / `IADD`
/// addressing and `LD_PKA.i32`. The varying is 122 words ours, 100 Mesa's.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: compiles but differs: vs.varying instruction 0 (a select tree against Mesa's IMUL / LSHIFT_OR addressing and LD_PKA)"
)]
fn struct_arr_dynidx() {
    let name = "deqp_vsunif3_struct_arr_dynidx";
    let d = outcome(name).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}
