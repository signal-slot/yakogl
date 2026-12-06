// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The back end's limits come from `profile::ACTIVE`: the helpers it routes
//! through return each profile's values, and with ACTIVE = GC7000UL the
//! reported GL limits are today's (the i.MX8MP behaviour does not change).
//! With the `vivante-st` feature ACTIVE is the STM32MP257F's row: the line
//! width range is the measured [1.0, 16.0] (Q11, record
//! 20261125-1540-q11-be8802a9) and the width a draw programs is clamped to it
//! (the stream itself is pinned in src/vivante/backend_tests.rs,
//! `a_wide_line_programs_half_the_active_parts_clamped_width` and
//! `a_line_above_the_range_programs_the_active_parts_clamp`).
//!
//! Features: `cargo test --no-default-features --features
//! host-test,gpu-vivante,shaderc-online --test vivante_st_profile` (the set
//! the gate gives tests/vivante_profile.rs), and `--features
//! host-test,vivante-st,shaderc-online` (tools/check.sh's `vivante-st` row).
//!
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(feature = "gpu-vivante")]

use yakogl::vivante::backend::{
    line_width_range_of, programmed_line_width, LINE_WIDTH_RANGE, NON_POWER_OF_TWO, READS_LANE_Z_LITERALS,
};
use yakogl::vivante::profile::{self, GC7000UL_IMX8MP, GCNANOULTRA31_VIP2_ST, PROFILES};
use yakogl::vivante::{regs, state};

/// The lane-z literal fault (docs/notes/stm32mp257f-dk-p9.md, "Cause of the
/// DK-only failures", not yet board-confirmed): the i.MX8MP's row reads f20
/// float literals right, the ST row does not, and the built part's flag is
/// ACTIVE's (false with `vivante-st`, so the online compile puts every float
/// literal in the constant file; src/shaderc/online/select.rs
/// `lane_z_literal_tests`).
#[test]
fn the_lane_z_literal_flag_is_each_rows_and_actives() {
    assert!(std::hint::black_box(GC7000UL_IMX8MP.reads_lane_z_literals));
    assert!(!std::hint::black_box(GCNANOULTRA31_VIP2_ST.reads_lane_z_literals));
    assert_eq!(READS_LANE_Z_LITERALS, profile::ACTIVE.reads_lane_z_literals);
    assert_eq!(READS_LANE_Z_LITERALS, !cfg!(feature = "vivante-st"));
}

#[test]
fn each_profile_gives_its_own_line_width_range() {
    for p in PROFILES {
        assert_eq!(line_width_range_of(p), p.line_width_range, "{:?}", p.name);
    }
    assert_eq!(line_width_range_of(&GC7000UL_IMX8MP), [1.0, 16.0]);
    /* measured on the DK (Q11), not Mesa's [1, 1] for an emulating core */
    assert_eq!(line_width_range_of(&GCNANOULTRA31_VIP2_ST), [1.0, 16.0]);
}

#[cfg(not(feature = "vivante-st"))]
#[test]
fn with_the_imx8mp_active_the_limits_are_todays() {
    assert_eq!(profile::ACTIVE, &GC7000UL_IMX8MP);
    assert_eq!(LINE_WIDTH_RANGE, [1.0, 16.0]);
    /* the GL width is programmed unclamped, as before the profile carried it */
    for w in [0.25, 1.0, 5.0, 16.0, 40.0] {
        assert_eq!(programmed_line_width(w), w);
    }
    assert!(std::hint::black_box(NON_POWER_OF_TWO));
    assert_eq!(regs::GC_NUM_CONSTANTS, profile::ACTIVE.constants);
    assert_eq!(state::GC_MAX_VARYINGS, profile::ACTIVE.varyings as usize);
    assert_eq!(state::GC_MAX_VERTEX_ELEMENTS, profile::ACTIVE.streams as usize);
    assert_eq!(state::GC_MAX_UNIFORM_DWORDS, profile::ACTIVE.constants as usize * 4);
}

#[cfg(feature = "vivante-st")]
#[test]
fn with_the_st_part_active_the_limits_are_its_row() {
    assert_eq!(profile::ACTIVE, &GCNANOULTRA31_VIP2_ST);
    /* what the GL core reports (src/gl/state.rs GL_ALIASED_LINE_WIDTH_RANGE) */
    assert_eq!(LINE_WIDTH_RANGE, [1.0, 16.0]);
    assert!(std::hint::black_box(NON_POWER_OF_TWO));
    assert_eq!(regs::GC_NUM_CONSTANTS, profile::ACTIVE.constants);
    assert_eq!(state::GC_MAX_VARYINGS, profile::ACTIVE.varyings as usize);
    assert_eq!(state::GC_MAX_VERTEX_ELEMENTS, profile::ACTIVE.streams as usize);
    assert_eq!(state::GC_MAX_UNIFORM_DWORDS, profile::ACTIVE.constants as usize * 4);
    /* the widths the board drew, 1..16, are programmed as given; a width
     * outside the range is clamped to it (the GL core keeps it as set) */
    for w in 1..=16 {
        let w = w as f32;
        assert_eq!(programmed_line_width(w), w, "{w}");
    }
    assert_eq!(programmed_line_width(2.5), 2.5);
    for w in [16.5, 40.0, 1000.0] {
        assert_eq!(programmed_line_width(w), 16.0, "{w}");
    }
    assert_eq!(programmed_line_width(0.25), 1.0);
}
