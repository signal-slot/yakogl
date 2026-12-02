// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR samples a 3D texture natively by default (#1285): a
//! `sampler3D` compiled with no switch touched is the TPU's own 3D texture
//! (mip levels, WRAP_R), as the record's `native_cube` bit 2 says, and the
//! grid of slices stays reachable with the switch at 0
//! (`pvr_set_native_3d(0)`, `CONFIG_DEQP_PVR_NATIVE_3D=0`,
//! `YAKOGL_PVR_NATIVE_3D=0`). The bound copy and the sampler words of the
//! native path are `pvr_native3d_sampler_words`'s.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_native_3d_default
//! ```
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use core::ffi::c_char;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT};

const FS_3D: &str = "#version 300 es
precision highp float;
uniform highp sampler3D s;
in vec3 uv;
out vec4 o;
void main() { o = texture(s, uv); }
";

fn native_bit() -> u32 {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let text = format!("{FS_3D}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(SHC_STAGE_FRAGMENT, text.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "compile refused");
    out.native_cube as u32 & 4
}

/// One test: the first compile must see the boot value, so nothing may set
/// the switch before it, and a binary that does holds one test.
#[test]
fn a_sampler3d_is_native_by_default_and_the_knob_at_0_keeps_the_grid() {
    assert_eq!(yakogl::shaderc::PVR_NATIVE_3D_DEFAULT, 1);
    assert!(yakogl::shaderc::native_3d_enabled(), "boots on");
    assert_eq!(native_bit(), 4, "default: the native 3D code");

    yakogl::shaderc::pvr_set_native_3d(0);
    assert_eq!(native_bit(), 0, "knob 0: the grid of slices");
    yakogl::shaderc::pvr_set_native_3d(1);
    assert_eq!(native_bit(), 4, "knob 1: native again");
    yakogl::shaderc::pvr_set_native_3d(yakogl::shaderc::PVR_NATIVE_3D_DEFAULT);
}
