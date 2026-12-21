// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `gc_debug_set_rt128_probe` (src/vivante/debug.rs), the switch gl_test case
//! 255 (rt128probe, docs/notes/gc-128bit-render-targets.md "The board
//! probe") sets around its own draws: while on, RGBA32I and RGBA32UI pass
//! `backend::rt_format_drawable` (the GL core's name list, which the back end's
//! own refusal in `draw_one` follows); off, which is every build's default,
//! both are refused as before, and no other surface changes either way.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_rt128_probe_knob
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "test-knobs"))]

use yakogl::backend::*;
use yakogl::vivante::debug::gc_debug_set_rt128_probe as set;

#[test]
fn the_probe_switch_lifts_the_name_list_for_rgba32i_and_ui_only() {
    let wide = [GLES_SURF_RGBA32I, GLES_SURF_RGBA32UI];
    let others: Vec<u8> = (GLES_SURF_INT_FIRST..=GLES_SURF_INT_LAST).filter(|f| !wide.contains(f)).collect();
    let drawable = |f: u8| rt_format_drawable(f);

    /* default: refused by name, the rest of the integer surfaces drawn */
    assert!(!rt128_probe());
    assert!(wide.iter().all(|&f| !drawable(f)));
    assert!(others.iter().all(|&f| drawable(f)));

    /* on: the two wide surfaces pass, nothing else moves */
    assert_eq!(set(1), 0, "returns the state before");
    assert!(rt128_probe());
    assert!(wide.iter().all(|&f| drawable(f)));
    assert!(others.iter().all(|&f| drawable(f)));

    /* off again: refused as before */
    assert_eq!(set(0), 1);
    assert!(!rt128_probe());
    assert!(wide.iter().all(|&f| !drawable(f)));
    assert_eq!(set(0), 0);
}
