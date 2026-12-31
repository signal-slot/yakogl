// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsconst_*` reference (Mesa
//! 26.2.1 on drm-shim, plan #402 item `ref-vsconst`,
//! `docs/notes/mali-deqp-vsconst.md`) against the Mali online compiler. The
//! refusal is `MaliError::ConstantFold`, "a constant operation on or to a
//! value that is not a finite normal float". It grew from 114 board Fail at
//! 37305608 to 144 Fail and 73 NotSupported at 8ff01055. The ones a
//! lowering takes run ([`MATCHED`]); the rest are `#[ignore]`d. `contract`
//! checks every `deqp_vsconst_*` reference on disk
//! (`mali_ref::assert_contract`): [`MATCHED`] stays byte-equal, [`DIFFERS`]
//! keeps compiling, and every other one compiles or is refused as a gap,
//! never a back-end defect or a panic.
//!
//! HOST-ONLY shapes at e65567ea: `deqp-host-measure.sh` over the 259 board
//! cases of the slices `2026-11-24-t6-gles2-S{1..4}-8ff01055`, 218 refused
//! with this text first, each put at one refusal site by a probe.
//!
//! | Shape | Cases | Board Fail / NS | Stage, site, op | References |
//! |---|--:|---|---|---|
//! | `dynloop`: `shaders.indexing` loop to a uniform bound (`i < ui_four`), write and read | 33 | 0 / 33 | VS, `nir.rs:2412`, `inot(0)` | `dynloop_tmp_array`, `dynloop_varying_array`, `dynloop_matrix_subscript` (here) |
//! | `mixloop`: one loop to a uniform bound, the other static | 25 | 0 / 25 | VS, `nir.rs:2412`, `inot(0)` | `mixloop_tmp_array`, `mixloop_varying_array`, `mixloop_vector_subscript` (here) |
//! | `fsdiv_highp`: `matrix.div.const_highp_matN_matN_fragment` | 3 | 3 / 0 | FS, `nir_fs.rs:6999`, `rcp(0.7)`, `rcp(1.2)`; since CONST_RCP16 the mixed precisions | `fsdiv_highp_mat2`, `fsdiv_highp_mat3` (here; byte-equal, step D) |
//! | `staticloop`: `shaders.indexing` static loops, unrolled | 68 | 54 / 14 | VS, `nir.rs:2412` `inot(0)` 52, `nir.rs:2325` `ieq` 16 | covered: `deqp_cfold2_zero_operand_icmp`, `_zero_operand_inot`, `_const_other_inot` |
//! | `random_int`: int and bool constants in `shaders.random`, `interaction.basic_shader` | 35 | 35 / 0 | VS, `nir.rs:2325` `ieq` 26, `inot(~0)` 2; `nir.rs:2412` `inot(0)` 7 | covered: `deqp_cfold2_random_mixed_icmp`, `_random_mixed_inot`, `deqp_constrnd_int_bits_vs` |
//! | `light_amount`: the unrolled light loop | 16 | 16 / 0 | VS, `nir.rs:2325` `ieq` 14, `nir.rs:2412` `inot(0)` 2 | covered: `deqp_intval5_light_amount_2_2`, `_0_16` |
//! | `constexpr_int`: `constant_expressions` int and bool | 9 | 9 / 0 | VS, `nir.rs:2325` `ieq`, `inot(~0)`, `iabs(9)`; `nir.rs:2412` `inot(0)` | covered: `deqp_cfold2_const_call_other_bvec`, `_ivec`, `_const_other_iabs` |
//! | `struct_loop`: `struct.uniform.loop_struct_array_*` | 2 | 1 / 1 | VS, `nir.rs:2325`, `ieq` | covered: `deqp_cfold2_zero_operand_icmp` (the same unrolled counter) |
//! | `fs_log2`: `log2`, `log`, `pow` of constants | 12 | 12 / 0 | FS, `nir.rs:2412`, `flog2` | covered: `deqp_cfold2_const_call_transcendental_log2`, `_pow` |
//! | `fs_atan`: `atan` of constants | 4 | 4 / 0 | FS, `nir.rs:2412`, `iand` | covered: `deqp_cfold2_const_call_transcendental_atan` |
//! | `fs_rcp16`: mediump and lowp `matrix.div.const_*`, `shaders.random` fragment | 11 | 11 / 0 | FS, `nir_fs.rs:6999`, `rcp` not exact in fp16 | covered: `deqp_cfold2_zero_operand_rcp16`, `_const_other_rcp16`, `_random_mixed_rcp16` |
//!
//! Step A (the vertex walk's folds of `inot`, `icmp` and `iabs` of
//! constants) landed in 65a9ba11. Step D (plan #402 lower-vsconst) folds a
//! tree of highp constants in a mediump fragment shader that declares a
//! global `const highp` at fp32 and rounds it once to fp16 (nir_fs.rs
//! `highp_tree32`, `highp_const16`; mod.rs `FsPrecision::highp_consts`):
//! `fsdiv_highp_mat2` and `_mat3` are byte-equal. HOST-ONLY at 59422d42 no
//! vertex-shader case of the slices refuses with this text first; the six
//! loop references stopped at the constant-product text. The scalar chain
//! `coords = coords * 0.5` is now fp16 with each pass's constants folded
//! (nir.rs `vs_chain16`, `docs/notes/mali-deqp-constop.md` section 17):
//! on the old walks `mixloop_tmp_array` and `mixloop_varying_array` are byte-equal,
//! `dynloop_tmp_array` compiles with its read loop kept ([`DIFFERS`]),
//! `dynloop_varying_array` stops in its fragment shader, and the two
//! swizzled vector chains stop at the constant product. On the shader NIR
//! path those four are byte-equal too ([`SNIR_LOWERED`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_vsconst::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references the compiler makes byte-equal. The `mixloop_*` scalar
/// chains: `coords = coords * 0.5` at fp16, each pass's constants folded
/// (nir.rs `vs_chain16`; docs/notes/mali-deqp-constop.md section 17).
const MATCHED: &[&str] = &["fsdiv_highp_mat2", "fsdiv_highp_mat3", "mixloop_tmp_array", "mixloop_varying_array"];

