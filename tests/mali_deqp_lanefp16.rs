// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali online compiler against the Mesa 26.2.1 reference
//! `tools/mali/testdata/deqp_lanefp16_cond_frag1` (`tools/mali/deqp_ref.sh
//! <vert> <frag> <prefix> --instrument shim`, drawn twice with the same
//! bytes, `.nir.sha` from tools/mali/nir_refs.sh): the program of
//! `dEQP-GLES2.functional.shaders.random.conditionals.fragment.1`, whose
//! fragment shader is also `.combined.1`'s (item sf-lane-fp16,
//! design-smallfam contract C-g2), as the host deqp-gles2 run of
//! tools/mali/deqp-host-measure.sh writes it at VK-GL-CTS 93bca01.
//!
//! The colour is `vec4(-1, -0.25, p, 1) * vec4(0.25, -1, -1.5, i) *
//! vec4(-1, o, int(o), p)` of a `uniform mediump float o`: a vector product
//! whose lanes differ in width. Mesa builds lane y, `0.25 * o`, at fp16
//! (`FMA.v2f16 r1, u2.w0.h00, 0x34000000.h11, r1^.neg`) after lane z at
//! fp32, `0.75 * float(int(o))` with `i2f32(f2i32(a))` folded to `ftrunc`
//! (`F16_TO_F32`, `FROUND.f32.rtz`, `FMA.f32`, then `FADD.f32 .h0`). The
//! walk refused lane y as `MaliError::MixedPrecision`
//! (nir_fs/instr_alu.rs); it builds it at fp16 now and the colour takes
//! the mask-colour route (nir_fs/words.rs `mask_colour`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_lanefp16
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that compile byte-equal to Mesa's.
const LOWERED: &[&str] = &["cond_frag1"];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// Every `deqp_lanefp16_*` reference: [`LOWERED`] byte-equal, [`DIFFERS`]
/// compiling, any other compiling or refused as a gap.
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_lanefp16_", LOWERED, DIFFERS);
}

#[test]
fn every_reference_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_lanefp16_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = LOWERED.iter().chain(DIFFERS).map(|n| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_lanefp16_* reference is listed");
}

/// `shaders.random.conditionals.fragment.1` (and `.combined.1`'s fragment
/// shader).
#[test]
fn cond_frag1() {
    mali_ref::assert_matches("deqp_lanefp16_cond_frag1");
}
