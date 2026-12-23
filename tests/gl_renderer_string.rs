// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL_RENDERER names the GPU a build drives. `gpu-v3d71` implies `gpu-v3d`;
//! the 4.2 string must not win there, and the 4.2 build's string stays byte
//! for byte what it was (board and record scripts match it).
//!
//!   cargo test --test gl_renderer_string --no-default-features --features host-test,shaderc-online,gpu-v3d
//!   cargo test --test gl_renderer_string --no-default-features --features host-test,shaderc-online,gpu-v3d71
//!
//! gate: test host-test,gpu-v3d,shaderc-online
//! gate: test host-test,gpu-v3d71,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-v3d"))]

use core::ffi::CStr;
use yakogl::gl::consts::*;
use yakogl::gl::state::glGetString;

#[test]
fn renderer_string() {
    let want: &CStr =
        if cfg!(feature = "gpu-v3d71") { c"Broadcom V3D 7.1 (YakoGL)" } else { c"Broadcom V3D 4.2 (YakoGL)" };
    let got = unsafe { CStr::from_ptr(glGetString(GL_RENDERER) as *const _) };
    assert_eq!(got, want);
}
