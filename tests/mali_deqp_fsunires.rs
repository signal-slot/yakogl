// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fsunires_*` (plan #387, item
//! fsunires-refs, `docs/notes/mali-fsunires-lowering.md`): the mediump
//! fragment-shader uniform refusal (`MaliError::FsUniform`) that is still
//! the first refusal of 122 must-pass dEQP-GLES2 cases after train 3c. Each
//! pair is a program of one of those cases for which no earlier reference
//! (`deqp_unifmp_*`, `deqp_fsunif*`, `deqp_unif2_fs_other`,
//! `deqp_intval3_rsg_swizzle12_fs`, `deqp_boolpix_lk_*`,
//! `deqp_texmiscres_fcm_rnd_cmp_ops`) has the same source, chosen so that
//! every shape and refusal site of the note's table has one. `tests/mali_ref`
//! does the compare. Every pair is the one dEQP-GLES2 (VK-GL-CTS 93bca01)
//! writes, verbatim from the `.qpa` of a HOST-ONLY
//! `tools/mali/deqp-host-measure.sh` run at 9ff4131a. Every reference was
//! drawn with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610
//! drm-shim from `tools/mali/drm_shim_ref.sh build`, `--uniform-values`;
//! `struct_sampler_array` with `--zero-uniforms`, a struct with a sampler
//! member), the `.nir.sha` by `tools/mali/nir_refs.sh`. The G310's words are
//! the G610's (`docs/notes/mali-g310-vs-g610.md`).
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts
//! one moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with
//! other words than Mesa's) in the same commit, drops its `#[ignore]` and
//! updates the note. `references_parse` checks every file and the fragment
//! word count the note quotes ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fsunires
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_fsunires_` prefix.
const LOWERED: &[&str] = &[
    /* plan #387 mali-train-5a, step IR-R1: a sum's lanes pair only on one
     * aligned pair of each vector they read, an unread lane's partner is one
     * lane (nir_fs.rs `vector_mates`): the column sums of two uniform matrices */
    "mat4_add_mat4",
    /* plan #387 mali-train-fsunires, step FR1: one fp16 uniform half beside
     * a constant as an operand of a sum or a product with a constant pair
     * (nir_fs.rs `vectorise`, `Pairs::half_const`) */
    "inter_75",
    "rsg_cmp4",
    /* the same, and cfdead.rs folds `if (b > float(b))` (`flt a, a`), so
     * the link drops the varying the dead side read */
    "inter_9",
    /* step FR3: a uniform's half, then 0.0, as the colour's first word
     * (`U16_TO_U32` of the half read in place) */
    "inter_64",
    /* step FR2: a uniform's half, then a varying's lane, first in a product
     * with the varying's pair; two float varyings of one slot are one
     * conversion, the lane read first low (nir_fs.rs `conversion_order`) */
    "rsg_expr12",
    /* plan #377 lower-fsunif-mat: a product of a matrix's halves in two
     * words, each lane alone and the word packed (nir_fs.rs
     * `matrix_halves`), byte-equal */
    "mat2_div_mat2",
    /* plan #402 lower-fsunif-old: a matrix column's halves read in place as
     * leaves, the column sums of a uniform matrix like a varying one's
     * (nir_fs.rs `column_lanes`), and a uniform half a leaf of a lane's
     * scalar chain (nir_fs.rs `scalar_pair`) */
    "mat2_add_float",
    "vec3_mat3_mul",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Every ignored reference with its whole `MaliError` message. The step of
/// `docs/notes/mali-fsunires-lowering.md` section 5 that owns each is in
/// its test's comment.
const REFUSED: &[(&str, &str)] = &[
    ("highp_mat3_dyn_mul", TEXT_FSU),
    ("lk_struct_fo_vec4_vec3", TEXT_FSU),
    ("lk_struct_vec4_float", TEXT_FSU),
    ("mat4_compmult_dyn", TEXT_FSU),
    ("mat4_div_mat4", TEXT_FORM),
    ("rsg_cmp40", TEXT_FSU),
    ("rsg_cond61", TEXT_FSU),
    ("rsg_tex65", TEXT_FSU),
    ("struct_loop_array", TEXT_FSU),
    ("struct_sampler_array", TEXT_FSU),
];

/// The refusal after plan #377 lower-fsunif-mat: the products of the
/// halves are lanes alone now, and the column sums over them are of a form
/// no reference draws.
const TEXT_FORM: &str = "Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet";
const TEXT_FSU: &str = "Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane, or one declared highp, is not lowered yet";

/// Another text a reference of [`REFUSED`] may refuse with on finished work
/// that has not landed: none since step FR3 lifted `inter_64`, the one
/// reference that had one.
const ALSO_REFUSED: &[(&str, &str)] = &[];

/// The references drawn with `--uniform-values` whose struct members the
/// compare must set (`mali_ref::differences_members(.., true)`).
/// `struct_sampler_array` was drawn with `--zero-uniforms` and is compared
/// against every uniform word 0 (`mali_ref::differences`).
const MEMBERS_SET: &[&str] = &["lk_struct_fo_vec4_vec3", "lk_struct_vec4_float", "struct_loop_array"];

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("highp_mat3_dyn_mul", 39),
    ("inter_64", 7),
    ("inter_75", 9),
    ("inter_9", 8),
    ("lk_struct_fo_vec4_vec3", 14),
    ("lk_struct_vec4_float", 14),
    ("mat2_add_float", 11),
    ("mat2_div_mat2", 15),
    ("mat4_add_mat4", 23),
    ("mat4_compmult_dyn", 31),
    ("mat4_div_mat4", 33),
    ("rsg_cmp4", 7),
    ("rsg_cmp40", 17),
    ("rsg_cond61", 14),
    ("rsg_expr12", 9),
    ("rsg_tex65", 9),
    ("struct_loop_array", 14),
    ("struct_sampler_array", 19),
    ("vec3_mat3_mul", 20),
];

/// The differences of a compiled pair from its reference, members compared
/// with their values for [`MEMBERS_SET`].
fn differences(name: &str, r: &mali_ref::Reference, pair: &mali_ref::Pair) -> Vec<String> {
    if MEMBERS_SET.contains(&name) {
        mali_ref::differences_members(r, pair, true)
    } else {
        mali_ref::differences(r, pair)
    }
}

/// The pair compiles and is byte-equal to its reference.
fn assert_matches(name: &str) {
    let full = format!("deqp_fsunires_{name}");
    let r = mali_ref::Reference::load(&full);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{full}: the pair is refused: {e}"));
    let d = differences(name, &r, &pair);
    assert!(d.is_empty(), "{full}: differs from its reference:\n{}", d.join("\n"));
}

/// `shaders.matrix.mul.dynamic_highp_mat3_mat3_fragment`: a `highp mat3`
/// built from varyings times a `uniform highp mat3` (fp32 words, a column's
/// three words not padded; 27 `FMA.f32`, each colour lane narrowed alone).
/// Shape C1, step FR5 (`nir_fs.rs:11835`).
#[test]
#[ignore = "refused (FsUniform: two fp32 uniform words not consecutive); pinned by refusals_pinned"]
fn highp_mat3_dyn_mul() {
    assert_matches("highp_mat3_dyn_mul");
}

/// `fragment_ops.interaction.basic_shader.64`: the live colour is
/// `vec4(c, float(false), b, int(a))`: a uniform half, then the constant 0,
/// as the colour's first word (Mesa: `U16_TO_U32 r0, u2.w0.h0`).
/// Shape A6, step FR3 (`nir_fs.rs:12414`).
#[test]
fn inter_64() {
    assert_matches("inter_64");
}

/// `fragment_ops.interaction.basic_shader.75`: `s + vec4(r, q, 5, 3.5)` with
/// a `uniform mediump float r`: the uniform half, then a constant, as an
/// operand (Mesa: `MKVEC.v2i16 r0, u2.w0.h0, u2.w1.h0`, the constant a
/// pushed FAU word). Shape A1, step FR1 (`nir_fs.rs:12414`).
#[test]
fn inter_75() {
    assert_matches("inter_75");
}

/// `fragment_ops.interaction.basic_shader.9`: `vec4(-0.75, d, f, e) *
/// vec4(b, d, -2, d)` with a `uniform mediump float e`: a constant, then
/// the uniform half, as an operand (Mesa: `MKVEC.v2i16 r0, 0x0.h0,
/// u2.w0.h0`). Shape A2, step FR1 (`nir_fs.rs:12414`).
#[test]
fn inter_9() {
    assert_matches("inter_9");
}

