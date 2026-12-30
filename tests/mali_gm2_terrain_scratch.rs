// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The scratch arena on the shader NIR path (feature `mali-shader-nir`,
//! issue #11251) for glmark2's terrain noise pass, terrain fs `1637` of
//! `tests/fixtures/mali_glmark2_verdicts.txt` (plan #508 snir-1637-scratch,
//! cause 6 of study-1637-snir-rest; docs/notes/mali-shader-nir.md, "The
//! scratch arena").
//!
//! In the product's scratch (`store::SCRATCH_BYTES`) the program ran out
//! ("the scratch arena ran out") in the fragment shader's translation: the
//! translation's own tables and the module's rewrites stayed below the
//! shader, every pass's working tables stayed after it, each table of the
//! shader that grew left its old buffer behind, and `nir_opt_algebraic`
//! kept a set of all its items per def. The shader is now packed after the
//! translation and after every pass (`Shader::compact`), and the algebraic
//! passes keep a state number per def, as Mesa does. Past the back end's
//! table of 1536 SSA values (cause 5, plan item snir-1637-values) the back
//! end's passes ran out on top of the selection's leftovers; a run now
//! gives those back before them (plan item arena-fix-a,
//! tests/mali_gm2_terrain_arena.rs), and the program compiles, which this
//! test pins.
//!
//! The corpus is GPL-3.0 text, never committed (`tests/mali_glmark2_corpus.rs`
//! says how to make it); the corpus test is
//! `#[ignore]`d and fails when run without it. The arena test needs no corpus.
//!
//! In the gate, what this file reads of glmark2 is checked by the corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`): it generates the corpus, runs
//! this target with `--include-ignored`, `GLMARK2_CORPUS` and `GLMARK2_SRC`
//! set. The other test rows report what needs them as ignored (docs/ci.md,
//! section 3.1).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_gm2_terrain_scratch -- --include-ignored
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use yakogl::shaderc::online::arena::{Arena, Kept};
use yakogl::shaderc::online::mali::snir::product::{compile_program, Sources};
use yakogl::shaderc::online::store;

/// terrain fs `1637` with its vertex shader `8b69`, compiled by the path in
/// the scratch the product lends a compile: it compiles.
#[test]
#[ignore = "needs the glmark2 corpus: tools/hostharness/glmark2/run.sh \"$GLMARK2_SRC\", then --include-ignored"]
fn terrain_1637_compiles_in_the_products_scratch() {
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
            store::with_scratch(|scratch| match compile_program(Sources { vs: &vs, fs: &fs, map: None }, scratch) {
                Ok(_) => "compiles".to_string(),
                Err(e) => format!("{e:?}"),
            })
            .expect("the scratch arena is free")
        })
        .expect("a thread")
        .join()
        .expect("no panic");
    assert_eq!(got, "compiles", "terrain fs 1637 in {} bytes of scratch", store::SCRATCH_BYTES);
}

/// `Arena::pack_above`, which `Shader::compact` packs the shader with:
/// a block below the mark stays (one that grew in place across the mark
/// keeps its room), the blocks above move down in their order at the room
/// asked, each at its address modulo 16, two names in one string move as
/// one, and the bytes kept are the bytes that were there.
#[test]
fn pack_above_moves_the_kept_blocks_down_and_keeps_their_bytes() {
    let mut buf = vec![0u8; 4096];
    let a = Arena::new(&mut buf[..]);
    let below = a.alloc_filled(8, 7u64).unwrap();
    let below_at = a.offset_above(0, below.as_ptr() as *const u8).unwrap();
    let mark = a.used();
    let _dead = a.alloc_filled(100, 0xeeu8).unwrap();
    let table = a.alloc_filled(16, 0u64).unwrap();
    for (k, x) in table.iter_mut().enumerate() {
        *x = k as u64 * 3;
    }
    let _dead2 = a.alloc_filled(33, 0xddu8).unwrap();
    let text = a.alloc_str("compact-me").unwrap();
    /* two names in one string, overlapping: "compact" and "act-me" */
    let (name1, name2) = (&text[0..7], &text[4..10]);
    let end_before = a.used();
    a.forget_free_from(mark);
    let at = |p: *const u8| a.offset_above(mark, p).unwrap();
    let mut kept = [
        Kept { at: at(name2.as_ptr()), bytes: 6, reserved: 6, room: 6, to: 0, id: 3 },
        /* 10 of the table's 16 words kept, room for 12 */
        Kept { at: at(table.as_ptr() as *const u8), bytes: 80, reserved: 128, room: 96, to: 0, id: 1 },
        Kept { at: at(name1.as_ptr()), bytes: 7, reserved: 7, room: 7, to: 0, id: 2 },
        Kept { at: below_at, bytes: 64, reserved: 64, room: 64, to: 0, id: 0 },
    ];
    let old = |k: &Kept| k.at;
    let table_at = old(&kept[1]);
    // SAFETY: above `mark` only the listed blocks are alive (`_dead` and
    // `_dead2` are not read again), and `kept` is on the stack.
    let end = unsafe { a.pack_above(mark, &mut kept) };
    let by = |id: u32| *kept.iter().find(|k| k.id == id).unwrap();
    assert_eq!(by(0).to, below_at, "a block below the mark stays");
    let t = by(1);
    assert!(t.to >= mark && t.to < table_at, "the table moved down over the dead bytes");
    assert_eq!(t.to % 16, table_at % 16, "the table keeps its address modulo 16");
    // SAFETY: the table's 80 bytes were moved to `to`, aligned for u64.
    let moved = unsafe { core::slice::from_raw_parts(a.at(t.to) as *const u64, 10) };
    assert_eq!(moved, &[0, 3, 6, 9, 12, 15, 18, 21, 24, 27][..]);
    let (n1, n2) = (by(2), by(3));
    assert!(n1.to >= t.to + 96, "the names follow the table's room");
    assert_eq!(n2.to - n1.to, 4, "the two names of one string move as one");
    // SAFETY: the string's bytes were moved to `n1.to`.
    let s = unsafe { core::slice::from_raw_parts(a.at(n1.to) as *const u8, 10) };
    assert_eq!(s, b"compact-me");
    assert_eq!(end, n1.to + 10, "the packed bytes end after the string");
    assert!(end < end_before);
    // SAFETY: nothing above `end` is read again.
    unsafe { a.reset_to(end) };
    assert_eq!(a.used(), end);
}