/// The references the shader NIR path (`cfg(mali_snir)`, the default build)
/// compiles byte-equal to Mesa's and the old walks do not: their tests run
/// there and are ignored on the old walks, whose outcome the other lists and
/// the test comments describe.
const SNIR_LOWERED: &[&str] =
    &["dynloop_matrix_subscript", "dynloop_tmp_array", "dynloop_varying_array", "mixloop_vector_subscript"];

/// `MATCHED`, and [`SNIR_LOWERED`] with the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let snir: &[&str] = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    [MATCHED, snir].concat()
}

/// The references that compile with other words than Mesa's:
/// `dynloop_tmp_array` keeps its read loop to `ui_four`, which Mesa
/// unrolls by the trip count it guesses from `arr[4]` (a loop lowering's).
const DIFFERS: &[&str] = &["dynloop_tmp_array"];

/// Mesa partially unrolls the loop by the trip count it guesses from
/// `arr[4]` (`nir_opt_loop_unroll.c:1079-1087`), one `ICMP_OR.s32.lt`
/// against `ui_four` (FAU u5.w1) and one `MUX.v2i16` per element; the
/// unwritten element is `nir_opt_undef`'s NaN, fp16 `0x7e00` in u6.w1.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: differs: the read loop to ui_four is kept, Mesa unrolls it by its guessed trip count"
)]
fn dynloop_tmp_array() {
    mali_ref::assert_matches("deqp_vsconst_dynloop_tmp_array");
}

/// Both loops guarded and unrolled: the VS stores four varyings, the FS
/// sums them under four `ICMP_OR.s32.lt` of `ui_four` (FAU u2.w0) with fp16
/// NaN `0x7e00` for the unwritten one.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn dynloop_varying_array() {
    mali_ref::assert_matches("deqp_vsconst_dynloop_varying_array");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn dynloop_matrix_subscript() {
    mali_ref::assert_matches("deqp_vsconst_dynloop_matrix_subscript");
}

/// A guarded write read by a static loop: no compare is left, the undef of
/// an unwritten element folds away (the varying is `x + x/2 + x/4 + x/8` in
/// fp16, `0x3000` = 0.125 in FAU).
#[test]
fn mixloop_tmp_array() {
    mali_ref::assert_matches("deqp_vsconst_mixloop_tmp_array");
}

#[test]
fn mixloop_varying_array() {
    mali_ref::assert_matches("deqp_vsconst_mixloop_varying_array");
}

/// The one reference Mesa keeps a loop in: `tmp[i]` of a `vec2` is no array
/// access to guess a trip count from, so the read loop to `ui_two` stays
/// (`BRANCHZ.reconverge ... offset:-7`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn mixloop_vector_subscript() {
    mali_ref::assert_matches("deqp_vsconst_mixloop_vector_subscript");
}

/// A constant colour: FAU u2 = `4100bccd 3c003800`. The highp quotient
/// folds at fp32 and narrows to the mediump colour: lane 2 is `0x3800`
/// (0.5), where the mediump case's fp16 fold gives `0x37fe`
/// (`deqp_cfold2_const_other_rcp16`).
#[test]
fn fsdiv_highp_mat2() {
    mali_ref::assert_matches("deqp_vsconst_fsdiv_highp_mat2");
}

/// FAU u2 = `b639bcab 3c003db7` (the mediump case's are `b638bcab
/// 3c003db6`).
#[test]
fn fsdiv_highp_mat3() {
    mali_ref::assert_matches("deqp_vsconst_fsdiv_highp_mat3");
}

/// The contract of every `deqp_vsconst_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_vsconst_", &lowered(), DIFFERS);
}