/// `shaders.linkage.uniform_struct_fragment_only_vec4_vec3`: `isOk` of
/// `val.a.x + val.b.y`, struct members fp32 (`FADD.f32 r.h0` of each word,
/// then the fp16 compare). Shape E, step FR7 (`mod.rs:1824`).
#[test]
#[ignore = "refused (FsUniform: struct-member words read apart in a bool colour); pinned by refusals_pinned"]
fn lk_struct_fo_vec4_vec3() {
    assert_matches("lk_struct_fo_vec4_vec3");
}

/// `shaders.linkage.uniform_struct_vec4_float`: `isOk` of `val.b +
/// val.a.x`. Shape E, step FR7 (`mod.rs:1824`).
#[test]
#[ignore = "refused (FsUniform: struct-member words read apart in a bool colour); pinned by refusals_pinned"]
fn lk_struct_vec4_float() {
    assert_matches("lk_struct_vec4_float");
}

/// `shaders.matrix.add.uniform_mediump_mat2_float_fragment`: `u_in0 +
/// v_coords` of a `mediump mat2`, `res[0][1] + res[1][1]` read across the
/// two column words (Mesa: `FADD.v2f16` per column, then `FADD.v2f16 r2,
/// r1.h11, r0.h11`). Shape B2: the uniform column takes the column path of
/// a varying `mat2` (plan #402 lower-fsunif-old, nir_fs.rs `column_lanes`).
#[test]
fn mat2_add_float() {
    assert_matches("mat2_add_float");
}

