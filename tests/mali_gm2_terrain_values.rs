// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali back end's per-value tables sized by the program, not by a cap
//! (plan #508 snir-1637-values; docs/notes/mali-fs-arith.md 5.14).
//!
//! glmark2 terrain fs `1637` on the shader NIR path (feature
//! `mali-shader-nir`, issue #11251) names 2400 SSA values in 1040
//! instructions: the BIR takes NIR's def indices as they are
//! (`bi_def_index`), and the RA squeezes them only at its end
//! (`squeeze_index`, 1039 values). The scheduler's, the RA's, the helper
//! analysis' and the swizzle lowering's tables had `bir::MAX_NODES` = 1536
//! entries, so the program was refused ("more than the back end's 1536 SSA
//! values"; study-1637-snir-rest cause 5). Each table now has the
//! program's own [`Prog::value_count`] entries, in the scratch arena, and
//! `MAX_NODES` is only the range of the `u16` index.
//!
//! - `sparse_values_past_1536_schedule_and_allocate_as_dense_ones`: no
//!   corpus needed. A program whose values are numbered past 1536, as NIR
//!   numbers 1637's, is scheduled and allocated, to the same instructions
//!   and registers as the same program numbered from 0 (the RA's
//!   renumbering by first appearance makes them one program).
//! - `terrain_1637_compiles_on_the_shader_nir_path`: 1637 and its vertex
//!   shader 8b69 from the glmark2 corpus (GPL-3.0 text, never committed;
//!   `tests/mali_glmark2_corpus.rs` says how to make it) compile and link
//!   on the path, in a scratch arena of 256 MiB (the product's arena is
//!   cause 6, plan #508 snir-1637-scratch). It is `#[ignore]`d and
//!   fails when run without the corpus.
//!
//! The synthetic case runs on a thread of 128 KiB of stack: a table of
//! `MAX_NODES` entries on the stack would not fit it. The stack bound of a
//! whole compile and link is tests/mali_locals.rs's, which still holds.
//!
//! In the gate, what this file reads of glmark2 is checked by the corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`): it generates the corpus, runs
//! this target with `--include-ignored`, `GLMARK2_CORPUS` and `GLMARK2_SRC`
//! set. The other test rows report what needs them as ignored (docs/ci.md,
//! section 3.1).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_gm2_terrain_values -- --include-ignored
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_terrain_values -- --include-ignored
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::mali::bir::{Dest, Idx, Ins, Op, Prog, Src, MAX_INSTRS};
use yakogl::shaderc::online::mali::{ra, sched};

/// A program of two blocks: block 0 defines `DEFS` values from constants,
/// block 1 sums each pair of them; then a chain of `CHAIN` additions, each
/// of the one before. Value `k` is numbered `value(k)`.
fn program(p: &mut Prog<'_>, value: impl Fn(u16) -> u16) {
    const DEFS: u16 = 24;
    const CHAIN: u16 = 900;
    let k0 = [Src::of(Idx::Const(0)), Src::of(Idx::Const(0x3f80_0000))];
    for k in 0..DEFS {
        p.push(Ins::new(Op::FaddF32, &[Dest::ssa(value(k))], &k0)).expect("room");
    }
    let b = p.new_block().expect("a block");
    p.add_successor(0, b).expect("an edge");
    p.cur = b;
    let mut last = 0;
    for k in 0..DEFS / 2 {
        let (a, c) = (value(2 * k), value(2 * k + 1));
        last = DEFS + k;
        p.push(Ins::new(Op::FaddF32, &[Dest::ssa(value(last))], &[Src::ssa(a), Src::ssa(c)])).expect("room");
    }
    for k in 0..CHAIN {
        let v = last + 1 + k;
        let prev = value(v - 1);
        p.push(Ins::new(Op::FaddF32, &[Dest::ssa(value(v))], &[Src::ssa(prev), Src::of(Idx::Const(0x3f80_0000))]))
            .expect("room");
    }
}

