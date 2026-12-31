// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `PVR_BACKEND_OPT_PARTIAL_RENDER`'s default is the driver's partial-render
//! knob (`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`), which the back end's
//! init asks the OSAL for (`OSAL_QUERY_PVR_PARTIAL_RENDER`); an explicit
//! `pvr_backend_set_option` wins over it, before an init and after one.
//!
//! The option shows in the kick: with it on a cleared RGBA8 frame gets a
//! filled `frag_pr` block, with it off an all-zero one. The rig is
//! tests/common/pvr_egl_rig.rs. Nothing here ran on a board.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_pr_option_default
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use yakogl::gl::state::glFinish;
use yakogl::pvr::backend::*;

/// Bring the back end up with the driver's knob at `knob`, run `after_init`,
/// draw one cleared frame and say whether its kick has partial-render state.
/// The rig shuts the back end down when it is dropped.
fn frame_has_pr_state(knob: Option<bool>, after_init: impl FnOnce()) -> bool {
    set_driver_pr_knob(knob);
    let _r = rig(Setup::TODAY);
    after_init();
    let _page = page();
    clear();
    draw(3, PAGE);
    // SAFETY: a plain GL call on the current context.
    unsafe { glFinish() };
    let kicks = kicks_of(PAGE);
    assert_eq!(kicks.len(), 1, "{:?}", logs());
    kicks[0].k.frag_pr.spm_scratch_gpu != 0
}

fn set(value: u32) {
    pvr_backend_set_option(PVR_BACKEND_OPT_PARTIAL_RENDER, value);
}

/// One test: an explicit setting lasts for the life of the process, so every
/// case that looks at the default comes before the first of them.
#[test]
fn the_default_is_the_drivers_knob_and_an_explicit_setting_wins() {
    let on_by_knob = |log: &[String]| log.iter().any(|l| l.contains("partial render on (the driver's knob)"));

    assert!(!frame_has_pr_state(None, || {}), "an OSAL with no knob to tell: off");
    assert!(!frame_has_pr_state(Some(false), || {}), "knob off: off");
    assert!(!on_by_knob(&logs()));
    assert!(frame_has_pr_state(Some(true), || {}), "knob on: on");
    assert!(on_by_knob(&logs()));
    assert!(!frame_has_pr_state(Some(false), || {}), "each init asks again: off");

    /* set after an init */
    assert!(!frame_has_pr_state(Some(true), || set(0)), "knob on, cleared after init");
    assert!(frame_has_pr_state(Some(false), || set(1)), "knob off, set after init");

    /* set before an init, which must not put the knob's value back */
    set(0);
    assert!(!frame_has_pr_state(Some(true), || {}), "knob on, cleared before init");
    set(1);
    assert!(frame_has_pr_state(Some(false), || {}), "knob off, set before init");
}
