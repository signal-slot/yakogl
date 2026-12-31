// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_vscprod_*` (plan #387, item
//! vsconstprod-design, `docs/notes/mali-vscprod-lowering.md`): the vertex
//! shaders that the constant-product refusal (`MaliError::ArithConstant`)
//! stops at `Nir::alu`'s `is_const_product` guard ("a constant times a
//! product with a constant", constprod step K3). That guard is the first
//! refusal of 173 of the 249 dEQP-GLES2 cases whose first refusal at the tip
//! is this text in a vertex shader (HOST-ONLY measure of the Verdin iMX95
//! run's refused cases). The pairs are verbatim from the `.qpa` of
//! `tools/mali/deqp-host-measure.sh`; every reference was drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`). `tests/mali_ref` does the compare.
//!
//! A reference the old walks refuse or compile to other words has its test
//! `#[ignore]`d on them. `contract` checks every
//! `deqp_vscprod_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] keeps compiling, and every
//! other one compiles or is refused as a gap, never a back-end defect or a
//! panic. The lowering step that lifts one moves it to [`LOWERED`] or
//! [`DIFFERS`], drops its `#[ignore]` and updates the note. `references_parse`
//! checks every file and the word the note quotes for each form
//! ([`MESA_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_nir mali_deqp_vscprod::
//! ```
//!
//! The `deqp_vscprod16_*` references are vertex trees Mesa builds as fp16
//! vectors (a mediump product beside a constant product, a highp product of
//! a 16-bit value: the cases the fold of `fmul(#a, fmul(b, #c))` refuses in
//! a shader with a mediump tree, nir/alu_sized.rs). The old walks build no
//! such tree, and no new shape goes into them (issue #11251): the shader NIR
//! path (feature `mali-shader-nir`) is where they compile. [`SNIR_LOWERED`]
//! holds the references it makes byte-equal and the old walks do not,
//! checked on that path (the default build, and the feature);
//! [`LOWERED16`] the ones the old walks already make byte-equal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_deqp_nir mali_deqp_vscprod::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_vscprod_` prefix.
const LOWERED: &[&str] = &[
    /* form F3, `fmul(#a, fmul(b, #c))` folded at fp32 in a shader with no
     * 16-bit tree and no invariant output (plan #367 lower-train-3 step 2,
     * `Nir::medium_build`) */
    "attrib_mat4",
    /* step VC1 (plan #387 mali-train-5b), form F2: the product a vector
     * build or a conversion separates from the next one is kept. The
     * mediump `degrees` is fp16 on the attribute's narrowed lanes (nir.rs
     * `vs_fmul16_input`); the highp `radians` is narrowed where the
     * mediump local takes it (`vs_stored_sum`) */
    "degrees_mediump_vec3",
    "radians_highp_float",
    /* step VC1, form F4: the products of an invariant output's exact
     * arithmetic are kept, fp16 on the attribute's narrowed pairs */
    "inv_loop0_mediump",
    /* `coords = coords * 0.5` of a scalar mediump local at fp16, each
     * pass's constants folded, the folded one first (nir.rs `vs_chain16`;
     * docs/notes/mali-deqp-constop.md section 17) */
    "idx_tmp_float_static",
    /* the vector chain `coords = coords.yzwx * 0.5` at fp16 on the
     * narrowed pairs (nir/chain16.rs `vs_vchain16`, fix-idx1-chain16) */
    "idx_matrix_mat2_static",
    "idx_tmp_vec4_staticloop",
    "idx_varying_vec2_static",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Per reference: the region, one line of Mesa's disassembly that decides
/// the form (section 2 of the note) and how often it stands there.
const MESA_WORDS: &[(&str, &str, &str, usize)] = &[
    /* `(p.xy + p.zz) / 2.0` of halves: the two 0.5s meet as 0.25, first */
    ("attrib_mat4", "vs.varying", "FMA.f32 r0, 0x34000000.h1, r0^, 0x0.neg", 1),
    /* degrees() then `* 0.04 + 0.50` through a vec4 build: both kept */
    ("degrees_mediump_vec3", "vs.varying", "FMA.v2f16 r1, r1^, u6.w0, 0x38000000.h11", 1),
    /* the second iteration's product is dead: one product left */
    ("idx_matrix_mat2_static", "vs.varying", "FMA.v2f16 r2, r0.h10, 0x38000000.h11, 0x0.neg", 1),
    /* `(c * 0.5) * 0.5` is `0.25 * c`, the folded constant first */
    ("idx_tmp_float_static", "vs.varying", "FMA.v2f16 r1, 0x34000000.h11, r0.h00, r1^.h00", 1),
    ("idx_tmp_vec3_dynwrite", "vs.varying", "FMA.v2f16 r2, 0x34000000.h11, r0, r2^", 1),
    ("idx_tmp_vec4_staticloop", "vs.varying", "FMA.v2f16 r2, 0x34000000.h11, r0, r2^", 1),
    ("idx_varying_vec2_static", "vs.varying", "FMA.v2f16 r1, 0x34000000.h11, r0, 0x0.neg", 1),
    /* the folded pair (0.25, 0.125) as one FAU word, 30003400 */
    ("idx_vector_vec4_static", "vs.varying", "FMA.v2f16 r1, u6.w0, r1^, 0x0.neg", 1),
    /* invariant gl_Position: `c / 1e2 / 1e2` stays two products by 0.01 */
    ("inv_cse2_mediump", "vs.position", "FMA.v2f16 r2, r2^, u3.w1, 0x0.neg", 2),
    /* invariant gl_Position: `value *= 1.9` stays one product per iteration */
    ("inv_loop0_mediump", "vs.position", "FMA.v2f16 r2, r2^, u3.w0, 0x0.neg", 12),
    ("inv_loop3_lowp", "vs.position", "FMA.v2f16 r3, r3^, u3.w0, 0x0.neg", 3),
    /* radians() at fp32, narrowed, then `* 25.0 + 0.50`: both kept */
    ("radians_highp_float", "vs.varying", "FMA.v2f16 r0, r0^, u6.w0, 0x38000000.h11", 1),
    /* `r * -1.0 * -1.0 * 0.75 ... * -1.0` of `j.z`: the folded `r * 2.0`,
     * the late `fadd(b, b)`, then its negation */
    ("rnd_comb0", "vs.varying", "FADD.f32 r0, r0^, r0^", 1),
    ("rnd_expr24", "vs.varying", "FMA.f32 r0, r0^, 0x38000000.h1, r2^", 1),
    ("rnd_sconv4", "vs.varying", "FMA.v2f16 r1, u7.w1, r2^, r1^", 1),
];

/// `vec4(a_value[1] / 10.0 + 1.0) / 2.0` and its halves summed and halved
/// (`default_vertex_attrib.mat4.vertex_attrib_1f`).
#[test]
fn attrib_mat4() {
    mali_ref::assert_matches("deqp_vscprod_attrib_mat4");
}

/// `degrees(in0) * 0.04 + 0.50` of a mediump vec3
/// (`operator.angle_and_trigonometry.degrees.mediump_vec3_vertex`).
#[test]
fn degrees_mediump_vec3() {
    mali_ref::assert_matches("deqp_vscprod_degrees_mediump_vec3");
}

/// `coords = coords.yzwx * 0.5` over a mat2's two columns
/// (`indexing.matrix_subscript.mat2_static_loop_write_static_read_vertex`).
#[test]
fn idx_matrix_mat2_static() {
    mali_ref::assert_matches("deqp_vscprod_idx_matrix_mat2_static");
}

/// `coords = coords * 0.5` written to a float[4] in a static loop
/// (`indexing.tmp_array.float_static_loop_write_static_read_vertex`).
#[test]
fn idx_tmp_float_static() {
    mali_ref::assert_matches("deqp_vscprod_idx_tmp_float_static");
}

/// The same chain in a loop bounded by a uniform
/// (`indexing.tmp_array.vec3_dynamic_loop_write_static_read_vertex`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn idx_tmp_vec3_dynwrite() {
    mali_ref::assert_matches("deqp_vscprod_idx_tmp_vec3_dynwrite");
}

