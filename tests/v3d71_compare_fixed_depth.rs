// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! texglue71 reads `compare_op` as the GL core packs it: bit 4 no compare,
//! bits 0..2 the function, bit 3 a fixed-point depth texture (set with the
//! compare on or off). glmark2's `shadow` and `refract` bind a
//! GL_DEPTH_COMPONENT/UNSIGNED_INT texture with the compare off (0x18) and
//! were refused with "compare code 0x18 is not one".
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_compare_fixed_depth
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

use yakogl::v3d::texglue71::{sampler_input, GlSampler71, Refusal, COMPARE_OFF, GLES_TEXFMT_R32F, GLES_TEXFMT_RGBA8};
use yakogl::v3d::texture71::Target;

fn with(op: u8) -> GlSampler71 {
    GlSampler71 { compare_op: op, ..GlSampler71::filters(false, false, 0) }
}

#[test]
fn off_with_or_without_fixed_depth() {
    for op in [COMPARE_OFF, COMPARE_OFF | 8] {
        let i = sampler_input(&with(op), Target::Tex2d, GLES_TEXFMT_R32F).unwrap();
        assert!(!i.compare_enabled, "{op:#x}");
        assert_eq!(i.compare_func, 0, "{op:#x}");
    }
}

#[test]
fn functions_with_or_without_fixed_depth() {
    for op in 0u8..=0xf {
        let i = sampler_input(&with(op), Target::Tex2d, GLES_TEXFMT_R32F).unwrap();
        assert!(i.compare_enabled, "{op:#x}");
        assert_eq!(i.compare_func, u32::from(op & 7), "{op:#x}");
        let c = sampler_input(&with(op), Target::Tex2d, GLES_TEXFMT_RGBA8).unwrap();
        assert!(!c.compare_enabled, "{op:#x}: colour class bypasses the compare");
    }
}

#[test]
fn other_codes_are_refused() {
    for op in [0x20u8, 0x1b, 0x11, 0x17, 0x40, 0xff] {
        assert!(
            matches!(
                sampler_input(&with(op), Target::Tex2d, GLES_TEXFMT_R32F),
                Err(Refusal::CompareCode { value }) if value == op
            ),
            "{op:#x}"
        );
    }
}
