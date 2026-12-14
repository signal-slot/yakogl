// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

//! The V3D 7.1 read-lost refusal (src/v3d/zskeep71.rs `ZsRefusal71::ReadLost`)
//! of gl_test case 59's shape: a decide() input shaped like case 59 (a
//! stencil read after a write with no kept buffer) returns the stencil one.
//! Its message is the 4.2 back end's too: src/v3d/backend.rs `record` refuses
//! with `ZsRefusal71::message`, so the Pi 5 and the Pi 4 say the same.
//!
//! Run: `cargo test --no-default-features --features
//! host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_refuse`

#![cfg(feature = "gpu-v3d")]
#![allow(dead_code)]

#[path = "../src/v3d/zskeep71.rs"]
mod zskeep71;

use zskeep71::*;

#[test]
fn case_59_shape_is_read_lost_stencil() {
    // Tile-only target, stencil written by an earlier job and not kept, the
    // next job's draw tests stencil.
    let t = Target71 { layout: Layout71::TileOnly, depth: true, stencil: true };
    let mut job = Job71::NONE;
    job.s.draw(true, false);
    let e = decide(&t, Known71::Untouched, Known71::Written, &job).map(|_| ()).unwrap_err();
    assert_eq!(e, ZsRefusal71::ReadLost(Plane71::Stencil));
}