/// The chain over vec4 elements, read back in a static loop
/// (`indexing.tmp_array.vec4_static_loop_write_static_loop_read_vertex`).
#[test]
fn idx_tmp_vec4_staticloop() {
    mali_ref::assert_matches("deqp_vscprod_idx_tmp_vec4_staticloop");
}

/// The chain written to a varying vec2 array
/// (`indexing.varying_array.vec2_static_loop_write_static_read`).
#[test]
fn idx_varying_vec2_static() {
    mali_ref::assert_matches("deqp_vscprod_idx_varying_vec2_static");
}

/// `tmp[i] = coords.x; coords = coords.yzwx * 0.5` into a vec4
/// (`indexing.vector_subscript.vec4_static_loop_subscript_write_direct_read_vertex`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles with other words than Mesa's")]
fn idx_vector_vec4_static() {
    mali_ref::assert_matches("deqp_vscprod_idx_vector_vec4_static");
}

/// `1.0e2 * (x + y)`, squared, `/ 1.0e2 / 1.0e2`, under `invariant
/// gl_Position` (`invariance.mediump.common_subexpression_2`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn inv_cse2_mediump() {
    mali_ref::assert_matches("deqp_vscprod_inv_cse2_mediump");
}

/// `value *= 1.9` 13 times under `invariant gl_Position`
/// (`invariance.mediump.loop_0`).
#[test]
fn inv_loop0_mediump() {
    mali_ref::assert_matches("deqp_vscprod_inv_loop0_mediump");
}

