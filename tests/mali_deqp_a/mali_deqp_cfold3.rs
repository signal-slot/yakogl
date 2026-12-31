// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cfold3_*` (plan #435, items
//! cfold3-refs and cfold3-design): the CONST_FOLD family of the T6 GLES2
//! host refusals, a constant product in a shape Mesa's algebraic rules move
//! or fold (`MaliError::ArithConstant`). The pairs are verbatim from the
//! `.qpa` (`tools/mali/testdata/deqp_shapes/cfold3_*`); every reference was
//! drawn with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610
//! drm-shim). `tests/mali_ref` does the compare.
//!
//! The design read groups the shapes by shared fix: G1 the mediump vector
//! index chains (`idx_*`; the vec4 ones with unrolled loops and static reads
//! are lowered, `vs_vchain16`), G2 the invariant highp chain (`inv_highp_loop2`),
//! G3 the two-lane `degrees` (`op_degrees_vec2`), G4 a dead negated-literal
//! chain (`rnd_basic_fs75`), G5 `-2.0 * a` of a mat3
//! (`fn_datatypes_mat3_vs`), G6 a constant mat3 minus a varying
//! (`mat_sub_const_mat3`).
//!
//! A reference the old walks (`mali-old-walks`) refuse is `#[ignore]`d there
//! (on the shader NIR path, the default, [`SNIR_LOWERED`] is byte-equal and
//! its tests run) and listed in
//! [`REFUSED`] with the gap that refused it when written (printed only);
//! `refusals_pinned` holds it to a gap's refusal or Mesa's words. The lowering step that lifts
//! one moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with
//! other words than Mesa's) in the same commit and drops its `#[ignore]`.
//! `references_parse` checks every file and the line of Mesa's disassembly
//! that decides each shape ([`MESA_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a mali_deqp_cfold3::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_cfold3_` prefix.
const LOWERED: &[&str] = &[
    /* G2: an invariant output's exact highp products are built as written
     * (`propagate_invariance` makes `value` precise), none folded and none
     * fused into the inexact sums (nir.rs `Nir::alu`'s `fmul(#a, fmul(b,
     * #c))` arm, `Nir::exact_medium`, `push_node`, `fuse`) */
    "inv_highp_loop2",
    /* G3: the mediump product of a two-lane local of a mediump attribute
     * is fp16, lane by lane (nir.rs `vs_fmul16_input_ok`) */
    "op_degrees_vec2",
    /* G1, the chains of a vec4 local with every loop unrolled and static
     * reads: each pass's product at fp16 on the narrowed pairs the chain
     * started from, a constant times a product with a constant folded,
     * the folded one first, the lanes joined by the pair they read
     * (nir/chain16.rs `vs_vchain16`). `coords = coords.yzwx * 0.5` over a
     * mat3's columns, and `coords = coords * 0.5` into a vec4 array */
    "idx_mat3_static_static",
    "idx_tmp_vec4_static_static",
    /* G6, plan #494 fix-fs-ffma2: a constant matrix plus or minus a highp
     * float, its columns summed: the zero lanes folded once the sums are
     * scalar, `fadd(a, fadd(a, b))` as `ffma(a, 2.0, b)` and `a + a + a + a`
     * as `fmul(a, 4.0)` (nir_fs/fold.rs `Fs::scalar_sums`) */
    "mat_sub_const_mat3",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// The references whose tests the old walks ignore, with the `MaliError` message that refused it
/// when written (printed only).
const REFUSED: &[(&str, &str)] = &[
    ("fn_datatypes_mat3_vs", TEXT_CPROD),
    ("idx_tmp_vec3_dyn_dyn", TEXT_CPROD),
    ("idx_varying_vec3_dyn_static", TEXT_CPROD),
    ("idx_vecsub_vec3_direct", TEXT_CPROD),
    /* past the negated-literal chain (glsl.rs `Tree::neg_chain`), the
     * link's varying offsets */
    ("rnd_basic_fs75", TEXT_VARYING_OFFSETS),
];

/// The references only the shader NIR path (`cfg(mali_snir)`, the default
/// Mali build) compiles byte-equal; on the old walks (`mali-old-walks`) their
/// tests are ignored.
const SNIR_LOWERED: &[&str] =
    &["fn_datatypes_mat3_vs", "idx_tmp_vec3_dyn_dyn", "idx_varying_vec3_dyn_static", "idx_vecsub_vec3_direct"];

const TEXT_VARYING_OFFSETS: &str =
    "online shaderc: a Mali link whose stages place a varying at different offsets is not lowered yet ('h')";

const TEXT_CPROD: &str = "Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant, a negation of a negation, a constant in a fused multiply-add) is not lowered yet";

/// Per reference: the region, one line of Mesa's disassembly that decides
/// the shape and how often it stands there.
const MESA_WORDS: &[(&str, &str, &str, usize)] = &[
    /* G5: `-2.0 * a` is `fadd(a, a)`, then its negation */
    ("fn_datatypes_mat3_vs", "vs.varying", "FADD.v2f16 r0, r0^.neg, 0x0.neg", 1),
    /* G1: the swizzled column's product by 0.5 at fp16, then `MKVEC` */
    ("idx_mat3_static_static", "vs.varying", "FMA.v2f16 r2, r0.h10, 0x38000000.h11, 0x0.neg", 1),
    /* G1: `(c * 0.5) * 0.5` is `0.25 * c`, the folded constant first */
    ("idx_tmp_vec3_dyn_dyn", "vs.varying", "FMA.v2f16 r4, 0x34000000.h11, r0, 0x0.neg", 1),
    ("idx_tmp_vec4_static_static", "vs.varying", "FMA.v2f16 r2, 0x34000000.h11, r0, r2^", 1),
    ("idx_varying_vec3_dyn_static", "vs.varying", "FMA.v2f16 r3, r2, 0x38000000.h11, 0x0.neg", 1),
    /* G1: the vector insert is a `MUX` with the FAU mask */
    ("idx_vecsub_vec3_direct", "vs.varying", "MUX.v2i16 r0, r0^.h00, r2^.h00, u5.w1", 1),
    /* G2: each `value *= 1.9` is kept, one product per pass */
    ("inv_highp_loop2", "vs.position", "FMA.f32 r4, r4^, u3.w0, 0x0.neg", 11),
    /* G6: `fadd(a, fadd(a, b))` of `-v` is `ffma(-v, 2.0, 1.0)` */
    ("mat_sub_const_mat3", "fs.fragment", "FMA.f32 r2, r0.neg, 0x40000000, 0x3F800000", 1),
    /* G3: one lane's product by `degrees`' factor, then the vec4 build */
    ("op_degrees_vec2", "vs.varying", "FMA.v2f16 r0, r0^.h00, u5.w1, 0x0.neg", 1),
    /* G4: the dead chain is gone, `h + -2.5` is left */
    ("rnd_basic_fs75", "fs.fragment", "FADD.v2f16.wait0126 r0, r0^.h00, u2.w0", 1),
];

/// `-2.0 * a` of a mat3 argument (`functions.datatypes.mat3_vertex`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap; pinned by refusals_pinned")]
fn fn_datatypes_mat3_vs() {
    mali_ref::assert_matches("deqp_cfold3_fn_datatypes_mat3_vs");
}

/// `coords = coords.yzwx * 0.5` over a mat3's columns
/// (`indexing.matrix_subscript.mat3_static_loop_write_static_read_vertex`).
#[test]
fn idx_mat3_static_static() {
    mali_ref::assert_matches("deqp_cfold3_idx_mat3_static_static");
}

/// The chain into a vec3 array, written and read at run-time indices
/// (`indexing.tmp_array.vec3_dynamic_loop_write_dynamic_read_vertex`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap; pinned by refusals_pinned")]
fn idx_tmp_vec3_dyn_dyn() {
    mali_ref::assert_matches("deqp_cfold3_idx_tmp_vec3_dyn_dyn");
}

/// The chain into a vec4 array in a static loop
/// (`indexing.tmp_array.vec4_static_loop_write_static_read_vertex`).
#[test]
fn idx_tmp_vec4_static_static() {
    mali_ref::assert_matches("deqp_cfold3_idx_tmp_vec4_static_static");
}

/// The chain written to a varying vec3 array
/// (`indexing.varying_array.vec3_dynamic_loop_write_static_read`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap; pinned by refusals_pinned")]
fn idx_varying_vec3_dyn_static() {
    mali_ref::assert_matches("deqp_cfold3_idx_varying_vec3_dyn_static");
}

/// The chain's lanes written by subscript into a vec3
/// (`indexing.vector_subscript.vec3_static_loop_subscript_write_direct_read_vertex`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap; pinned by refusals_pinned")]
fn idx_vecsub_vec3_direct() {
    mali_ref::assert_matches("deqp_cfold3_idx_vecsub_vec3_direct");
}

/// `value *= 1.9` 14 times under `invariant gl_Position`, a mediump
/// varying beside it (`invariance.highp.loop_2`).
#[test]
fn inv_highp_loop2() {
    mali_ref::assert_matches("deqp_cfold3_inv_highp_loop2");
}

/// A constant mat3 minus a highp float
/// (`matrix.sub.const_highp_mat3_float_fragment`).
#[test]
fn mat_sub_const_mat3() {
    mali_ref::assert_matches("deqp_cfold3_mat_sub_const_mat3");
}

/// `degrees(in0) * 0.04 + 0.50` of a mediump vec2 through a vec4 build
/// (`operator.angle_and_trigonometry.degrees.mediump_vec2_vertex`).
#[test]
fn op_degrees_vec2() {
    mali_ref::assert_matches("deqp_cfold3_op_degrees_vec2");
}

/// A random expression with a dead chain of negated literals
/// (`random.basic_expression.fragment.75`).
#[test]
fn rnd_basic_fs75() {
    mali_ref::assert_matches("deqp_cfold3_rnd_basic_fs75");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_cfold3_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    v.sort();
    v
}

/// The text of `region` in an expect.json (up to the next region), or None.
fn region(json: &str, region: &str) -> Option<String> {
    let at = json.find(&format!("\"{region}\": {{"))?;
    let rest = &json[at + 1..];
    let end = rest.find("\n  \"").unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

/// The number of 64-bit words of a region's `words` list; a word that is
/// not 16 hex digits is an error.
fn region_words(text: &str) -> Result<usize, String> {
    let words = match text.find("\"words\": [") {
        Some(w) => &text[w + "\"words\": [".len()..],
        None => return Err("no words".to_string()),
    };
    let list = &words[..words.find(']').unwrap_or(0)];
    let mut n = 0;
    for w in list.split(',').map(|w| w.trim().trim_matches('"')).filter(|w| !w.is_empty()) {
        if w.len() != 16 || !w.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("{w:?} is not a 64-bit hex word"));
        }
        n += 1;
    }
    Ok(n)
}

