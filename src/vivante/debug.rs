// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 test knob for the colour-target count (`test-knobs` feature), in
//! the `gc_debug_*` namespace the gate reads (tools/gate/artefact.sh "no
//! test knob in the artefact"). The twin of `v3d_debug_set_draw_targets`.
#![cfg(feature = "test-knobs")]

use crate::backend::{draw_targets, GLES_MAX_TARGETS, KNOB_DRAW_TARGETS};
use core::sync::atomic::Ordering;

/// Make the library answer `n` colour targets (1 to `GLES_MAX_TARGETS`) as
/// GL_MAX_DRAW_BUFFERS, GL_MAX_COLOR_ATTACHMENTS and `gl_MaxDrawBuffers`
/// (docs/notes/gc-mrt4-board-check.md section 3: the i.MX8MP gl_test image
/// calls it with 4). 0 restores the build's default. Returns the count
/// answered before the call; an out-of-range `n` is refused and changes
/// nothing. Set it before the first context or shader compile:
/// `gl_MaxDrawBuffers` is baked at compile time.
#[no_mangle]
pub extern "C" fn gc_debug_set_draw_targets(n: i32) -> i32 {
    let was = draw_targets() as i32;
    if n < 0 || n as usize > GLES_MAX_TARGETS {
        return was;
    }
    KNOB_DRAW_TARGETS.store(n as u8, Ordering::Relaxed);
    was
}
