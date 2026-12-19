// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! src_row_bytes (needs a context for the unpack state).

use super::*;

#[test]
fn src_row_bytes_rounds_up_to_the_unpack_alignment() {
    let gl = TestGl::new(4, 4);
    let c = gl.ctx();
    assert_eq!(c.unpack_alignment, 4, "GL default");
    assert_eq!(src_row_bytes(c, 3, GL_RGB, GL_UNSIGNED_BYTE), 12);
    assert_eq!(src_row_bytes(c, 4, GL_RGB, GL_UNSIGNED_BYTE), 12);
    assert_eq!(src_row_bytes(c, 3, GL_RGB, GL_UNSIGNED_SHORT_5_6_5), 8);
    assert_eq!(src_row_bytes(c, 5, GL_LUMINANCE, GL_UNSIGNED_BYTE), 8);
    c.unpack_alignment = 1;
    assert_eq!(src_row_bytes(c, 3, GL_RGB, GL_UNSIGNED_BYTE), 9);
    c.unpack_alignment = 2;
    assert_eq!(src_row_bytes(c, 3, GL_RGB, GL_UNSIGNED_BYTE), 10);
    c.unpack_alignment = 8;
    assert_eq!(src_row_bytes(c, 3, GL_RGBA, GL_UNSIGNED_BYTE), 16);
    assert_eq!(src_row_bytes(c, 0, GL_RGBA, GL_UNSIGNED_BYTE), 0);
}

#[test]
fn src_row_bytes_uses_unpack_row_length_when_set() {
    let gl = TestGl::new(4, 4);
    let c = gl.ctx();
    c.unpack_row_length = 5;
    assert_eq!(src_row_bytes(c, 2, GL_RGB, GL_UNSIGNED_BYTE), 16); /* 15 -> 16 */
    assert_eq!(src_row_bytes(c, 2, GL_RGBA, GL_UNSIGNED_BYTE), 20);
    c.unpack_alignment = 1;
    assert_eq!(src_row_bytes(c, 2, GL_RGB, GL_UNSIGNED_BYTE), 15);
}
