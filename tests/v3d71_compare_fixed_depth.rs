// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `texglue71::sampler_input` and the `compare_op` code of src/gl/draw.rs:
//! bit 4 is no compare, bit 3 a fixed-point depth texture (on or off), bits
//! 0..2 the function. A GL_DEPTH_COMPONENT/UNSIGNED_INT texture with the
//! compare off sends 0x18, which is valid (glmark2 `shadow`, `refract`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_compare_fixed_depth
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table

use yakogl::v3d::texglue71::{self, GlSampler71, Refusal, COMPARE_OFF, GLES_TEXFMT_R32F, GLES_TEXFMT_RGBA8};
use yakogl::v3d::texture71::Target;

fn input(code: u8, fmt: u8) -> Result<(bool, u32), Refusal> {
    let mut s = GlSampler71::filters(false, false, 0);
    s.compare_op = code;
    texglue71::sampler_input(&s, Target::Tex2d, fmt).map(|i| (i.compare_enabled, i.compare_func))
}

#[test]
fn off_with_and_without_the_fixed_depth_bit() {
    assert_eq!(COMPARE_OFF, 0x10);
    for code in [0x10, 0x18] {
        assert_eq!(input(code, GLES_TEXFMT_R32F), Ok((false, 0)), "{code:#x}");
    }
}

#[test]
fn functions_with_and_without_the_fixed_depth_bit() {
    for code in 0u8..=0xf {
        assert_eq!(input(code, GLES_TEXFMT_R32F), Ok((true, u32::from(code & 7))), "{code:#x}");
        // the compare applies to the depth class only
        assert_eq!(input(code, GLES_TEXFMT_RGBA8), Ok((false, 0)), "{code:#x}");
    }
}

#[test]
fn other_codes_are_refused() {
    for code in [0x20u8, 0x1b, 0x11, 0x17, 0x1f, 0x30, 0x80, 0xff] {
        assert_eq!(input(code, GLES_TEXFMT_R32F), Err(Refusal::CompareCode { value: code }), "{code:#x}");
    }
}
