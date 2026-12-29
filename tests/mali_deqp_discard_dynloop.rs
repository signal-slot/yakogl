// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2 `shaders.discard.dynamic_loop_{always,dynamic,never,texture,
//! uniform}` (row T6S4R04 of tools/cts/mali-gles2-tree.txt) on the Mali
//! online compiler: a discard in a loop Mesa keeps (the run-time bound
//! `ui_two`) of a mediump fragment shader,
//!
//! ```glsl
//! gl_FragColor = v_color;
//! for (int i = 0; i < ui_two; i++)
//!     if (i > 0) <discard>;
//! ```
//!
//! `always`, `uniform` and `dynamic` were refused as `MaliError::DiscardForm`
//! (the iMX95 slices f00ec7b5 and e63ab28e, the NanoPC-T6 slices R326-1258e7c7,
//! S4-8ff01055 and R406-c8fbf34e: NotSupported, "Dynamic loops not
//! supported"). Each is one `demote_if` in the loop's block, as Mesa makes
//! it: `ilt(0, i)` for `always`, `ilt(0, imin(i, ui_one))` for `uniform`,
//! `iand(ilt(0, i), i2i32(flt16(..)))` for `dynamic` (nir_fs/walk_if.rs
//! `kept_nested_discard`). `never` and `texture` compiled before and are
//! kept compiling.
//!
//! The fixtures are `tools/mali/testdata/deqp_discard_dynloop_*`: the five
//! dEQP pairs. Four have Mesa 26.2.1's drm-shim reference already, as
//! `deqp_loops2_fs_disc_*` ([`REFERENCES`]; `uniform` is `fs_disc_dyn`), and
//! `references_are_the_fixtures` keeps their sources the fixtures'. A kept loop carries the pass counter
//! the walk adds (the loop cap: `IADD_IMM #0x1000`, its decrement and its
//! compare with 0 joined to the head test), so the fragment words are not
//! byte-compared here (the `CapEdit` compare of tests.rs, as
//! tests/mali_deqp_loops2.rs says); instead [`CAP_EQUAL`] pins whether the
//! fragment's instructions are Mesa's once the cap's are left out, by their
//! opcode names. The vertex regions are byte-compared.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_discard_dynloop
//! ```
//!
//! With the shader NIR path (feature `mali-shader-nir`) `never` has no loop
//! left, as in Mesa's reference (`deqp_discard_dynloop_never`, byte-equal),
//! and `dynamic`'s opcodes are Mesa's once the cap's are left out.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use yakogl::shaderc::online::mali::isa;

/// The five cases (fixture `deqp_discard_dynloop_<name>`), each with
/// whether a discard stands in the loop (`never`'s `if (false) discard;` is
/// folded away).
const CASES: &[(&str, bool)] =
    &[("always", true), ("dynamic", true), ("never", false), ("texture", true), ("uniform", true)];

/// The cases with a Mesa reference, and its name. `never`'s is its own
/// fixture (Mesa folds the loop away), pinned in [`discard_in_loop`].
const REFERENCES: &[(&str, &str)] = &[
    ("always", "deqp_loops2_fs_disc_always"),
    ("dynamic", "deqp_loops2_fs_disc_dynamic"),
    ("never", "deqp_discard_dynloop_never"),
    ("texture", "deqp_loops2_fs_disc_texture"),
    ("uniform", "deqp_loops2_fs_disc_dyn"),
];

fn reference(name: &str) -> mali_ref::Reference {
    let r = REFERENCES.iter().find(|r| r.0 == name).unwrap_or_else(|| panic!("{name}: no reference"));
    mali_ref::Reference::load(r.1)
}

/// The referenced cases, each with whether its fragment instructions are
/// Mesa's but for the loop cap's. `dynamic` is not: its `0.0 < x + y` is an
/// `FADD.v2f16` and `FCMP_OR.v2f16.lt.m1 0x0, sum`, Mesa's one
/// `FCMP_OR.v2f16.lt.m1 -x, y` (the same mask in fp16). `texture` is not:
/// its look-up's branch is kept (it compiled so before this change, as
/// tests/mali_deqp_loops2.rs's `fs_disc_texture`).
const CAP_EQUAL: &[(&str, bool)] = &[("always", true), ("dynamic", false), ("texture", false), ("uniform", true)];

