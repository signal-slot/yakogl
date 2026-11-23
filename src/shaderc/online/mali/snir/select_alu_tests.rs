// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The ALU rows of the fragment selection from the shader NIR against
//! Mesa's words (step S11e): each row is drawn by a committed shim
//! reference (`<name>.stderr`, tools/mali/drm_shim_ref.sh run
//! --uniform-values, as S11c's and S11d's) whose draw's words equal its
//! expect.json in every region and whose fragment print is Mesa's select
//! print; the reference selects to Mesa's words and its record names the
//! row.

extern crate std;
use std::boxed::Box;
use std::string::ToString;

use super::super::emit::{self, Alu, Row};
use super::select_tests::{fragment_dump, fs_program, fs_reference, Verdict};
use crate::shaderc::online::store;
use crate::shaderc::SHC_STAGE_FRAGMENT;

/// Each reference selects to Mesa's words and draws its row.
fn rows_select_as_mesa(refs: &[(&str, Row)]) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    for &(name, row) in refs {
        let read = |ext: &str| std::fs::read_to_string(dir.join(std::format!("{name}.{ext}"))).expect("the reference");
        let (frag, stderr) = (read("frag"), read("stderr"));
        assert_eq!(fs_reference(&frag, &stderr, &read("expect.json")), Verdict::Equal, "{name}: {row:?}");
        let dump: &'static str =
            Box::leak(fragment_dump(&stderr).expect("a fragment print").to_string().into_boxed_str());
        let _k = store::test_keep();
        let rows = store::with_scratch(|scratch| {
            let l = super::super::lower_source(SHC_STAGE_FRAGMENT, frag.as_bytes(), &[], scratch).unwrap();
            fs_program(&l.module, dump, scratch).unwrap().rec.rows
        })
        .unwrap();
        let bit = emit::bit(row);
        assert!(bit != 0 && rows & bit != 0, "{name} does not draw {row:?}");
    }
}

const fn row(op: Alu, bits: u8, width: u8) -> Row {
    Row { op, bits, width }
}

/// A mediump `&&`, `||` and `^^` of one lane: `LSHIFT_AND.v2i16`,
/// `LSHIFT_OR.v2i16`, `LSHIFT_XOR.v2i16` with the second source's swizzle
/// left to `bi_lower_swizzle` (bifrost_compile.c:3375-3385).
#[test]
fn the_16bit_logic_rows_select_as_mesa() {
    rows_select_as_mesa(&[
        ("intbool_76_boolany", row(Alu::Iand, 16, 1)),
        ("intbool_76_boolany", row(Alu::Ior, 16, 1)),
        ("deqp_intval_opfs_logical_xor", row(Alu::Ixor, 16, 1)),
    ]);
}
