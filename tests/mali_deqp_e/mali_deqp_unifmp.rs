// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_unifmp_*` (plan #387, item
//! unifmp-design; `docs/notes/mali-unifmp-lowering.md`): the mediump
//! fragment-shader uniform refusal (`MaliError::FsUniform`), 472 console
//! lines of the Verdin iMX95 (Mali-G310) dEQP-GLES2 tree. Each pair is a
//! program of a case that refuses with this text first at the tip 8133663c
//! (HOST-ONLY, `tools/mali/deqp-host-measure.sh`), at one of the refusal
//! sites that no earlier reference (`deqp_fsunif*`, `deqp_unif2_fs_*`,
//! `deqp_uniarray_api_float`, `deqp_misc2_invariant_cse`,
//! `deqp_intval3_rsg_swizzle12_fs`, the linkage struct references) draws, or
//! a matrix or random-expression form of a site they draw in another form.
//! Every reference was drawn with `tools/mali/deqp_ref.sh --instrument shim`
//! (Mesa 26.2.1's G610 drm-shim, `--uniform-values`; `struct_sampler` with
//! `--zero-uniforms`, a struct with a sampler member). The G310's words are
//! the G610's (`docs/notes/mali-g310-vs-g610.md`).
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_unifmp_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other words
//! than Mesa's) keeps compiling, and every other one compiles or is refused as
//! a gap, never a back-end defect or a panic. The lowering step that lifts one
//! moves it to [`LOWERED`] or [`DIFFERS`] in the same commit, drops its
//! `#[ignore]` and updates the note. `references_parse` checks every file and
//! the fragment word count the note quotes ([`FS_WORDS`]).
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default build)
//! [`SNIR_LOWERED`] are byte-equal too and their tests run; the refusals,
//! differences and ignored tests described here and below are the old
//! walks'.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_unifmp::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_unifmp_` prefix.
/// `rsg_sconv12` since plan #377 spike-uniform-rest3: two float uniforms'
/// halves of two words as one `MKVEC.v2i16` (nir_fs.rs `vectorise`).
/// `interaction_16` since plan #387 mali-train-3a (unifmp U2): one uniform
/// half beside a varying's or a computed lane as a word of the colour
/// (nir_fs.rs `vectorise`).
/// `interaction_88` since plan #377 spike-fsunif-mp: one int uniform's
/// float in both halves of a colour word (nir_fs.rs `Leaf::IntSplat`).
const LOWERED: &[&str] = &[
    "rsg_sconv12",
    "interaction_16",
    "interaction_88",
    /* plan #387 mali-train-5a, step IR-R1: a sum's lanes pair only on one
     * aligned pair of each vector they read, an unread lane's partner is one
     * lane (nir_fs.rs `vector_mates`): the column sums of two uniform matrices */
    "mat4_sub_mat4",
    /* plan #387 mali-train-fsunires, step FR1: one uniform half beside a
     * constant as an operand, first in a sum with a constant pair (nir_fs.rs
     * `vectorise`, `Pairs::half_const`) */
    "rsg_expr10",
    /* plan #326 lower-res3-select-2: two `ffma`s of a matrix's halves by
     * one varying lane, each lane alone, and the sum of two lanes' `ffma`
     * chains reassociated (nir_fs.rs `vectorise`, `fma_chain`) */
    "vec4_mat4_mul",
];

/// The references that compile with other words than Mesa's (hazards).
/// `inv_mediump_cse2` since unifmp U2: its fragment program is byte-equal
/// (`inv_mediump_cse2_fragment`), its vertex shader is not. That shader
/// compiled before the step too (the program stopped at the fragment
/// shader): its mediump arithmetic on a mediump attribute is built at fp32
/// (`FADD.f32 r4, r0, r1`), Mesa's at fp16 (`V2F32_TO_V2F16` of the
/// attribute, then `FADD.v2f16`, `FMA.v2f16`).
/// Since plan #543 after-regress it is refused instead
/// (tests/mali_deqp_d/mali_deqp_regress_invcse.rs): `propagate_invariance` makes `d`
/// invariant, so `c / 1.0e2 / 1.0e2` is no longer folded into one product
/// ahead of the walk, and the walk refuses that exact mediump product of a
/// product with a constant, as it refuses the case's second program
/// (`deqp_vscprod_inv_cse2_mediump`).
const DIFFERS: &[&str] = &[];

