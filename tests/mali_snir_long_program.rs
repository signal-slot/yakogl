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
//! A stage's code is as long as its programs: each program packs into a
//! code buffer that grows in the compile's arena (mod.rs `pack_into`,
//! snir/product.rs `Codes`). Before, it went into a fixed buffer of three
//! programs of 1536 instructions (`MAX_CODE_WORDS`, 4662 words), and a
//! stage past it was refused as a back end defect (`Defect::CodeBuffer`).
//! The second test writes `gl_Position` and `gl_PointSize` from 640 such
//! statements: the position program and its copy without the point size
//! store are past those 4662 words together, and the vertex stage
//! compiles in an arena of 64 MiB.
//!
//! The third test is of the stack: a chain of values as long as the program
//! is no recursion's depth.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_long_program
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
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

/// The path's program of `vs` and `fs` in an arena of `bytes`, or its
/// refusal's text.
fn compile(
    vs: &str,
    fs: &str,
    bytes: usize,
    f: impl FnOnce(&yakogl::shaderc::online::mali::snir::product::Program<'_>) -> Vec<u64>,
) -> Vec<u64> {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; bytes];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let p = match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => panic!("refused at {pass}: {shape}"),
        Err(PassError::Mali(e)) => panic!("refused: {e:?} ({})", e.message()),
    };
    f(&p)
}

/// The vertex stage's varying program from the path: its words from the
/// record's secondary offset, the padding's zero words dropped.
fn varying_program() -> Vec<u64> {
    let mut words = compile(VS, FS, 16 << 20, |p| {
        let off = p.vs.info.secondary.expect("a varying program").offset as usize / 8;
        p.vs.code[off..].to_vec()
    });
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

/// A vertex stage whose position program and its copy without the point
/// size store together pass the old fixed code buffer (three programs of
/// 1536 instructions, 4662 words) compiles: the copy follows the program,
/// and both are whole.
#[test]
fn a_stage_past_the_old_code_buffer_compiles() {
    let vs = format!(
        "attribute vec4 a_x;\nvoid main(void)\n{{\n    vec4 t = a_x;\n{}    gl_Position = t;\n    gl_PointSize = t.x;\n}}\n",
        "    t = t * a_x + a_x.yzwx;\n".repeat(640)
    );
    let fs = "precision mediump float;\nvoid main(void)\n{\n    gl_FragColor = vec4(1.0);\n}\n";
    let got = compile(&vs, fs, 64 << 20, |p| {
        let at = p.vs.info.no_psiz_offset.expect("a copy without the point size store") as usize / 8;
        vec![p.vs.code.len() as u64, at as u64]
    });
    let (code, copy) = (got[0], got[1]);
    assert!(code > 4662, "the vertex code is {code} words, not past the old buffer's 4662");
    assert!(copy > 1536 && code - copy > 1536, "the copy at word {copy} of {code}");
}

/// A varying at the end of 3,300 arithmetic operations, each of the one
/// before, compiles on the 256 KiB a compiling thread is given
/// (zephyr/Kconfig). The link asks of the varying's value whether it is a
/// uniform expression (nir/opt_varyings.rs), and asked it of each operation
/// within the question about the next one: 80 bytes of stack each on the
/// x86_64 host, which overflowed from about 1,000 operations on.
#[test]
fn a_chain_as_long_as_the_program_takes_no_stack() {
    let vs = format!(
        "attribute vec4 a;\nvarying float v;\nvoid main(void)\n{{\n    float s = a.x;\n{}    v = s;\n    gl_Position = a;\n}}\n",
        "    s = s * a.y + a.z;\n".repeat(1650)
    );
    let fs = "precision mediump float;\nvarying float v;\nvoid main(void)\n{\n    gl_FragColor = vec4(v);\n}\n";
    let small = std::thread::Builder::new().stack_size(256 << 10);
    let code = small.spawn(move || compile(&vs, fs, 64 << 20, |p| vec![p.vs.code.len() as u64])).expect("the thread");
    let words = code.join().expect("the compile")[0];
    assert!(words > 1650, "the vertex code is {words} words: the chain is not in it");
}
