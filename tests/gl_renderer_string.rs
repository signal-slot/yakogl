// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `GL_RENDERER` names the GPU the build drives (`src/gl/state.rs`): dEQP
//! records it in every result file and glmark2 prints it once at startup,
//! so a build that names the wrong GPU cannot be told apart from its
//! records later.
//!
//! The pin this file exists for: `gpu-v3d71` implies `gpu-v3d`
//! (Cargo.toml), so the 4.2 arm matched first and a Raspberry Pi 5
//! (V3D 7.1) build read `Broadcom V3D 4.2 (YakoGL)` (recorded in
//! `docs/notes/rpi5-deqp-glmark2.md` section 7, "Item 5 at 77956ef0"). The
//! 7.1 arm wins there now, and the 4.2 build's string stays byte for byte
//! what it was: the Pi 4 and reTerminal records, and the board scripts that
//! match them, read it.
//!
//! Feature sets, and how to run each (the 4.2 string under the first, the
//! 7.1 string under the second):
//!
//!   cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test gl_renderer_string
//!   cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test gl_renderer_string

#![cfg(all(feature = "host-test", feature = "gpu-v3d"))]

use std::ffi::CStr;
use yakogl::gl::consts::*;
use yakogl::gl::state::glGetString;

#[test]
fn renderer_string() {
    let want: &CStr =
        if cfg!(feature = "gpu-v3d71") { c"Broadcom V3D 7.1 (YakoGL)" } else { c"Broadcom V3D 4.2 (YakoGL)" };
    // SAFETY: glGetString answers a static NUL-terminated string for
    // GL_RENDERER; from_ptr reads it while the library is alive.
    let got = unsafe { CStr::from_ptr(glGetString(GL_RENDERER) as *const _) };
    assert_eq!(got, want);
}
