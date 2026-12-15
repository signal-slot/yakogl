// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cfold4_*` (plan #435 item
//! cfold4-refs; plan #494 item fix-idx1-chain16): twelve more shapes of
//! the CONST_FOLD family of the GLES2 host refusals (`MaliError::ArithConstant`),
//! eight of them the `shaders.indexing` vertex chains `coords = coords *
//! 0.5` and `coords = coords.yzwx * 0.5` of a mediump vector local in a
//! loop. The pairs are verbatim from the `.qpa`
//! (`tools/mali/testdata/deqp_shapes/cfold4_*`); every reference was drawn
//! with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610
//! drm-shim). `tests/mali_ref` does the compare.
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts
//! one moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with
//! other words than Mesa's) in the same commit and drops its `#[ignore]`.
//! [`VS_LOWERED`] names the ones of [`DIFFERS`] whose vertex regions are
//! Mesa's. `references_parse` checks every file and the line of Mesa's
//! disassembly that decides each shape ([`MESA_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cfold4
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_cfold4_` prefix.
const LOWERED: &[&str] = &[
    /* the vector chain at fp16, each pass's constants folded, the folded
     * one first (nir/chain16.rs `vs_chain16v`); a matrix column read at a
     * run-time index is Mesa's bisection of fp16 pairs (`vs_chain16v_read`),
     * a lane write at the unrolled counter a pair's select on the constant
     * mask (`vs_chain16v_select`) */
    "idx_mat4_static_dyn",
    "idx_tmp_vec4_dyn_staticloop",
    "idx_vecsub_vec2_component",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[
    /* the chain is Mesa's, but the read loop with a run-time bound is a
     * kept loop with the walk's pass cap where Mesa unrolls it by the
     * array's size into guarded selects (the vertex counter-indexed loops,
     * plan #494 design-vsloop) */
    "idx_mat2_dyn_dynloop",
    "idx_tmp_vec2_static_dynloop",
    /* the read loop is kept in Mesa too, but with the walk's pass cap, and
     * Mesa joins the products of z by 0.25 and of w by 0.125 into one
     * product of the pair (`FMA.v2f16 r1, u6.w1, r1^, 0x0.neg`) */
    "idx_vecsub_vec4_dynloop_sub",
    /* the vertex regions are Mesa's ([`VS_LOWERED`]); the fragment shader's
     * read of the varying array is not (plan #494 IDX-3) */
    "idx_varying_vec4_dyn_staticloop",
    /* an invariant highp `1.0e14 * (..)` squared and divided twice: the
     * FAU word of the folded constant differs (not of this chain) */
    "inv_highp_cse2",
];

/// The references of [`DIFFERS`] whose vertex regions (words, FAU words
/// and facts) are Mesa's: only the fragment program differs.
const VS_LOWERED: &[&str] = &["idx_varying_vec4_dyn_staticloop"];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] = &[
    ("fn_datatypes_mat2_fs", TEXT_CPROD),
    /* the vertex chain compiles; the fragment shader's `res += var[i]` loop
     * with a run-time bound is refused first (plan #494 IDX-3 and the
     * fragment loops) */
    ("idx_varying_vec2_static_dynloop", TEXT_ARITH),
    ("mat_add_const_mat4", TEXT_CPROD),
    ("op_radians_float", TEXT_CPROD),
];

const TEXT_CPROD: &str = "Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant, a negation of a negation, a constant in a fused multiply-add) is not lowered yet";
const TEXT_ARITH: &str =
    "Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet";

/// Per reference: the region, one line of Mesa's disassembly that decides
/// the shape and how often it stands there.
const MESA_WORDS: &[(&str, &str, &str, usize)] = &[
    /* `-2.0 * a` of a mat2 argument, fused with the negated constant */
    ("fn_datatypes_mat2_fs", "fs.fragment", "FMA.v2f16 r0, 0x40000000.neg.h11, r0^, u2.w0.neg", 1),
    /* the swizzled column's product by 0.5 at fp16 */
    ("idx_mat2_dyn_dynloop", "vs.varying", "FMA.v2f16 r2, r0.h10, 0x38000000.h11, 0x0.neg", 1),
    /* the third pass: (0.125, 0.125) times the swizzled pair */
    ("idx_mat4_static_dyn", "vs.varying", "FMA.v2f16 r6, u7.w1, r1.h10, 0x0.neg", 1),
    /* `(c * 0.5) * 0.5` is `0.25 * c`, the folded constant first */
    ("idx_tmp_vec2_static_dynloop", "vs.varying", "FMA.v2f16 r2, 0x34000000.h11, r0, r1", 1),
    ("idx_tmp_vec4_dyn_staticloop", "vs.varying", "FMA.v2f16 r2, 0x34000000.h11, r0, r2^", 1),
    ("idx_varying_vec2_static_dynloop", "vs.varying", "FMA.v2f16 r1, 0x34000000.h11, r0, 0x0.neg", 1),
    ("idx_varying_vec4_dyn_staticloop", "vs.varying", "FMA.v2f16 r6, 0x34000000.h11, r2, 0x0.neg", 1),
    /* the lane write is a `MUX` with the FAU mask */
    ("idx_vecsub_vec2_component", "vs.varying", "MUX.v2i16 r0, r0^.h00, r1^.h00, u5.w1", 1),
    /* z by 0.25 and w by 0.125, one product of the pair */
    ("idx_vecsub_vec4_dynloop_sub", "vs.varying", "FMA.v2f16 r1, u6.w1, r1^, 0x0.neg", 1),
    /* invariant gl_Position: `c / 1e14 / 1e14` stays two products */
    ("inv_highp_cse2", "vs.position", "FMA.f32 r4, r4^, u3.w1, 0x0.neg", 2),
    /* `a + a` of the matrix's lane fused with the constant */
    ("mat_add_const_mat4", "fs.fragment", "FMA.f32 r0, r0^, 0x40000000, r0^", 1),
    /* `radians` of a mediump attribute's lane at fp16 */
    ("op_radians_float", "vs.varying", "FMA.v2f16 r0, r0^.h00, u5.w1, 0x0.neg", 1),
];

/// `-2.0 * a` of a mat2 argument (`functions.datatypes.mat2_fragment`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn fn_datatypes_mat2_fs() {
    mali_ref::assert_matches("deqp_cfold4_fn_datatypes_mat2_fs");
}

/// `coords.yzwx * 0.5` over a mat2's columns in a run-time loop, read in
/// another (`indexing.matrix_subscript.mat2_dynamic_write_dynamic_loop_read_vertex`).
#[test]
#[ignore = "compiles with other words (DIFFERS); pinned by refusals_pinned"]
fn idx_mat2_dyn_dynloop() {
    mali_ref::assert_matches("deqp_cfold4_idx_mat2_dyn_dynloop");
}

/// The chain over a mat4's columns, read at run-time indices
/// (`indexing.matrix_subscript.mat4_static_write_dynamic_read_vertex`).
#[test]
fn idx_mat4_static_dyn() {
    mali_ref::assert_matches("deqp_cfold4_idx_mat4_static_dyn");
}

/// The chain into a vec2 array, read in a run-time loop
/// (`indexing.tmp_array.vec2_static_write_dynamic_loop_read_vertex`).
#[test]
#[ignore = "compiles with other words (DIFFERS); pinned by refusals_pinned"]
fn idx_tmp_vec2_static_dynloop() {
    mali_ref::assert_matches("deqp_cfold4_idx_tmp_vec2_static_dynloop");
}

/// The chain into a vec4 array in a run-time loop, read in a static one
/// (`indexing.tmp_array.vec4_dynamic_write_static_loop_read_vertex`).
#[test]
fn idx_tmp_vec4_dyn_staticloop() {
    mali_ref::assert_matches("deqp_cfold4_idx_tmp_vec4_dyn_staticloop");
}

/// The chain written to a varying vec2 array, read in a run-time loop of
/// the fragment shader (`indexing.varying_array.vec2_static_write_dynamic_loop_read`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn idx_varying_vec2_static_dynloop() {
    mali_ref::assert_matches("deqp_cfold4_idx_varying_vec2_static_dynloop");
}

/// The chain written to a varying vec4 array in a run-time loop
/// (`indexing.varying_array.vec4_dynamic_write_static_loop_read`).
#[test]
#[ignore = "the fragment shader differs (DIFFERS); its vertex regions are pinned by vertex_regions_lowered"]
fn idx_varying_vec4_dyn_staticloop() {
    mali_ref::assert_matches("deqp_cfold4_idx_varying_vec4_dyn_staticloop");
}

/// The chain's lanes written by subscript into a vec2
/// (`indexing.vector_subscript.vec2_static_loop_subscript_write_component_read_vertex`).
#[test]
fn idx_vecsub_vec2_component() {
    mali_ref::assert_matches("deqp_cfold4_idx_vecsub_vec2_component");
}

/// The chain's lanes written by subscript into a vec4, read in a run-time
/// loop (`indexing.vector_subscript.vec4_static_loop_subscript_write_dynamic_loop_subscript_read_vertex`).
#[test]
#[ignore = "compiles with other words (DIFFERS); pinned by refusals_pinned"]
fn idx_vecsub_vec4_dynloop_sub() {
    mali_ref::assert_matches("deqp_cfold4_idx_vecsub_vec4_dynloop_sub");
}

/// `1.0e14 * (..)` squared and divided by 1.0e14 twice under `invariant
/// gl_Position` (`invariance.highp.common_subexpression_2`).
#[test]
#[ignore = "compiles with other words (DIFFERS); pinned by refusals_pinned"]
fn inv_highp_cse2() {
    mali_ref::assert_matches("deqp_cfold4_inv_highp_cse2");
}

