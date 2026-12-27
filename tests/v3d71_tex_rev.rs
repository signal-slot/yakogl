// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! How the V3D revision selects the 7.1 texture record's transfer function
//! and R/B swap (P10, "per revision"). The code that consults the revision is
//! `format71::record_bits71` (and `texstate71::check_revision`, which the
//! texture composition calls first). It names these revisions:
//!
//! * hub 7.1, `iprev` >= 5 (7.1.5 and later, so 7.1.10 of the BCM2712 D0):
//!   the record has the "Transfer func" field and the R/B swap bit;
//! * hub 7.1, `iprev` < 5 (7.1.2 to 7.1.4): another record layout; refused
//!   by name, not packed;
//! * hub 4.2: the one-bit `srgb` field instead (v3dx_state.c:1024-1025);
//!   `record_bits71` refuses it (the 4.2 table packs its own record).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_tex_rev
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

use yakogl::v3d::format71::{
    record_bits71, tmu_format71, Revision71, Row71, GL_BGRA_EXT, GL_UNSIGNED_BYTE, TRANSFER_FUNC_NONE,
    TRANSFER_FUNC_SRGB,
};
use yakogl::v3d::texstate71::{self, Refusal};

const GL_SRGB8_ALPHA8: u32 = 0x8C43;
const GL_RGBA8: u32 = 0x8058;

fn srgb_row() -> Row71 {
    tmu_format71(GL_SRGB8_ALPHA8, GL_UNSIGNED_BYTE).expect("SRGB8_ALPHA8 has a row")
}

fn bgra_row() -> Row71 {
    tmu_format71(GL_BGRA_EXT, GL_UNSIGNED_BYTE).expect("BGRA/UNSIGNED_BYTE has a row")
}

fn rgba_row() -> Row71 {
    tmu_format71(GL_RGBA8, GL_UNSIGNED_BYTE).expect("RGBA8 has a row")
}

/// The revisions that have the 7.1.5 record layout: the target (7.1.10) and
/// the lowest one with the R/B swap bit.
const SUPPORTED_IPREV: [u32; 2] = [5, 10];

#[test]
fn srgb_rgba8_transfer_function_at_7_1_10_and_7_1_5() {
    for iprev in SUPPORTED_IPREV {
        let row = srgb_row();
        let on = record_bits71(&row, true, 71, iprev).unwrap();
        assert_eq!(on.transfer_func, TRANSFER_FUNC_SRGB, "7.1.{iprev}");
        assert!(!on.r_b_swap && !on.reverse, "7.1.{iprev}");
        // SKIP_DECODE makes the view linear
        let off = record_bits71(&row, false, 71, iprev).unwrap();
        assert_eq!(off.transfer_func, TRANSFER_FUNC_NONE, "7.1.{iprev} skip_decode");
        // a linear RGBA8 never gets it
        let lin = record_bits71(&rgba_row(), true, 71, iprev).unwrap();
        assert_eq!(lin.transfer_func, TRANSFER_FUNC_NONE, "7.1.{iprev} linear");
    }
}

#[test]
fn bgra_swap_is_in_the_swizzle_not_the_swap_bit() {
    let row = bgra_row();
    // the B-first order is carried by the format's swizzle (ZYXW rows),
    // which differs from RGBA8's; the record's swap bit stays 0 per revision
    assert_ne!(row.swizzle, rgba_row().swizzle);
    for iprev in SUPPORTED_IPREV {
        let b = record_bits71(&row, true, 71, iprev).unwrap();
        assert!(!b.r_b_swap, "7.1.{iprev}");
        assert!(!b.reverse, "7.1.{iprev}");
        assert_eq!(b.transfer_func, TRANSFER_FUNC_NONE, "7.1.{iprev}");
    }
}

#[test]
fn revisions_below_7_1_5_are_refused_by_name() {
    for iprev in [0, 2, 3, 4] {
        for row in [srgb_row(), bgra_row()] {
            assert_eq!(record_bits71(&row, true, 71, iprev), Err(Revision71::BelowIprev5 { iprev }));
        }
        assert_eq!(texstate71::check_revision(71, iprev), Err(Refusal::RevisionBelow715 { iprev }));
    }
    assert_eq!(texstate71::check_revision(71, 10), Ok(()));
    assert_eq!(texstate71::check_revision(71, 5), Ok(()));
}

#[test]
fn v3d_4_2_is_not_a_7_1_answer() {
    for row in [srgb_row(), bgra_row()] {
        assert_eq!(record_bits71(&row, true, 42, 0), Err(Revision71::NotV3d71 { ver: 42 }));
    }
    assert_eq!(texstate71::check_revision(42, 0), Err(Refusal::NotV3d71 { ver: 42 }));
}

/// A 7.1.2 to 7.1.4 hub would need the pre-7.1.5 record (no R/B swap bit, the
/// array stride at bit 32, v3d_packet.xml:1686-1690). Neither Mesa's XML
/// reading here nor texstate71 packs it, so there is no value to pin.
#[test]
#[ignore = "no pre-7.1.5 texture record layout in texstate71/format71: such hubs are refused (RevisionBelow715), not packed"]
fn srgb_and_bgra_at_7_1_4() {
    let on = record_bits71(&srgb_row(), true, 71, 4).unwrap();
    assert_eq!(on.transfer_func, TRANSFER_FUNC_SRGB);
    assert!(!record_bits71(&bgra_row(), true, 71, 4).unwrap().r_b_swap);
}
