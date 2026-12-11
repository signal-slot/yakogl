// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// The shape of tests/es3_msaa_pvr.rs after bb08f1a4a7: the whole file is
// cfg'd on test-knobs, so a row without it builds an empty binary.
#![cfg(all(feature = "host-test", feature = "test-knobs"))]

#[test]
fn runs() {}
