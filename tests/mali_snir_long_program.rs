// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A program longer than the back end's first instruction table on the
//! Mali's shader NIR path (feature `mali-shader-nir`, issue #11251): the
//! BIR program's table starts at `bir::MAX_INSTRS` (1536) instructions and
//! doubles in the scratch arena when it is full (bir.rs `Prog::new_in`), as
//! Mesa's `bi_instr` list has no length table. Before, such a program was
//! refused with "a program longer than the back end's 1536-instruction
//! table is not lowered yet" (`MaliError::InstrTableFull`).
//!
//! The pair `tools/mali/testdata/snir_long_fma.{vert,frag}` is 420
//! statements of straight-line `t = t * a_x + a_x.yzwx;` in the vertex
//! shader: four `FMA.f32` each, a varying program of 1699 words in Mesa's
//! reference (`snir_long_fma.expect.json`, drawn with
//! `tools/mali/deqp_ref.sh tools/mali/testdata/snir_long_fma.vert
//! tools/mali/testdata/snir_long_fma.frag tools/mali/testdata/snir_long_fma`,
//! the shim instrument, Mesa 26.2.1). The path's program is Mesa's to the
//! word.
//!
//! The program is compiled in an arena of 16 MiB, as the other snir tests'
//! path verdicts are (`tests/mali_snir_barecall.rs`): in the product's 4
//! MiB scratch this shape runs out of scratch from about 370 statements on,
//! a program still under 1536 instructions, so that limit is the scratch's,
//! not the instruction table's.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_long_program
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

const VS: &str = include_str!("../tools/mali/testdata/snir_long_fma.vert");
const FS: &str = include_str!("../tools/mali/testdata/snir_long_fma.frag");
const JSON: &str = include_str!("../tools/mali/testdata/snir_long_fma.expect.json");

/// The words of region `name` of a reference's `expect.json`.
fn reference_words(name: &str) -> Vec<u64> {
    let at = JSON.find(&format!("\"{name}\"")).unwrap_or_else(|| panic!("no region {name}"));
    let r = &JSON[at..];
    let w = &r[r.find("\"words\"").expect("a words list")..];
    let list = &w[w.find('[').expect("[") + 1..w.find(']').expect("]")];
    list.split(',')
        .map(|s| s.trim().trim_matches('"'))
        .filter(|s| !s.is_empty())
        .map(|s| u64::from_str_radix(s, 16).expect("a hex word"))
        .collect()
}

/// The vertex stage's varying program from the path: its words from the
/// record's secondary offset, the padding's zero words dropped.
fn varying_program() -> Vec<u64> {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let p = match product::compile_program(product::Sources { vs: VS.as_bytes(), fs: FS.as_bytes(), map: None }, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => panic!("refused at {pass}: {shape}"),
        Err(PassError::Mali(e)) => panic!("refused: {e:?} ({})", e.message()),
    };
    let off = p.vs.info.secondary.expect("a varying program").offset as usize / 8;
    let mut words = p.vs.code[off..].to_vec();
    while words.last() == Some(&0) {
        words.pop();
    }
    words
}

/// The varying program is longer than the first table and Mesa's words.
#[test]
fn a_program_past_the_first_instruction_table_is_mesa_s() {
    let theirs = reference_words("vs.varying");
    let ours = varying_program();
    assert!(ours.len() > 1536, "the program is {} words, not past the first table", ours.len());
    if let Some(d) = mali_ref::word_diff("snir_long_fma vs.varying", &ours, &theirs) {
        panic!("{d}");
    }
}
