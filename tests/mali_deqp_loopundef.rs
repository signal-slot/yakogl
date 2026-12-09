// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `shaders.indexing.vector_subscript.*_dynamic_loop_subscript_write_*`
//! shape of dEQP-GLES2: an uninitialised mediump vector `tmp` written at the
//! counter of a loop a run-time bound keeps (`tmp[i] = coords.x`), so its
//! lanes enter the loop undefined (plan #377 residue-from-index-4; the
//! references `tools/mali/testdata/deqp_loops_undef_*`, item ref-loopundef,
//! and the same programs among `deqp_idxloc_*` and `deqp_loops2_fs_idx_vec_*`).
//! Mesa's phi of such a lane takes an undef, which `nir_lower_undef_to_zero`
//! makes 0; the store is a `bcsel` per lane on the 32-bit mask of `i == c`,
//! and `nir_opt_vectorize` pairs two lanes' selects with the `vec2` of their
//! masks (`MKVEC.v2i16 r3, r3^.h0, r4^.h0`, `MUX.v2i16 r1, r1^, r0.h00,
//! r3^`). The fragment walk does the same since plan #377 `lower-loopundef`
//! (nir_fs.rs `walk_kept_loop`, `vectorize16`'s `phi_store`;
//! docs/notes/mali-deqp-loops.md section 16).
//!
//! Mesa keeps the loop, so the programs carry the pass counter the walk adds
//! (nir_fs.rs `loop_cap_limit`, a DELIBERATE deviation from Mesa): [`CAPPED`]
//! compares each fragment program with Mesa's words plus the cap's edits
//! ([`CapEdit`], the form of `src/shaderc/online/mali/tests.rs`'s), every
//! other word, region and fact byte for byte. [`DIFFERS`] compile with other
//! words; [`REFUSALS`] pins each refused pair's first refusal, without the
//! "Valhall: " prefix and the " is not lowered yet" suffix. The lowering that
//! lifts one moves its entry in the same commit; `references_listed` keeps
//! the tables and the directory in step.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_loopundef
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `MaliError::LoopMediump`.
const LOOP_MEDIUMP: &str =
    "a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the back edge)";

/// One change the kept-loop cap makes to a Mesa 26.2.1 fragment program, as
/// `src/shaderc/online/mali/tests.rs` `CapEdit`: positions are of the
/// result, the edits applied in order.
#[derive(Clone, Copy, Debug)]
enum CapEdit {
    /// A word of the cap inserted here: the pre-header's `IADD_IMM.i32
    /// .reconverge rc, 0x0, #0x1000`, the header's `IADD_IMM.i32 rc, rc^,
    /// #0xFFFFFFFF` and `ICMP_OR.s32.lt.m1 rs, rc, 0x0, 0x0`.
    Add(usize, u64),
    /// The reference's word here, rewritten: the counter's start taking the
    /// pre-header's `.reconverge`, the head test's third source `rs^`, a
    /// register the counter moved, a branch offset over the cap's words.
    Fix(usize, u64),
}

/// The words of the cap ([`CapEdit::Add`]), whatever their registers.
fn cap_word(w: u64) -> bool {
    let start = w & 0xffff_00ff_ffff_ffff == 0x5110_0000_0010_00c0;
    let step = w & 0xffff_00ff_ffff_ff00 == 0x0110_00ff_ffff_ff00;
    let stop = w & 0xffff_00ff_ffff_ff00 == 0x00f8_0004_80c0_c000;
    start || step || stop
}

/// The words of `json`'s `fs.fragment` region with `edits` applied, written
/// back into a copy of `json`.
fn capped_json(json: &str, edits: &[CapEdit]) -> String {
    let region = json.find("\"fs.fragment\"").expect("an fs.fragment region");
    let open = region + json[region..].find("\"words\": [").expect("its words") + "\"words\": [".len();
    let close = open + json[open..].find(']').expect("the end of its words");
    let mut words: Vec<u64> =
        json[open..close].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect();
    for &e in edits {
        match e {
            CapEdit::Add(at, w) => {
                assert!(cap_word(w), "{e:?}: {w:016x} is not a word of the loop cap");
                words.insert(at, w);
            }
            CapEdit::Fix(at, w) => {
                assert_ne!(words[at], w, "{e:?}: the reference already has the word");
                words[at] = w;
            }
        }
    }
    let list: Vec<String> = words.iter().map(|w| format!("\n    \"{w:016x}\"")).collect();
    format!("{}{}\n   {}", &json[..open], list.join(","), &json[close..])
}

