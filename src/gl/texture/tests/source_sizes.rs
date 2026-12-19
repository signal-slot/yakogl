// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pure: source sizes.

use super::*;

#[test]
fn float_comps_per_format() {
    assert_eq!(float_comps(GL_RGBA), 4);
    assert_eq!(float_comps(GL_RGB), 3);
    assert_eq!(float_comps(GL_RG), 2);
    assert_eq!(float_comps(GL_LUMINANCE_ALPHA), 2);
    for f in [GL_RED, GL_LUMINANCE, GL_ALPHA] {
        assert_eq!(float_comps(f), 1);
    }
}

#[test]
fn src_bpp_of_every_accepted_pair() {
    assert_eq!(src_bpp(GL_RGBA, GL_UNSIGNED_BYTE), 4);
    assert_eq!(src_bpp(GL_RGB, GL_UNSIGNED_BYTE), 3);
    assert_eq!(src_bpp(GL_LUMINANCE_ALPHA, GL_UNSIGNED_BYTE), 2);
    assert_eq!(src_bpp(GL_RG, GL_UNSIGNED_BYTE), 2);
    assert_eq!(src_bpp(GL_LUMINANCE, GL_UNSIGNED_BYTE), 1);
    assert_eq!(src_bpp(GL_ALPHA, GL_UNSIGNED_BYTE), 1);
    assert_eq!(src_bpp(GL_RED, GL_UNSIGNED_BYTE), 1);
    /* the packed types are 2 bytes whatever the format */
    assert_eq!(src_bpp(GL_RGB, GL_UNSIGNED_SHORT_5_6_5), 2);
    assert_eq!(src_bpp(GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4), 2);
    assert_eq!(src_bpp(GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1), 2);
    assert_eq!(src_bpp(GL_RGBA, GL_FLOAT), 16);
    assert_eq!(src_bpp(GL_RGB, GL_FLOAT), 12);
    assert_eq!(src_bpp(GL_RED, GL_FLOAT), 4);
    assert_eq!(src_bpp(GL_RGBA, GL_HALF_FLOAT), 8);
    assert_eq!(src_bpp(GL_RG, GL_HALF_FLOAT), 4);
    assert_eq!(src_bpp(GL_LUMINANCE_ALPHA, GL_HALF_FLOAT), 4);
}

#[test]
fn src_used_bytes_matches_what_a_row_carries() {
    assert_eq!(src_used_bytes(3, GL_RGBA, GL_UNSIGNED_BYTE), 12);
    assert_eq!(src_used_bytes(3, GL_RGB, GL_UNSIGNED_BYTE), 9);
    assert_eq!(src_used_bytes(3, GL_LUMINANCE_ALPHA, GL_UNSIGNED_BYTE), 6);
    assert_eq!(src_used_bytes(3, GL_RG, GL_UNSIGNED_BYTE), 6);
    assert_eq!(src_used_bytes(3, GL_ALPHA, GL_UNSIGNED_BYTE), 3);
    assert_eq!(src_used_bytes(3, GL_RGB, GL_UNSIGNED_SHORT_5_6_5), 6);
    assert_eq!(src_used_bytes(3, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4), 6);
    assert_eq!(src_used_bytes(3, GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1), 6);
    assert_eq!(src_used_bytes(3, GL_RGB, GL_FLOAT), 36);
    assert_eq!(src_used_bytes(3, GL_RGBA, GL_HALF_FLOAT), 24);
    assert_eq!(src_used_bytes(0, GL_RGBA, GL_UNSIGNED_BYTE), 0);
}

#[test]
fn src_used_bytes_reads_nothing_for_pairs_left_black() {
    assert_eq!(src_used_bytes(7, GL_DEPTH_COMPONENT, GL_UNSIGNED_BYTE), 0);
    assert_eq!(src_used_bytes(7, GL_RGBA, GL_UNSIGNED_INT), 0);
}