/// Every reference on disk parses: both shaders are there and not empty,
/// the trace is the reference's own, `vs.position` and `fs.fragment` have
/// 64-bit hex words, and the line [`MESA_WORDS`] names stands in its region
/// as often as it says.
#[test]
fn references_parse() {
    let names = on_disk();
    let mut listed: Vec<&str> = MESA_WORDS.iter().map(|(n, ..)| *n).collect();
    listed.sort_unstable();
    assert_eq!(names, listed, "MESA_WORDS does not list every deqp_cfold3_* reference");
    let mut bad = Vec::new();
    for (name, reg, line, count) in MESA_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_cfold3_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_cfold3_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_cfold3_{name}.trace"));
        }
        for want in ["vs.position", "fs.fragment"] {
            match region(&r.json, want).map(|t| region_words(&t)) {
                None => bad.push(format!("{name}: no {want}")),
                Some(Err(e)) => bad.push(format!("{name}: {want}: {e}")),
                Some(Ok(0)) => bad.push(format!("{name}: {want} has no words")),
                Some(Ok(_)) => {}
            }
        }
        match region(&r.json, reg) {
            None => bad.push(format!("{name}: no {reg}")),
            Some(t) => {
                let n = t.matches(&format!("\"{line}\"")).count();
                if n != *count {
                    bad.push(format!("{name}: {reg} has {line:?} {n} times, MESA_WORDS says {count}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Each reference of [`REFUSED`] is refused as a gap or compiles to Mesa's
/// words, each of [`DIFFERS`] may compile to other words too
/// (`mali_ref::unlowered_change`, the text printed), each of [`LOWERED`] is
/// byte-equal, and the three
/// lists cover every `deqp_cfold3_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_cfold3_* reference has no outcome here");
    let mut changed = Vec::new();
    let snir = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    /* a refused reference is a gap's: refused as one, or compiling (printed) */
    for (name, refused) in REFUSED.iter().filter(|(n, _)| !snir.contains(n)) {
        let name = format!("deqp_cfold3_{name}");
        changed.extend(mali_ref::unlowered_change(&name, &mali_ref::outcome(&name), mali_ref::Product::Equal, refused));
    }
    for name in DIFFERS {
        let name = format!("deqp_cfold3_{name}");
        changed.extend(mali_ref::unlowered_change(&name, &mali_ref::outcome(&name), mali_ref::Product::Differs, ""));
    }
    for name in LOWERED.iter().chain(snir) {
        let r = mali_ref::Reference::load(&format!("deqp_cfold3_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = mali_ref::differences(&r, &pair);
                if !d.is_empty() {
                    changed.push(format!("{name}: no longer byte-equal: {}", d[0]));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