/// A constant mat4 plus a highp float (`matrix.add.const_highp_mat4_float_fragment`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mat_add_const_mat4() {
    mali_ref::assert_matches("deqp_cfold4_mat_add_const_mat4");
}

/// `radians(in0) * .. + 0.50` of a mediump float
/// (`operator.angle_and_trigonometry.radians.mediump_float_vertex`).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn op_radians_float() {
    mali_ref::assert_matches("deqp_cfold4_op_radians_float");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_cfold4_")?.strip_suffix(".expect.json").map(str::to_string))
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
    assert_eq!(names, listed, "MESA_WORDS does not list every deqp_cfold4_* reference");
    let mut bad = Vec::new();
    for (name, reg, line, count) in MESA_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_cfold4_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_cfold4_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_cfold4_{name}.trace"));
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

/// Each of [`VS_LOWERED`] compiles and its vertex regions are byte-equal
/// to the reference's (the words, the FAU words and the facts).
#[test]
fn vertex_regions_lowered() {
    let mut bad = Vec::new();
    for name in VS_LOWERED {
        let r = mali_ref::Reference::load(&format!("deqp_cfold4_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                for d in mali_ref::differences(&r, &pair) {
                    if !d.starts_with("fs") {
                        bad.push(format!("{name}: {d}"));
                    }
                }
            }
            Err(e) => bad.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Each refused reference is refused with exactly its text in [`REFUSED`]
/// (the whole `MaliError` message, not a substring), each of [`DIFFERS`]
/// compiles and differs, each of [`LOWERED`] is byte-equal, and the three
/// lists cover every `deqp_cfold4_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_cfold4_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_cfold4_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let to = if mali_ref::differences(&r, &pair).is_empty() { "LOWERED" } else { "DIFFERS" };
                changed.push(format!("{name}: now compiles; move it to {to}"));
            }
            Err(e) => {
                if e != *refused {
                    changed.push(format!("{name}: the refusal changed to {e:?}"));
                }
            }
        }
    }
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_cfold4_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                if mali_ref::differences(&r, &pair).is_empty() {
                    changed.push(format!("{name}: now byte-equal; move it to LOWERED"));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    for name in LOWERED {
        let r = mali_ref::Reference::load(&format!("deqp_cfold4_{name}"));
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
