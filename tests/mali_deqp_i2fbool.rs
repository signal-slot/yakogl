// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali online compiler against the Mesa 26.2.1 references
//! `tools/mali/testdata/deqp_i2fbool_*` (`tools/mali/deqp_ref.sh <vert>
//! <frag> <prefix> --instrument shim`, each drawn twice with the same
//! bytes): the programs of `dEQP-GLES2.functional.shaders.random.
//! scalar_conversion.fragment.58` and `.combined.58` (item sf-i2f-bool,
//! design-smallfam contract C-f2), as tools/cts/deqp-es2-programs.sh dumps
//! them at VK-GL-CTS 93bca01.
//!
//! Both fragment shaders are one: `gl_FragColor = vec4(bool(int(h)),
//! bool(d), false, h)` of a `uniform mediump int h`, the ivec4 locals dead.
//! Mesa draws `ICMP_OR.u32.ne.m1` of the FAU word, its `MUX.v2i16` to
//! 1.0/0.0, then `S32_TO_F32` and `FADD.f32 .h0` (the colour's `i2f16`).
//! The fragment program is the one of `deqp_intrnd_int_uniform_lanes_fs`;
//! the combined case's FAU holds `h` at another word (its vertex shader
//! declares a uniform first). The walk refused the `float(h)` of an int
//! also read as a bool as `MaliError::IntValue` (nir_fs/fs_int.rs); it
//! compiles now, the float emitted at the colour's store after the compare
//! and its `MUX` (nir_fs/select_highp.rs), as Mesa's `i2f16` is. The
//! `float(h)`-then-`bool(h)` order has no reference and is still refused.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_i2fbool
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that compile byte-equal to Mesa's.
const LOWERED: &[&str] = &["fragment_58", "combined_58"];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// Every `deqp_i2fbool_*` reference: [`LOWERED`] byte-equal, [`DIFFERS`]
/// compiling, any other compiling or refused as a gap.
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_i2fbool_", LOWERED, DIFFERS);
}

#[test]
fn every_reference_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_i2fbool_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = LOWERED.iter().chain(DIFFERS).map(|n| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_i2fbool_* reference is listed");
}

/// `shaders.random.scalar_conversion.fragment.58`.
#[test]
fn fragment_58() {
    mali_ref::assert_matches("deqp_i2fbool_fragment_58");
}

/// `shaders.random.scalar_conversion.combined.58`: the same fragment
/// shader beside a vertex shader of dead int globals.
#[test]
fn combined_58() {
    mali_ref::assert_matches("deqp_i2fbool_combined_58");
}
