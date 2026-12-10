// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lane-z literal knob's C setter (src/core/gpu/vivante/knobs_lane_z.rs,
//! `gc_debug_set_lane_z_literals`, plan #426): it returns the previous mode,
//! each mode gives its placement of the float literals, an unknown mode and
//! 0 give the built profile's. What a compile does under each mode is
//! pinned in tests/vivante_st_profile.rs (`the_lane_z_knob_forces_each_placement`).
//!
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test vivante_lane_z_knob
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "gpu-vivante", feature = "test-knobs"))]

use yakogl::vivante::backend::READS_LANE_Z_LITERALS;
use yakogl::vivante::knobs_lane_z::{
    f20_literals, gc_debug_set_lane_z_literals, mode, LANE_Z_LITERALS_CONSTANT_FILE, LANE_Z_LITERALS_IMMEDIATE,
    LANE_Z_LITERALS_PROFILE,
};

/// The setter's mode is per thread in the host build, so this test starts
/// at the default and moves no other test's compile.
#[test]
fn the_c_setter_selects_each_placement_and_returns_the_previous_mode() {
    assert_eq!(mode(), LANE_Z_LITERALS_PROFILE);
    assert_eq!(f20_literals(), READS_LANE_Z_LITERALS);
    assert_eq!(gc_debug_set_lane_z_literals(LANE_Z_LITERALS_IMMEDIATE), LANE_Z_LITERALS_PROFILE);
    assert!(f20_literals());
    assert_eq!(gc_debug_set_lane_z_literals(LANE_Z_LITERALS_CONSTANT_FILE), LANE_Z_LITERALS_IMMEDIATE);
    assert!(!f20_literals());
    assert_eq!(gc_debug_set_lane_z_literals(7), LANE_Z_LITERALS_CONSTANT_FILE);
    assert_eq!(f20_literals(), READS_LANE_Z_LITERALS);
    assert_eq!(gc_debug_set_lane_z_literals(LANE_Z_LITERALS_PROFILE), 7);
    assert_eq!(f20_literals(), READS_LANE_Z_LITERALS);
}
