// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES2 cases the NanoPC-T6 refused with "a uniform array is not
//! lowered yet" (`MaliError::UniformArray`), compiled again through the
//! product's route (plan #543; issue #11251).
//!
//! `tests/fixtures/mali_uniarray_class_programs.tsv` holds the distinct
//! programs of every case whose first refusal in the T6 slices'
//! `refusals.tsv` is that text
//! (`tools/cts/log/2026-11-24-t6-gles2-S1-8ff01055` and
//! `2026-11-26-t6-gles2-R406-c8fbf34e`), verbatim as dEQP-GLES2 (VK-GL-CTS
//! 93bca01) writes them, each row naming the cases that use it. The
//! `DEQP_ES2_PROGRAMS` harvest's `index.tsv` names only the first case of a
//! program, so the others were matched by source: `tools/cts/host-deqp-run.sh
//! uniform_api` logs each case's shaders, and each pair is a program of the
//! harvest. No case is without a program.
//!
//! These commits lowered the class in the back end's walks; plan #543 added
//! this test and not those lowerings:
//!
//! | commit | what |
//! |---|---|
//! | `00ec223e2` | vertex `bvecN` / `ivecN ==` and the product of compare results |
//! | `c31320197` | plain mediump matrix arrays and products of compare products |
//! | `d7741d6e6` | struct-member matrix arrays |
//! | `9587fdca0` | mediump fragment `int` / `bool` uniform arrays |
//! | `9f5e3ccd3` | a float array read at a run-time index in a vertex shader |
//! | `eb6797809` | `bvec3` parts and `mat2` struct members |
//! | `758a4bb0a` | partly read `mat4` arrays |
//! | `e218a641a` | loop reads of uniform arrays |
//!
//! The product's route is the shader NIR path (`cfg(mali_snir)`, the default
//! of a `gpu-mali` build), which lays out and reads uniform arrays itself
//! (docs/notes/mali-shader-nir.md).
//!
//! The contract: no program of the fixture is refused with the uniform-array
//! text, is a back-end defect or panics. A refusal for another reason is
//! printed by name. The programs of `tests/fixtures/mali_uniarray_class/`
//! (float, vector, matrix and struct-member arrays, both stages) are also
//! compared with Mesa's words: each pair is a row of the fixture, its
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_uniarray_class/<name> --instrument shim` (from copies
//! of the pair elsewhere: the script writes the pair to its out prefix). None
//! of them keeps a loop.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_uniarray_class -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

static PROGRAMS: &str = include_str!("fixtures/mali_uniarray_class_programs.tsv");

/// `MaliError::UniformArray`'s text.
const UNIFORM_ARRAY: &str = "a uniform array is not lowered yet";

/// A source column of the fixture: `\\`, `\t` and `\n` unescaped.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            other => panic!("mali_uniarray_class_programs.tsv: a bad escape \\{other:?}"),
        }
    }
    out
}

/// The fixture's rows: (cases, vertex source, fragment source).
fn programs() -> Vec<(&'static str, String, String)> {
    PROGRAMS
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 3, "mali_uniarray_class_programs.tsv: not a row: {l}");
            (f[0], unescape(f[1]), unescape(f[2]))
        })
        .collect()
}

/// Run `f` on a thread with room for dEQP's generated shaders, which recurse
/// past a test thread's 2 MiB in a debug build (tests/mali_ref measure_list).
/// One at a time: the compiler's scratch and record cache are process-wide.
fn on_deep_thread(f: impl FnOnce() + Send + 'static) {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(f)
        .expect("the test's thread")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

#[test]
fn the_fixture_reads() {
    let rows = programs();
    assert!(!rows.is_empty(), "mali_uniarray_class_programs.tsv has no row");
    for (cases, vs, fs) in &rows {
        for case in cases.split(' ') {
            assert!(case.starts_with("dEQP-GLES2."), "not a dEQP-GLES2 case: {case}");
        }
        assert!(vs.contains("main") && fs.contains("main"), "{cases}: a source without main");
    }
}

/// No program of a case the T6 refused for a uniform array is refused for it
/// now, meets a back-end defect or panics.
#[test]
fn no_uniform_array_case_is_refused_for_it() {
    on_deep_thread(|| {
        let mut bad = Vec::new();
        for (cases, vs, fs) in &programs() {
            let r = std::panic::catch_unwind(|| mali_ref::compile_pair(vs, fs).map(|_| ()));
            match r {
                Ok(Ok(())) => {}
                Ok(Err(e)) if e.contains(UNIFORM_ARRAY) => bad.push(format!("{cases}: {e}")),
                Ok(Err(e)) if mali_ref::is_gap(&e) => println!("{cases}: refused for another reason: {e}"),
                Ok(Err(e)) => bad.push(format!("{cases}: refused with no gap's message: {e}")),
                Err(_) => bad.push(format!("{cases}: the compiler panicked")),
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    });
}

/// The pair `name` of `tests/fixtures/mali_uniarray_class/` is a program of
/// the fixture and the product's words for it are Mesa's. A structure
/// uniform's members are set in the draw (`members_set`).
#[cfg(mali_snir)]
fn gives_mesas_words(name: &'static str) {
    on_deep_thread(move || {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_uniarray_class");
        let read = |ext: &str| {
            let p = dir.join(format!("{name}.{ext}"));
            std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        };
        let r = mali_ref::Reference {
            name: name.to_string(),
            vs: read("vert"),
            fs: read("frag"),
            json: read("expect.json"),
            uniform_values: true,
        };
        assert!(
            programs().iter().any(|(_, vs, fs)| *vs == r.vs && *fs == r.fs),
            "{name}: the pair is not a program of the fixture"
        );
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
        let d = mali_ref::differences_members(&r, &pair, true);
        assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
    });
}

macro_rules! mesas_words {
    ($($name:ident),* $(,)?) => {$(
        #[cfg(mali_snir)]
        #[test]
        fn $name() {
            gives_mesas_words(stringify!($name));
        }
    )*};
}

mesas_words!(
    int_array_vertex,
    ivec4_array_both,
    bvec4_array_both,
    mat4_array_vertex,
    mat4_array_both,
    mixed_arrays_both,
    struct_mat_member_vertex,
    nested_struct_arrays_both,
    random17_mat2_array_both,
    random67_bvec3_array_both,
    random74_float_array_both,
    random76_float_array_vertex,
);