/// `value *= 1.1` 6 times, lowp, summed into gl_Position
/// (`invariance.lowp.loop_3`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn inv_loop3_lowp() {
    mali_ref::assert_matches("deqp_vscprod_inv_loop3_lowp");
}

/// `radians(in0) * 25.0 + 0.50` of a highp float
/// (`operator.angle_and_trigonometry.radians.highp_float_vertex`).
#[test]
fn radians_highp_float() {
    mali_ref::assert_matches("deqp_vscprod_radians_highp_float");
}

/// Highp products of constant vectors beside mediump varyings, past the
/// vertex fold refused in the fragment shader
/// (`random.basic_expression.combined.0`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn rnd_comb0() {
    mali_ref::assert_matches("deqp_vscprod_rnd_comb0");
}

/// A random expression with products of constant vectors
/// (`random.basic_expression.vertex.24`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn rnd_expr24() {
    mali_ref::assert_matches("deqp_vscprod_rnd_expr24");
}

/// A random scalar-conversion shader with products of constant vectors
/// (`random.scalar_conversion.vertex.4`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn rnd_sconv4() {
    mali_ref::assert_matches("deqp_vscprod_rnd_sconv4");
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
    let mut bad = Vec::new();
    for (name, reg, line, count) in MESA_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_vscprod_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_vscprod_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_vscprod_{name}.trace"));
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

/// The contract of every `deqp_vscprod_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_vscprod_", LOWERED, DIFFERS);
}

/// The references the shader NIR path makes byte-equal (the default build,
/// and feature `mali-shader-nir`) and the old walks do not: they refuse each
/// one, or compile it to other words.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &[
    "deqp_vscprod_idx_tmp_vec3_dynwrite",
    "deqp_vscprod_idx_vector_vec4_static",
    "deqp_vscprod_inv_cse2_mediump",
    "deqp_vscprod_inv_loop3_lowp",
    "deqp_vscprod_rnd_comb0",
    /* `f16(i * 0.75) * -0.75` as `FMA.v2f16` after an `MKVEC.v2i16` of a
     * constant half and the narrowed lane (random.scalar_conversion.vertex.4) */
    "deqp_vscprod_rnd_sconv4",
    /* `f2f32(0.75 * d) * -1.5`, `d` a mediump uniform
     * (random.basic_expression.vertex.24) */
    "deqp_vscprod_rnd_expr24",
    /* random.basic_expression.combined.37 */
    "deqp_vscprod16_rnd_comb37",
    /* random.basic_expression.vertex.78 */
    "deqp_vscprod16_rnd_expr78",
];

/// Each of [`SNIR_LOWERED`] is byte-equal to Mesa's on the shader NIR path.
#[cfg(mali_snir)]
#[test]
fn shader_nir_path() {
    for name in SNIR_LOWERED {
        mali_ref::assert_matches(name);
    }
}

/// The `deqp_vscprod16_*` references the old walks make byte-equal: the
/// mediump scalar `degrees`/`radians` of a vertex attribute
/// (operator.angle_and_trigonometry.{degrees,radians}.mediump_float_vertex),
/// which sf-vs-cprod16 still found refused at this fold and which compile now.
const LOWERED16: &[&str] = &["degrees_mediump_float", "radians_mediump_float"];

/// The contract of every `deqp_vscprod16_*` reference
/// (`mali_ref::assert_contract`): each of [`LOWERED16`] stays byte-equal,
/// every other one is refused as a gap or compiles, never a defect.
#[test]
fn contract16() {
    mali_ref::assert_contract("deqp_vscprod16_", LOWERED16, &[]);
}