fn fixture(name: &str, ext: &str) -> String {
    let p = format!("{}/tools/mali/testdata/deqp_discard_dynloop_{name}.{ext}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

fn compile(name: &str) -> mali_ref::Pair {
    mali_ref::compile_pair(&fixture(name, "vert"), &fixture(name, "frag"))
        .unwrap_or_else(|e| panic!("{name}: refused: {e}"))
}

/// Each word's disassembly (an undecodable word its error).
fn text(words: &[u64]) -> Vec<String> {
    words
        .iter()
        .map(|&w| {
            let mut s = String::new();
            match isa::describe_word(w, &mut s) {
                Ok(()) => s,
                Err(e) => format!("{e:?}"),
            }
        })
        .collect()
}

/// The fragment words of a case's reference (region `fs.fragment`).
fn reference_fragment(name: &str) -> Vec<u64> {
    let json = reference(name).json;
    let at = json.find("\"fs.fragment\"").unwrap_or_else(|| panic!("{name}: no fs.fragment"));
    let rest = &json[at..];
    let from = rest.find("\"words\": [").expect("words") + "\"words\": [".len();
    let to = rest[from..].find(']').expect("words' end") + from;
    rest[from..to]
        .split(',')
        .map(|w| w.trim().trim_matches('"'))
        .filter(|w| !w.is_empty())
        .map(|w| u64::from_str_radix(w, 16).expect("a hex word"))
        .collect()
}

/// The opcode name of an instruction's text (up to its first modifier).
fn opcode(t: &str) -> &str {
    t.split(['.', ' ']).next().unwrap_or("")
}

/// The destination register of an instruction's text (`r1` of
/// `IADD_IMM.i32 r1, ..`), if it writes one.
fn dest(t: &str) -> Option<&str> {
    let d = t.split_whitespace().nth(1)?.trim_end_matches(',');
    d.starts_with('r').then_some(d)
}

/// Our fragment instructions without the loop cap's (the `#0x1000` start,
/// its `#0xFFFFFFFF` step, and its first compare with 0, which the head
/// test reads as its fourth operand, an `ICMP_OR` either way) and without
/// the zero words that pad the program.
fn without_cap(ours: &[String]) -> Vec<&str> {
    let cap = ours.iter().find(|t| t.contains("#0x1000")).and_then(|t| dest(t)).expect("a kept loop's cap");
    let cmp = ours.iter().position(|t| {
        t.starts_with("ICMP_OR") && t.split_whitespace().nth(2).map(|s| s.trim_end_matches([',', '^'])) == Some(cap)
    });
    let end = ours.iter().rposition(|t| opcode(t) != "NOP").map_or(0, |i| i + 1);
    ours[..end]
        .iter()
        .enumerate()
        .filter(|&(i, t)| !t.contains("#0x1000") && !t.contains("#0xFFFFFFFF") && Some(i) != cmp)
        .map(|(_, t)| t.as_str())
        .collect()
}

#[test]
fn compiled() {
    for (name, _) in CASES {
        compile(name);
    }
}

#[test]
fn references_are_the_fixtures() {
    for (name, _) in REFERENCES {
        let r = reference(name);
        assert_eq!(r.vs, fixture(name, "vert"), "{name}: the reference's vertex shader");
        assert_eq!(r.fs, fixture(name, "frag"), "{name}: the reference's fragment shader");
    }
}

/// The vertex regions (position and varying programs) are Mesa's words.
#[test]
fn vertex_matches() {
    for (name, _) in REFERENCES {
        let d = mali_ref::differences(&reference(name), &compile(name));
        let vs: Vec<&String> = d.iter().filter(|x| x.starts_with("vs.")).collect();
        assert!(vs.is_empty(), "{name}: {vs:#?}");
    }
}

/// The discard stands in the loop's body: between the back edge's target
/// and the back edge (`BRANCHZ.eq.reconverge 0x0, offset:-n`), and the
/// program can discard (an instruction carries the `.discard` flag).
#[test]
fn discard_in_loop() {
    for (name, discards) in CASES {
        if cfg!(mali_snir) && *name == "never" {
            /* no loop, as Mesa's: the whole pair is its reference's words */
            let d = mali_ref::differences(&reference(name), &compile(name));
            assert!(d.is_empty(), "{name}: {d:#?}");
            continue;
        }
        if *name == "never" && mali_ref::differences(&reference(name), &compile(name)).is_empty() {
            println!("{name}: byte-equal to its reference now (no loop, as Mesa's)");
            continue;
        }
        let t = text(&compile(name).fs.code);
        let back = t.iter().position(|x| x.starts_with("BRANCHZ") && x.contains("offset:-"));
        let back = back.unwrap_or_else(|| panic!("{name}: no back edge in {t:#?}"));
        let off: i64 = t[back].rsplit("offset:").next().and_then(|o| o.trim().parse().ok()).expect("an offset");
        let head = (back as i64 + 1 + off) as usize;
        let n = t[head..back].iter().filter(|x| x.starts_with("DISCARD")).count();
        assert_eq!(n, usize::from(*discards), "{name}: discards in the loop {head}..{back}: {t:#?}");
        assert_eq!(t.iter().filter(|x| x.starts_with("DISCARD")).count(), n, "{name}: a discard outside the loop");
        if *discards {
            assert!(t.iter().any(|x| x.contains(".discard")), "{name}: no `.discard` flag: {t:#?}");
        }
    }
}

/// [`CAP_EQUAL`]: our fragment's opcodes without the cap's against Mesa's
/// (without its leading `NOP.discard`, whose flag our first instruction
/// carries). A `true` row that differs fails; a `false` row that is Mesa's
/// now is printed, not a failure.
#[test]
fn cap_equal_pinned() {
    for (name, equal) in CAP_EQUAL {
        let ours = text(&compile(name).fs.code);
        let theirs = text(&reference_fragment(name));
        let a: Vec<&str> = without_cap(&ours).into_iter().map(opcode).collect();
        let b: Vec<&str> = theirs.iter().map(|t| opcode(t)).filter(|&o| o != "NOP").collect();
        let equal = *equal || (cfg!(mali_snir) && *name == "dynamic");
        if equal {
            assert_eq!(a, b, "{name}: ours, then Mesa's");
        } else if a == b {
            println!("{name}: Mesa's opcodes but for the loop cap's now; pin it `true` in CAP_EQUAL");
        }
    }
}
