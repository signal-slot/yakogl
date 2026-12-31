// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Host tests of the hardware database's row for the i.MX 8M Nano's GC7000UL
//! (model 0x7000, revision 0x6203, product 0x70003, eco 0, customer 0x4, as
//! read on the EVK) and that the other rows' lookups are unchanged.

use super::tests::poke_identity;
use super::*;
use crate::model::{Access, Model, TestEnv, GC};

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

/// The `gc_specs:` line: on revision 0x6203 identify reads CHIP_SPECS
/// (0x48) and CHIP_SPECS_4 (0x9c), writes nothing and prints both words and
/// the count; the database's stream count stays. Another part is not read
/// there and prints no such line.
#[test]
fn the_stream_count_line_only_reads_and_only_on_6203() {
    for (rev, want) in [(0x6203, true), (0x6204, false)] {
        let m = Model::new();
        poke_identity(&m);
        m.poke(GC, 0x24, rev);
        m.poke(GC, 0x30, 0x4);
        m.poke(GC, 0x48, 0x0000_0008);
        m.poke(GC, 0x9c, 16 << 12);
        let e = TestEnv::default();
        let id = hw::identify(&m, m.base(GC), &e).unwrap();
        assert_eq!(id.stream_count, 8);
        assert!(m.writes().is_empty());
        for off in [0x48, 0x9c] {
            let read = m.accesses().iter().any(|a| matches!(a, Access::R(GC, o, _) if *o == off));
            assert_eq!(read, want, "rev {rev:#x}, {off:#x}");
        }
        let lines = e.lines.borrow();
        let got: Vec<_> = lines.iter().filter(|l| l.1.starts_with("gc_specs:")).map(|l| l.1.trim_end()).collect();
        let line = "gc_specs: 048=0x00000008 09c=0x00010000 streams=16";
        assert_eq!(got, if want { vec![line] } else { vec![] });
    }
}

#[test]
fn the_stream_count_is_specs_4_over_specs_as_etnaviv_reads_them() {
    assert_eq!(hw::spec_stream_count(0xffff_fff8, 0), 8);
    assert_eq!(hw::spec_stream_count(0x8, 16 << 12), 16);
    assert_eq!(hw::spec_stream_count(0, 0xfffe_0fff), 0);
}