/// The references the shader NIR path (`cfg(mali_snir)`, the default build)
/// compiles byte-equal to Mesa's and the old walks do not: their tests run
/// there and are ignored on the old walks, whose outcome the other lists and
/// the test comments describe.
const SNIR_LOWERED: &[&str] = &["inv_mediump_cse2", "struct_array", "struct_nested", "struct_sampler"];

/// `LOWERED`, and [`SNIR_LOWERED`] with the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let snir: &[&str] = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    [LOWERED, snir].concat()
}

/// The references whose struct members gl_ref.py set (`--uniform-values`):
/// their FAU words are compared with the members' values
/// (`mali_ref::differences_members(.., true)`; none is in
/// `mali_ref::STRUCT_VALUES`).
const MEMBERS_SET: &[&str] = &["struct_array", "struct_nested"];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("highp_mat3_mul", 48),
    ("highp_vec3_mat3", 21),
    ("interaction_16", 11),
    ("interaction_88", 8),
    ("inv_mediump_cse2", 15),
    ("mat4_sub_mat4", 23),
    ("rsg_expr10", 18),
    ("rsg_sconv12", 7),
    ("struct_array", 14),
    ("struct_nested", 13),
    ("struct_sampler", 18),
    ("vec4_mat4_mul", 27),
];

/// The pair compiles and is byte-equal to its reference (members compared
/// with their values for [`MEMBERS_SET`]).
fn assert_matches(name: &str) {
    let full = format!("deqp_unifmp_{name}");
    if !MEMBERS_SET.contains(&name) {
        return mali_ref::assert_matches(&full);
    }
    let r = mali_ref::Reference::load(&full);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{full}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{full}: differs from its reference:\n{}", d.join("\n"));
}

/// `shaders.matrix.mul.uniform_highp_mat3_mat3_fragment`: two `highp mat3`
/// uniforms multiplied, the colour mediump (fp32 words, a mat3's padded
/// columns; site `nir_fs.rs:10318`).
#[test]
fn highp_mat3_mul() {
    assert_matches("highp_mat3_mul");
}

/// `shaders.matrix.mul.uniform_highp_vec3_mat3_fragment`: a highp varying
/// times a `highp mat3` (fp32 FMA chains, each lane narrowed alone).
#[test]
fn highp_vec3_mat3() {
    assert_matches("highp_vec3_mat3");
}

/// `fragment_ops.interaction.basic_shader.16`: `vec4(a, bool(d), float(d),
/// float(a))` of a `uniform mediump float a` (one half beside a computed
/// lane; site `nir_fs.rs:10805`).
#[test]
fn interaction_16() {
    assert_matches("interaction_16");
}

/// `fragment_ops.interaction.basic_shader.88`: `vec4(a, 0, b, a).gbar` of a
/// `uniform mediump int a` (the int's float in both lanes of the colour's
/// second word; nir_fs.rs `Leaf::IntSplat`, unifmp U7).
#[test]
fn interaction_88() {
    assert_matches("interaction_88");
}

/// `shaders.invariance.mediump.common_subexpression_2`: `vec4(u_color.r,
/// u_color.g, blue, u_color.a)` (a uniform half beside a computed lane).
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: refused: the vertex shader's exact mediump product of a product with a constant (Mesa's is fp16); the fragment program is byte-equal, inv_mediump_cse2_fragment"
)]
fn inv_mediump_cse2() {
    assert_matches("inv_mediump_cse2");
}

/// `inv_mediump_cse2`'s fragment program alone is byte-equal: the uniform's
/// aligned pair as the first word, `MKVEC.v2i16 r2, r0^.h0, u2.w1.h1` of
/// the sum and the uniform's high half as the second, ATEST reading
/// `u2.w1.h1`. The old walks refuse its vertex shader ([`DIFFERS`]), so the fragment
/// shader is linked with the case's highp twin's
/// (`deqp_regress_invcse2_highp_0`, the same interface; the fragment shader
/// and Mesa's fragment program are the same in both).
#[test]
fn inv_mediump_cse2_fragment() {
    let r = mali_ref::Reference::load("deqp_unifmp_inv_mediump_cse2");
    let twin = mali_ref::Reference::load("deqp_regress_invcse2_highp_0");
    let pair = mali_ref::compile_pair(&twin.vs, &r.fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let d: Vec<String> = mali_ref::differences(&r, &pair).into_iter().filter(|d| d.starts_with("fs")).collect();
    assert!(d.is_empty(), "the fragment program differs from deqp_unifmp_inv_mediump_cse2:\n{}", d.join("\n"));
}

/// `shaders.matrix.sub.uniform_mediump_mat4_mat4_fragment`: two mediump
/// `mat4`s subtracted, lanes recombined across the fp16 pairs (site
/// `nir_fs.rs:10792`).
#[test]
fn mat4_sub_mat4() {
    assert_matches("mat4_sub_mat4");
}

/// `shaders.random.basic_expression.fragment.10`: a mediump float uniform's
/// half beside a constant's and a varying's (`MKVEC.v2i16 u2.w0.h0, u2.w1.h0`).
#[test]
fn rsg_expr10() {
    assert_matches("rsg_expr10");
}

/// `shaders.random.scalar_conversion.fragment.12`: `vec4(c, b, 0, a)` of two
/// mediump float uniforms in swapped order (`MKVEC.v2i16 u2.w1.h0, u2.w0.h0`).
#[test]
fn rsg_sconv12() {
    assert_matches("rsg_sconv12");
}

/// `shaders.struct.uniform.struct_array_fragment`: `uniform S s[3]` of
/// `{ mediump float a; mediump int b; }` (fp32 member words narrowed alone).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn struct_array() {
    assert_matches("struct_array");
}

