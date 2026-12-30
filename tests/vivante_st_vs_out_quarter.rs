// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex-output quarter knob's C setter and query
//! (src/core/gpu/vivante/knob_vs_out_quarter.rs,
//! `gc_debug_set_vs_out_quarter`): the STM32MP257F's build (`vivante-st`)
//! gives Mesa's `VS_HALTI5_UNK008A0` word by default and field C at a quarter
//! of it with the knob on. That a draw writes the word of the setting it is
//! drawn under, in one stream, is the back end's test
//! `the_vs_out_quarter_knob_rewrites_the_word_of_the_next_draw`
//! (src/vivante/backend_tests.rs).
//!
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online,test-knobs --test vivante_st_vs_out_quarter
//!
//! gate: test host-test,vivante-st,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "vivante-st", feature = "test-knobs"))]

use yakogl::vivante::knob_vs_out_quarter::{gc_debug_set_vs_out_quarter, on};
use yakogl::vivante::shader::{gc_debug_vs_halti5_unk008a0, vs_halti5_unk008a0};

/// (outputs, default, knob on): one output takes Mesa's word either way.
const WORDS: [(u32, u32, u32); 3] =
    [(1, 0x1101_000e, 0x1101_000e), (2, 0x0881_000e, 0x0221_000e), (8, 0x0221_000e, 0x0081_000e)];

/// The setting is per thread in the host build, so this test starts at the
/// default and moves no other test's words.
#[test]
fn the_st_build_writes_mesas_word_by_default_and_the_quarter_with_the_knob_on() {
    assert!(!on());
    for (n, mesa, _) in WORDS {
        assert_eq!(vs_halti5_unk008a0(n), mesa, "{n} outputs, default");
    }
    assert_eq!(gc_debug_set_vs_out_quarter(1), 0);
    for (n, _, quarter) in WORDS {
        assert_eq!(vs_halti5_unk008a0(n), quarter, "{n} outputs, knob on");
        assert_eq!(gc_debug_vs_halti5_unk008a0(n), quarter, "{n} outputs, the C query");
    }
    assert_eq!(gc_debug_set_vs_out_quarter(0), 1);
    for (n, mesa, _) in WORDS {
        assert_eq!(vs_halti5_unk008a0(n), mesa, "{n} outputs, knob off again");
    }
}