/// The program [`program`] makes with `value`, scheduled and allocated,
/// and its work register count.
fn schedule_and_allocate(value: fn(u16) -> u16) -> (Vec<Ins>, u8, u16) {
    let mut buf = vec![Ins::NOP; MAX_INSTRS];
    let mut mem = vec![0u8; 16 << 20];
    let scratch = Arena::new(&mut mem);
    let mut p = Prog::new(&mut buf);
    program(&mut p, value);
    p.ssa_alloc = p.value_count() as u16;
    let named = p.ssa_alloc;
    sched::iterator_schedule(&mut p).expect("the iterator schedule");
    sched::pressure_schedule(&mut p, &scratch).expect("the pressure schedule");
    let regs = ra::allocate(&mut p, &scratch).expect("the allocation");
    (p.as_slice().to_vec(), regs, named)
}

#[test]
fn sparse_values_past_1536_schedule_and_allocate_as_dense_ones() {
    let run = || {
        let dense = schedule_and_allocate(|v| v);
        /* NIR's numbering of 1637: every value a few indices apart, the
         * last far past the old cap of 1536 */
        let sparse = schedule_and_allocate(|v| 3 * v + 7);
        (dense, sparse)
    };
    let ((dense, dense_regs, dense_named), (sparse, sparse_regs, sparse_named)) =
        std::thread::Builder::new().stack_size(128 << 10).spawn(run).expect("a thread").join().expect("no panic");
    assert!(dense_named < 1536, "the dense program names {dense_named} values");
    assert!(sparse_named > 1536, "the sparse program names {sparse_named} values");
    assert_eq!(dense_regs, 32, "the split file holds the chain");
    assert_eq!(sparse_regs, dense_regs);
    assert!(
        sparse.iter().all(|i| i
            .dests()
            .iter()
            .map(|d| d.idx)
            .chain(i.srcs().iter().map(|s| s.idx))
            .all(|x| !matches!(x, Idx::Ssa(..)))),
        "every value is a register after the allocation"
    );
    assert_eq!(sparse, dense, "the two numberings are one program to the scheduler and the RA");
}

/// terrain fs 1637 with its vertex shader on the shader NIR path.
#[cfg(mali_snir)]
#[test]
#[ignore = "needs the glmark2 corpus: tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", then --include-ignored"]
fn terrain_1637_compiles_on_the_shader_nir_path() {
    use yakogl::shaderc::online::mali::snir::product::{compile_program, Sources};
    let dir = std::env::var_os("GLMARK2_CORPUS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("build/glmark2-host/shaders"));
    let find = |prefix: &str| {
        std::fs::read_dir(&dir)
            .ok()?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix)))
    };
    let (Some(vs), Some(fs)) = (find("terrain-8b69"), find("terrain-1637")) else {
        panic!(
            "no terrain 8b69 and 1637 in the glmark2 corpus at {}: run tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", \
             or name the corpus with GLMARK2_CORPUS",
            dir.display()
        );
    };
    let read = |p: std::path::PathBuf| std::fs::read(p).expect("a corpus file");
    let (vs, fs) = (read(vs), read(fs));
    /* the path's runs want more stack than a test thread has */
    let got = std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let mut buf = vec![0u8; 256 << 20];
            let scratch = Arena::new(&mut buf[..]);
            match compile_program(Sources { vs: &vs, fs: &fs, map: None }, &scratch) {
                Ok(p) => Ok((p.vs.code.len(), p.fs.code.len())),
                Err(e) => Err(format!("{e:?}")),
            }
        })
        .expect("a thread")
        .join()
        .expect("no panic");
    match got {
        Ok((vs, fs)) => {
            println!("terrain 8b69+1637 on the shader NIR path: {vs} and {fs} words");
            assert!(vs > 0 && fs > 0);
        }
        Err(e) => panic!("terrain fs 1637 on the shader NIR path is refused: {e}"),
    }
}