/// `shaders.matrix.div.uniform_mediump_mat2_mat2_fragment`: `u_in0 /
/// u_in1` (`FRCP.f16` of each half of `u_in1`, read in place as `.h00` and
/// `.h11`). Shape B2: each product a lane alone, the colour's word packed
/// (plan #377 lower-fsunif-mat, nir_fs.rs `matrix_halves`).
#[test]
fn mat2_div_mat2() {
    assert_matches("mat2_div_mat2");
}

/// `shaders.matrix.add.uniform_mediump_mat4_mat4_fragment`: two `mediump
/// mat4` uniforms added, the colour of rotated column swizzles (the two
/// matrices interleaved by slot, `FADD.v2f16 r, uN.w0.h11, uN.w1.h11`).
/// Shape B1, step FR4 (`nir_fs.rs:12375`).
#[test]
fn mat4_add_mat4() {
    assert_matches("mat4_add_mat4");
}

/// `shaders.matrix.matrixcompmult.dynamic_mediump_mat4_mat4_fragment`:
/// `matrixCompMult` of a varying-built `mat4` and a `uniform mediump mat4`.
/// Shape B1, step FR4 (`nir_fs.rs:12375`).
#[test]
#[ignore = "refused (FsUniform: fp16 halves of two words of one matrix); pinned by refusals_pinned"]
fn mat4_compmult_dyn() {
    assert_matches("mat4_compmult_dyn");
}

/// `shaders.matrix.div.uniform_mediump_mat4_mat4_fragment`: `u_in0 /
/// u_in1` of two `mediump mat4`s (`FRCP.f16` per half).
/// Shape B1, step FR4 (`nir_fs.rs:12375`). Since plan #377
/// lower-fsunif-mat the products are lanes alone and the refusal is the
/// column sums' operand form ([`TEXT_FORM`]).
#[test]
#[ignore = "refused (FsOperandForm: column sums over lanes alone); pinned by refusals_pinned"]
fn mat4_div_mat4() {
    assert_matches("mat4_div_mat4");
}

/// `shaders.random.comparison_ops.fragment.4`: `vec4(-1, int(false), i,
/// false) * vec4(false, f, i, float(false))` with a `uniform mediump float
/// f`: a constant, then the uniform half, as an operand (Mesa:
/// `MKVEC.v2i16 r0, 0x0.h0, u2.w0.h0`). Shape A2, step FR1
/// (`nir_fs.rs:12414`).
#[test]
fn rsg_cmp4() {
    assert_matches("rsg_cmp4");
}

/// `shaders.random.comparison_ops.fragment.40`: `vec4(n, int(m), ...)` of a
/// `uniform mediump float n` beside a computed lane (Mesa: `MKVEC.v2i16 r2,
/// u2.w0.h0, r2^.h0` of `n` and the narrowed `FROUND.f32.rtz`).
/// Shape A3, step FR2 (`nir_fs.rs:12414`). Step FR2 leaves it refused: its
/// lanes beside the halves are narrowed `FROUND.f32.rtz` results and a
/// narrowed varying, which no arm makes a lane alone yet.
#[test]
#[ignore = "refused (FsUniform: a uniform half beside another lane as an operand); pinned by refusals_pinned"]
fn rsg_cmp40() {
    assert_matches("rsg_cmp40");
}

/// `shaders.random.conditionals.fragment.61`: `b - a.ywxz` of a `uniform
/// mediump vec4 a`: lanes of the vector's two words crossed (Mesa:
/// `FMA.v2f16 r3, u2.w0.h10, ...`, then `MKVEC.v2i16` of the results'
/// halves). Shape B4, step FR4 (`nir_fs.rs:12375`).
#[test]
#[ignore = "refused (FsUniform: fp16 halves of two words of one vector); pinned by refusals_pinned"]
fn rsg_cond61() {
    assert_matches("rsg_cond61");
}

/// `shaders.random.basic_expression.fragment.12`: `vec4(float(e), c,
/// float(d), -0.0) * vec4(c, b, a, a)`: a uniform half, then a varying's
/// narrowed lane, as an operand (Mesa: `MKVEC.v2i16 r1, u2.w0.h0, r0.h0`).
/// Shape A3, step FR2 (`nir_fs.rs:12414`).
#[test]
fn rsg_expr12() {
    assert_matches("rsg_expr12");
}