/// Reference `name`'s pair is byte-equal to its expect.json with the cap's
/// `edits` on the fragment words.
fn assert_capped(name: &str, edits: &[CapEdit]) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let r = mali_ref::Reference { json: capped_json(&r.json, edits), ..r };
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from Mesa's words with the cap's:\n{}", d.join("\n"));
}

/// `vec2`'s `direct` read (`dot(tmp, vec2(1.0))`): the zero pair before the
/// loop (`IADD_IMM.i32 r1, 0x0, #0x0`), the two masks' `MKVEC.v2i16` and one
/// `MUX.v2i16` in it. The cap's three words follow the pre-header's start
/// and move every register after r2 up by one.
const VEC2_DIRECT: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
    CapEdit::Fix(7, 0x00f8c40280448402), // ICMP_OR.s32.ge.m1 r4, r2, u2.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u2.w0, 0x0)
    CapEdit::Fix(8, 0x501fc02000000744), // BRANCHZ.reconverge r4^.h0, offset:7 (Mesa: BRANCHZ.reconverge r3^.h0, offset:7)
    CapEdit::Fix(9, 0x00f0c40080c0c002), // ICMP_OR.u32.eq.m1 r4, r2, 0x0, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r3, r2, 0x0, 0x0)
    CapEdit::Fix(10, 0x00f0c5009cc0c402), // ICMP_OR.u32.eq.m1 r5, r2, 0x1000000.b3, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r4, r2, 0x1000000.b3, 0x0)
    CapEdit::Fix(11, 0x00a1c40000054544), // MKVEC.v2i16 r4, r4^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r3, r3^.h0, r4^.h0)
    CapEdit::Fix(12, 0x00b9c10122440041), // MUX.v2i16 r1, r1^, r0.h00, r4^ (Mesa: MUX.v2i16 r1, r1^, r0.h00, r3^)
    CapEdit::Fix(15, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-9)
];