/// `shaders.struct.uniform.nested_fragment`: a struct with a nested struct
/// member (`int`, `vec2`) and an `int`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn struct_nested() {
    assert_matches("struct_nested");
}

/// `shaders.struct.uniform.sampler_fragment`: a struct with a `sampler2D`
/// member; every uniform word is 0 (`--zero-uniforms`; site
/// `nir_fs.rs:10335`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn struct_sampler() {
    assert_matches("struct_sampler");
}

/// `shaders.matrix.mul.uniform_mediump_vec4_mat4_fragment`: a varying times
/// a mediump `mat4` (`FMA.v2f16` of single halves `.h00`/`.h11`).
#[test]
fn vec4_mat4_mul() {
    assert_matches("vec4_mat4_mul");
}

/// The words of `region` in an expect.json, or None when the region is
/// absent; a word that is not 16 hex digits is an error.
fn region_words(json: &str, region: &str) -> Option<Result<usize, String>> {
    let at = json.find(&format!("\"{region}\": {{"))?;
    let rest = &json[at..];
    let words = match rest.find("\"words\": [") {
        Some(w) => &rest[w + "\"words\": [".len()..],
        None => return Some(Err(format!("{region}: no words"))),
    };
    let list = &words[..words.find(']').unwrap_or(0)];
    let mut n = 0;
    for w in list.split(',').map(|w| w.trim().trim_matches('"')).filter(|w| !w.is_empty()) {
        if w.len() != 16 || !w.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(Err(format!("{region}: {w:?} is not a 64-bit hex word")));
        }
        n += 1;
    }
    Some(Ok(n))
}

/// Every reference on disk loads and parses: both shaders are there with a
/// `main`, both have a `.license`, the trace is the reference's own
/// (`deqp_ref.sh` names it after the prefix), `vs.position` and
/// `fs.fragment` have 64-bit hex words, and `fs.fragment` has the count of
/// [`FS_WORDS`].
#[test]
fn references_parse() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_unifmp_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        for ext in ["vert", "frag"] {
            if !dir.join(format!("deqp_unifmp_{name}.{ext}.license")).is_file() {
                bad.push(format!("{name}: no .{ext}.license"));
            }
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_unifmp_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_unifmp_{name}.trace"));
        }
        for region in ["vs.position", "vs.varying", "fs.fragment"] {
            match region_words(&r.json, region) {
                None if region == "vs.varying" => {}
                None => bad.push(format!("{name}: no {region}")),
                Some(Err(e)) => bad.push(format!("{name}: {e}")),
                Some(Ok(0)) => bad.push(format!("{name}: {region} has no words")),
                Some(Ok(n)) => {
                    if region == "fs.fragment" && n != *fs_words {
                        bad.push(format!("{name}: fs.fragment has {n} words, FS_WORDS says {fs_words}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The differences of a compiled pair from its reference, members compared
/// with their values for [`MEMBERS_SET`].
fn differences(name: &str, r: &mali_ref::Reference, pair: &mali_ref::Pair) -> Vec<String> {
    if MEMBERS_SET.contains(&name) {
        mali_ref::differences_members(r, pair, true)
    } else {
        mali_ref::differences(r, pair)
    }
}

/// The contract of every `deqp_unifmp_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract_with("deqp_unifmp_", &lowered(), DIFFERS, |name| {
        let r = mali_ref::Reference::load(name);
        let short = name.strip_prefix("deqp_unifmp_").unwrap_or(name);
        mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| differences(short, &r, &pair))
    });
}