/// `shaders.random.texture.fragment.65`: `vec4(a, q, 7, 8.0) + vec4(-2.5,
/// -1.0, -6.75, j)`: a uniform half, then a constant, as an operand (Mesa:
/// `MOV.i32 r0, u3.w0`, `MKVEC.v2i16 r0, u2.w0.h0, r0^.h0`).
/// Shape A1, step FR1 (`nir_fs.rs:12414`). Step FR1 leaves it refused: its
/// second word is `(7, 8.0) + (-6.75, j)`, where the constructor's packed
/// constants `(2.0, 7.0, 8.0)` straddle the pair, so Mesa splits the sum
/// and folds `7 - 6.75` (`FADD.v2f16 r1, 0x48000000.h11, u2.w1.h00`,
/// `MKVEC.v2i16 r1, u3.w1.h0, r1^.h0`). The straddle counts the `const int
/// q`, and the IR does not say whether an int variable is `const`
/// (nir_fs.rs `glsl_constant`).
#[test]
#[ignore = "refused (FsUniform: a pair of constants beside a uniform half whose split depends on a const int); pinned by refusals_pinned"]
fn rsg_tex65() {
    assert_matches("rsg_tex65");
}

/// `shaders.struct.uniform.loop_struct_array_fragment`: `uniform S s[3]` of
/// `{mediump float a; mediump int b;}` read in a loop Mesa unrolls (fp32
/// member words narrowed alone, `IADD.s32` of the ints, `S32_TO_F32`).
/// Shape C2, step FR5 (`nir_fs.rs:11835`).
#[test]
#[ignore = "refused (FsUniform: two fp32 uniform words not consecutive); pinned by refusals_pinned"]
fn struct_loop_array() {
    assert_matches("struct_loop_array");
}

/// `shaders.struct.uniform.sampler_array_fragment`: `texture2D(s[1].c,
/// v_coords.xy * s[0].b.xy + s[1].b.z)` of `uniform S s[2]` with a sampler
/// member (fp32 members narrowed as a swapped pair and alone, then one
/// `FMA.v2f16`). Shape D, step FR6 (`nir_fs.rs:11852`).
#[test]
#[ignore = "refused (FsUniform: an fp32 uniform word beside a lane that is no fp32 word); pinned by refusals_pinned"]
fn struct_sampler_array() {
    assert_matches("struct_sampler_array");
}

/// `shaders.matrix.mul.uniform_mediump_vec3_mat3_fragment`: a varying times
/// a `uniform mediump mat3` (each column two words, the last half unused;
/// nine `FMA.v2f16` reading single halves in place).
/// Shape B3: the uniform halves are leaves of each lane's `FMA` chain
/// (plan #402 lower-fsunif-old, nir_fs.rs `scalar_pair`).
#[test]
fn vec3_mat3_mul() {
    assert_matches("vec3_mat3_mul");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_fsunires_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    v.sort();
    v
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

/// Every reference on disk parses: both shaders are there and not empty,
/// the trace is the reference's own (`deqp_ref.sh` names it after the
/// prefix), `vs.position` and `fs.fragment` have 64-bit hex words, and
/// `fs.fragment` has the count of [`FS_WORDS`].
#[test]
fn references_parse() {
    let names = on_disk();
    let mut listed: Vec<&str> = FS_WORDS.iter().map(|(n, _)| *n).collect();
    listed.sort_unstable();
    assert_eq!(names, listed, "FS_WORDS does not list every deqp_fsunires_* reference");
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_fsunires_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_fsunires_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fsunires_{name}.trace"));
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

/// Each refused reference is refused with exactly its text in [`REFUSED`]
/// (the whole `MaliError` message, not a substring; or its text in
/// [`ALSO_REFUSED`]), each of [`DIFFERS`]
/// compiles and differs, each of [`LOWERED`] is byte-equal, and the three
/// lists cover every `deqp_fsunires_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_fsunires_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_fsunires_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let to = if differences(name, &r, &pair).is_empty() { "LOWERED" } else { "DIFFERS" };
                changed.push(format!("{name}: now compiles; move it to {to}"));
            }
            Err(e) => {
                if e != *refused && !ALSO_REFUSED.iter().any(|(n, t)| n == name && e == *t) {
                    changed.push(format!("{name}: the refusal changed to {e:?}"));
                }
            }
        }
    }
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_fsunires_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                if differences(name, &r, &pair).is_empty() {
                    changed.push(format!("{name}: now byte-equal; move it to LOWERED"));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    for name in LOWERED {
        let r = mali_ref::Reference::load(&format!("deqp_fsunires_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = differences(name, &r, &pair);
                if !d.is_empty() {
                    changed.push(format!("{name}: no longer byte-equal: {}", d[0]));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
