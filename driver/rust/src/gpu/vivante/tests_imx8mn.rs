// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Host tests of the hardware database's row for the i.MX 8M Nano's GC7000UL
//! (model 0x7000, revision 0x6203, product 0x70003, eco 0, customer 0x4, as
//! read on the EVK) and that the other rows' lookups are unchanged.

use super::tests::poke_identity;
use super::*;
use crate::model::{Model, TestEnv, GC};

fn identify_with(rev: u32, customer: u32) -> GcIdentity {
    let m = Model::new();
    poke_identity(&m);
    m.poke(GC, 0x24, rev);
    m.poke(GC, 0x30, customer);
    hw::identify(&m, m.base(GC), &TestEnv::default()).unwrap()
}

#[test]
fn revision_6203_customer_4_is_the_imx8mn_row() {
    let id = identify_with(0x6203, 0x4);
    assert!(id.from_table);
    assert_eq!(hw::DB.iter().position(|r| r.matches(&id)), Some(1));
    assert_eq!(hw::DB_IMX8MN.name, "gc7000ULN_v122");
    assert_eq!((id.stream_count, id.num_constants, id.instruction_count), (8, 320, 512));
    assert!(id.secure_ahb);
}

#[test]
fn the_imx8mn_row_differs_from_the_imx8mp_row_in_name_revision_and_customer_only() {
    let (n, p) = (hw::DB_IMX8MN, hw::DB_IMX8MP);
    assert_eq!((n.revision, n.board_revision, n.customer_id), (0x6203, 0x6203, Some(4)));
    assert_eq!(
        hw::DbEntry {
            name: p.name,
            revision_mask: p.revision_mask,
            revision: p.revision,
            board_revision: p.board_revision,
            customer_id: p.customer_id,
            ..n
        },
        p
    );
}

#[test]
fn the_other_rows_are_unchanged() {
    // the i.MX8MP at 0x6204, whatever its customer id: still row 0
    for customer in [0, 0x4, 0x11] {
        let id = identify_with(0x6204, customer);
        assert_eq!(hw::DB.iter().position(|r| r.matches(&id)), Some(0), "customer {customer:#x}");
    }
    // 0x6203 with another customer is not in the database
    assert!(!identify_with(0x6203, 0x11).from_table);
    assert!(!identify_with(0x6203, 0).from_table);
    // the STM32MP257F is still row 2
    let m = Model::new();
    poke_identity(&m);
    super::tests_st::poke_st_identity(&m);
    let id = hw::identify(&m, m.base(GC), &TestEnv::default()).unwrap();
    assert_eq!(hw::DB.iter().position(|r| r.matches(&id)), Some(2));
}
