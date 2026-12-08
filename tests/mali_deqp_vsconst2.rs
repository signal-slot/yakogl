// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsconst2_*` reference (Mesa
//! 26.2.1 on drm-shim, plan #402 item `ref-vsconst2`,
//! `docs/notes/mali-deqp-vsconst2.md`) against the Mali online compiler. The
//! refusal is `MaliError::ConstantFold`, "a constant operation on or to a
//! value that is not a finite normal float". Every reference is refused at the
//! tip, so each one is `#[ignore]`d. `refusals_pinned` runs and holds the
//! refusal's exact text, so a lowering must move the pin.
//!
//! HOST-ONLY shapes at `7183f6713`: `deqp-host-measure.sh` was run over the
//! 259 board cases of the slices `2026-11-24-t6-gles2-S{1..4}-8ff01055`
//! whose text is this refusal. 19 cases still refuse with it first, all of
//! them fragment shaders and none a vertex shader. The unrolled loops of
//! `shaders.indexing` now stop at the constant-product refusal, which
//! `deqp_vsconst_*` pins.
//!
//! | Shape | Cases | Board | Stage, site, op | References |
//! |---|--:|---|---|---|
//! | `rcp0_atan`: `atan` of a zero lane at mediump; a 16-bit `frcp` of 0.0 reaches the fold | 3 (`shaders.random.trigonometric.fragment.{3,10}`, `all_features.fragment.40`) | Fail | FS, `nir_fs.rs:1400` (`fold_rcp16`, a zero operand) | existing: `deqp_constres_cfd_trig_fragment_3` (fragment.3) and `deqp_constres_cfd_allfeat_fragment_40` (fragment.40), byte-equal programs and words. New: `rcp0_atan_zero`, `rcp0_atan_vec4_lanes` (minimal pairs) and `rcp0_atan_uniform` (fragment.10, which no reference held) |
//! | `log2`, `log`, `pow`, `atan` of constants | 16 | Fail | FS, `nir.rs:2460` (the constant arm's `Fsin..Fddy` refusal) | covered: `deqp_cfold2_const_call_transcendental_{log2,pow,atan}` |
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsconst2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The refusals of the references here, without the `Valhall: ` prefix and
/// the ` is not lowered yet` suffix. `rcp0_atan_zero` and
/// `rcp0_atan_vec4_lanes` were refused with "a constant operation on or to a
/// value that is not a finite normal float" until plan #377
/// lower-rcp16-zero (`fold_rcp16` of a zero half is its infinity); they stop
/// at the fragment `atan` now, of the other lanes or of the zero lane Mesa
/// keeps vectorised (FAU `7c00`, a run-time `CSEL`). `rcp0_atan_uniform`
/// since its first two `gl_FragColor` stores are replaced (nir_fs.rs
/// `live_values`): the last store's `atan` of a uniform.
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs)";

/// The references the compiler makes byte-equal. None yet.
const MATCHED: &[&str] = &[];

/// Every refused reference with its refusal.
const REFUSED: &[(&str, &str)] =
    &[("rcp0_atan_zero", ARITH), ("rcp0_atan_vec4_lanes", ARITH), ("rcp0_atan_uniform", ARITH)];

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_vsconst2_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        REFUSED.iter().map(|(n, _)| *n).chain(MATCHED.iter().copied()).map(str::to_string).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_vsconst2_* reference has a test and a pin");
    let changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_vsconst2_{name}"), text))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// `atan(0.0)` alone in a mediump colour lane: a 16-bit `frcp` of 0.0 reaches
/// `fold_rcp16`, which folds it to an infinity (it refused it before plan
/// #377 lower-rcp16-zero). `atan(0.5)`, `atan(2.0)` and `asin` of
/// the same lanes do not reach it.
#[test]
#[ignore = "refused: arithmetic other than +, -, * and a dot or matrix product (the fragment atan, past the fp16 rcp(0) fold)"]
fn rcp0_atan_zero() {
    mali_ref::assert_matches("deqp_vsconst2_rcp0_atan_zero");
}

/// `atan(vec4(0.3, 0.0, -6.0, 0.0))`: the zero lanes beside non-zero ones.
#[test]
#[ignore = "refused: arithmetic other than +, -, * and a dot or matrix product (the fragment atan, past the fp16 rcp(0) fold)"]
fn rcp0_atan_vec4_lanes() {
    mali_ref::assert_matches("deqp_vsconst2_rcp0_atan_vec4_lanes");
}

/// `shaders.random.trigonometric.fragment.10`: the zero is a constant
/// `atan(float(false))` beside `atan(a.ragb)` of a uniform.
#[test]
#[ignore = "refused: arithmetic other than +, -, * and a dot or matrix product (the last store's atan of a uniform; the rcp(0) store before it is replaced)"]
fn rcp0_atan_uniform() {
    mali_ref::assert_matches("deqp_vsconst2_rcp0_atan_uniform");
}