/// `deqp_loops2_fs_idx_vec_direct_w`, the read-side twin (`res += coords[i]`
/// in the kept loop, `coords` written before it): a ladder of `MUX.v2i16`
/// on the counter's 32-bit masks, compiled since the walk takes an fp16
/// select on a 32-bit mask in a kept loop (`walk_nodes`' `Bcsel` arm).
const VEC4_READ_DIRECT: &[CapEdit] = &[
    CapEdit::Fix(6, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(7, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Add(8, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(9, 0x00f8c50480c0c004), // ICMP_OR.s32.lt.m1 r5, r4, 0x0, 0x0
    CapEdit::Fix(10, 0x00f8c50280458403), // ICMP_OR.s32.ge.m1 r5, r3, u2.w0, r5^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, u2.w0, 0x0)
    CapEdit::Fix(11, 0x501fc02000000945), // BRANCHZ.reconverge r5^.h0, offset:9 (Mesa: BRANCHZ.reconverge r4^.h0, offset:9)
    CapEdit::Fix(12, 0x00f8c5049cc0c803), // ICMP_OR.s32.lt.m1 r5, r3, 0x3020100.b3, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r4, r3, 0x3020100.b3, 0x0)
    CapEdit::Fix(13, 0x00b9c50130450101), // MUX.v2i16 r5, r1.h11, r1.h00, r5^.h00 (Mesa: MUX.v2i16 r4, r1.h11, r1.h00, r4^.h00)
    CapEdit::Fix(14, 0x00f8c6049cc0c403), // ICMP_OR.s32.lt.m1 r6, r3, 0x1000000.b3, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r5, r3, 0x1000000.b3, 0x0)
    CapEdit::Fix(15, 0x00b9c60130460000), // MUX.v2i16 r6, r0.h11, r0.h00, r6^.h00 (Mesa: MUX.v2i16 r5, r0.h11, r0.h00, r5^.h00)
    CapEdit::Fix(16, 0x00f8c70498c0c803), // ICMP_OR.s32.lt.m1 r7, r3, 0x3020100.b2, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r6, r3, 0x3020100.b2, 0x0)
    CapEdit::Fix(17, 0x00b9c50100474645), // MUX.v2i16 r5, r5^.h00, r6^.h00, r7^.h00 (Mesa: MUX.v2i16 r4, r4^.h00, r5^.h00, r6^.h00)
    CapEdit::Fix(18, 0x00a5c20000004542), // FADD.v2f16 r2, r2^.h00, r5^.h00 (Mesa: FADD.v2f16 r2, r2^.h00, r4^.h00)
    CapEdit::Fix(20, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
];

/// The references (full names) byte-equal to Mesa's words with the cap's
/// edits. `deqp_idxloc_fs_vec2_dl_static` is the same program as
/// `vec2_direct_fs` (its `static_subscript` read folds to the same `dot`).
const CAPPED: &[(&str, &[CapEdit])] = &[
    ("deqp_loops_undef_vec2_direct_fs", VEC2_DIRECT),
    ("deqp_idxloc_fs_vec2_dl_static", VEC2_DIRECT),
    ("deqp_loops2_fs_idx_vec_direct_w", VEC4_READ_DIRECT),
];

/// The references that compile to other words than Mesa's with the cap's.
/// A `vec4`'s two pairs: Mesa's program has the `z`/`w` pair's masks,
/// `MKVEC` and `MUX.v2i16` before the `x`/`y` pair's, ours the other way
/// round (each pair's own words are Mesa's with the counter's registers).
/// The three vertex references compile since plan #402 `lower-vsloop4`
/// (the vertex walk's kept loops): `vs.varying` carries the cap's three
/// words per kept loop over Mesa's (28 against 25, 39 against 36, 52
/// against 46 for `dldl`'s two loops), as `deqp_idxloc_vs_vec3_dl_component`.
const DIFFERS: &[&str] = &[
    "deqp_loops_undef_vec4_comp_fs",
    "deqp_loops2_fs_idx_vec_w_direct",
    "deqp_loops_undef_vec2_comp_vs",
    "deqp_loops_undef_vec4_direct_vs",
    "deqp_loops_undef_vec4_dldl_vs",
];

/// The `deqp_loops_undef_*` references still refused (without the prefix).
/// The fragment `dldl` one has a second kept loop (the read), step S6 of
/// docs/notes/mali-deqp-loops.md section 9.5.
const REFUSALS: &[(&str, &str)] = &[("vec3_dldl_fs", LOOP_MEDIUMP)];

#[test]
fn capped() {
    for (name, edits) in CAPPED {
        assert_capped(name, edits);
    }
}

#[test]
fn differences_pinned() {
    for name in DIFFERS {
        let r = mali_ref::Reference::load(name);
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        assert!(!mali_ref::differences(&r, &pair).is_empty(), "{name}: now byte-equal without the cap?");
    }
}

#[test]
fn refusals_pinned() {
    for (name, text) in REFUSALS {
        let r = mali_ref::Reference::load(&format!("deqp_loops_undef_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(_) => panic!("{name} now compiles: add its compare and drop its entry in REFUSALS"),
            Err(e) => assert_eq!(
                e.strip_prefix("Valhall: ").and_then(|e| e.strip_suffix(" is not lowered yet")),
                Some(*text),
                "{name}: the refusal moved: {e}"
            ),
        }
    }
}

/// Every `deqp_loops_undef_*` reference is in exactly one table.
#[test]
fn references_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".expect.json")?.strip_prefix("deqp_loops_undef_").map(String::from))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = CAPPED
        .iter()
        .map(|c| c.0)
        .chain(DIFFERS.iter().copied())
        .filter_map(|n| n.strip_prefix("deqp_loops_undef_").map(String::from))
        .chain(REFUSALS.iter().map(|r| r.0.to_string()))
        .collect();
    listed.sort();
    assert_eq!(listed, on_disk);
}
