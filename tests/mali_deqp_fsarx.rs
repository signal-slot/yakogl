// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fsarx_*` (plan #387, item
//! fsarx-refs, `docs/notes/mali-fsarx-lowering.md`): the fragment
//! `MaliError::Arithmetic` refusal, the first refusal of 644 must-pass
//! dEQP-GLES2 cases at 45cc999e7 (645 at 37c926741, `mali-deqp-families.md`
//! section 23). Each pair is a program of one of those cases for which no
//! earlier reference has the same vertex and fragment source, one or more
//! per cluster of the note's section 2. `tests/mali_ref` does the compare.
//! Every pair is the one dEQP-GLES2 (VK-GL-CTS 93bca01) writes, verbatim
//! from the `.qpa` of a HOST-ONLY `tools/mali/deqp-host-measure.sh` run at
//! 45cc999e7. Every reference was drawn with `tools/mali/deqp_ref.sh
//! --instrument shim` (Mesa 26.2.1's G610 drm-shim from
//! `tools/mali/drm_shim_ref.sh build`, `--uniform-values`), the `.nir.sha`
//! by `tools/mali/nir_refs.sh`. The G310's words are the G610's
//! (`docs/notes/mali-g310-vs-g610.md`); these references are not yet in a
//! G310 check.
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts
//! one moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with
//! other words than Mesa's) in the same commit, drops its `#[ignore]` and
//! updates the note. A step that lifts this text but stops at another moves
//! the reference's text in [`REFUSED`] to the new one. `references_parse`
//! checks every file and the fragment word count the note quotes
//! ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fsarx
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_fsarx_` prefix.
const LOWERED: &[&str] = &[];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Every ignored reference with its whole `MaliError` message. The step of
/// `docs/notes/mali-fsarx-lowering.md` section 5 that owns each is in its
/// test's comment.
const REFUSED: &[(&str, &str)] = &[
    ("af_faceforward_vec2", TEXT_ARITH),
    ("at_atan_vec2", TEXT_ARITH),
    ("ck_exp_highp_vec2", TEXT_ARITH),
    ("fn_rnd_cond15", TEXT_ARITH),
    ("g_acos_vec2", TEXT_ARITH),
    ("i2_conv_float_ivec2", TEXT_ARITH),
    ("i3_conv_float_ivec3", TEXT_ARITH),
    ("i4_conv_float_ivec4", TEXT_ARITH),
    ("im_max_draw_buffers", TEXT_ARITH),
    ("is_struct_local_eq", TEXT_ARITH),
    ("kb_rnd_all13", TEXT_ARITH),
    ("ke_rnd_all31", TEXT_ARITH),
    ("kh_const_sin_vec2", TEXT_ARITH),
    /* its `!=` of two constants folds since issue #11309's fp32 fold
     * (nir.rs `fold_f32`, `fne`), and so does its first `if`: the second
     * `if`, on a varying and a uniform, is next */
    ("kn_inter_76", TEXT_CF),
    ("kr_rnd_all6", TEXT_ARITH),
    ("ks_rnd_all2", TEXT_ARITH),
    ("r_rgb_to_hsl", TEXT_ARITH),
    ("sa_arrarg_local_in", TEXT_ARITH),
    ("sb_sel_bvec3", TEXT_ARITH),
    ("si_sel_ivec3", TEXT_ARITH),
    ("sv_sel_vec3", TEXT_ARITH),
    ("xa_vec2_dyn_read", TEXT_ARITH),
    ("xm_mat2_dyn_static", TEXT_ARITH),
    ("xt_float_dyn_static", TEXT_ARITH),
    ("xv_vec2_direct_dyn", TEXT_ARITH),
];

const TEXT_CF: &str = "Valhall: control flow (if, a loop, a return before the end) is not lowered yet";
const TEXT_ARITH: &str = "Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet";

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("af_faceforward_vec2", 26),
    ("at_atan_vec2", 37),
    ("ck_exp_highp_vec2", 20),
    ("fn_rnd_cond15", 16),
    ("g_acos_vec2", 33),
    ("i2_conv_float_ivec2", 17),
    ("i3_conv_float_ivec3", 23),
    ("i4_conv_float_ivec4", 26),
    ("im_max_draw_buffers", 16),
    ("is_struct_local_eq", 30),
    ("kb_rnd_all13", 43),
    ("ke_rnd_all31", 21),
    ("kh_const_sin_vec2", 13),
    ("kn_inter_76", 16),
    ("kr_rnd_all6", 95),
    ("ks_rnd_all2", 13),
    ("r_rgb_to_hsl", 36),
    ("sa_arrarg_local_in", 37),
    ("sb_sel_bvec3", 26),
    ("si_sel_ivec3", 32),
    ("sv_sel_vec3", 22),
    ("xa_vec2_dyn_read", 59),
    ("xm_mat2_dyn_static", 16),
    ("xt_float_dyn_static", 53),
    ("xv_vec2_direct_dyn", 17),
];

/// The pair compiles and is byte-equal to its reference.
fn assert_matches(name: &str) {
    let full = format!("deqp_fsarx_{name}");
    let r = mali_ref::Reference::load(&full);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{full}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{full}: differs from its reference:\n{}", d.join("\n"));
}

/// `shaders.operator.geometric.faceforward.mediump_vec2_fragment`:
/// `faceforward(vec2)`: the dot product, `FCMP_OR.v2f16.lt.m1`, `MUX.v2i16` of
/// `N` and `-N`. Cluster AF, step FX5 (`nir_fs.rs:9473`).
#[test]
#[ignore = "refused (Arithmetic: `bcsel` of a compare of a dot product); pinned by refusals_pinned"]
fn af_faceforward_vec2() {
    assert_matches("af_faceforward_vec2");
}

/// `shaders.operator.angle_and_trigonometry.atan.mediump_vec2_fragment`:
/// `atan(vec2)`: `FRCP.f16`, `FCMP_OR.v2f16.ge.m1`, `MUX.v2i16`, the polynomial
/// `FMA.v2f16` chain, copysign by `LSHIFT_AND/OR.v2i16`. Cluster AT, step FX5
/// (`nir_fs.rs:9473`).
#[test]
#[ignore = "refused (Arithmetic: `bcsel` of `abs(x) >= 1.0` with `1/x`); pinned by refusals_pinned"]
fn at_atan_vec2() {
    assert_matches("at_atan_vec2");
}

/// `shaders.operator.exponential.exp.highp_vec2_fragment`: highp `exp(vec2)`:
/// `FMA.f32 x, log2(e)` then `FMA_RSCALE.f32`, `F32_TO_S32`, `FEXP.f32` per
/// lane, narrowed at the colour. Cluster CK, step FX7 (`nir_fs.rs:9550`).
#[test]
#[ignore = "refused (Arithmetic: `exp2` of an fp32 product); pinned by refusals_pinned"]
fn ck_exp_highp_vec2() {
    assert_matches("ck_exp_highp_vec2");
}

/// `shaders.random.conditionals.fragment.15`: `!=` of a uniform and a varying
/// lane: `FCMP_OR.f32.ne.m1` of the uniform word against the loaded fp32 word.
/// Cluster FN, step FX10 (`nir_fs.rs:9720`).
#[test]
#[ignore = "refused (Arithmetic: float `!=` of a uniform and a varying); pinned by refusals_pinned"]
fn fn_rnd_cond15() {
    assert_matches("fn_rnd_cond15");
}

/// `shaders.operator.angle_and_trigonometry.acos.mediump_vec2_fragment`:
/// mediump `acos(vec2)`: Mesa's fp32 `acos` (`FRSQ.f32`, `FRCP.f32`, the
/// polynomial `FMA.f32`, `FCMP_OR.f32.lt.f1` sign), narrowed at the colour.
/// Cluster G, step FX6 (`nir_fs.rs:9678`).
#[test]
#[ignore = "refused (Arithmetic: fp32 `sign`); pinned by refusals_pinned"]
fn g_acos_vec2() {
    assert_matches("g_acos_vec2");
}

/// `shaders.conversions.scalar_to_vector.float_to_ivec2_vertex`: `isOk(vec2,
/// ivec2)`: the same harness at width 2. Cluster I2, step FX1
/// (`nir_fs.rs:9141`).
#[test]
#[ignore = "refused (Arithmetic: `floor` of a computed fp16 lane); pinned by refusals_pinned"]
fn i2_conv_float_ivec2() {
    assert_matches("i2_conv_float_ivec2");
}

/// `shaders.conversions.scalar_to_vector.float_to_ivec3_vertex`: `isOk(vec3,
/// ivec3)`: the same harness at width 3 (Mesa narrows x, y as a pair and z
/// alone). Cluster I3, step FX1 (`nir_fs.rs:9141`).
#[test]
#[ignore = "refused (Arithmetic: `floor` of a computed fp16 lane); pinned by refusals_pinned"]
fn i3_conv_float_ivec3() {
    assert_matches("i3_conv_float_ivec3");
}

/// `shaders.conversions.scalar_to_vector.float_to_ivec4_vertex`: `isOk(vec4,
/// ivec4)`: `ivec4(floor(a + 0.5)) == b` of a mediump varying against an
/// `ivec4` uniform; `floor` of a computed fp16 lane. Cluster I4, step FX1
/// (`nir_fs.rs:9141`).
#[test]
#[ignore = "refused (Arithmetic: `floor` of a computed fp16 lane); pinned by refusals_pinned"]
fn i4_conv_float_ivec4() {
    assert_matches("i4_conv_float_ivec4");
}

/// `shaders.builtin_variable.max_draw_buffers_fragment`: `gl_MaxDrawBuffers ==
/// 1 + int(floor(v * 4.0) + 0.05)`: `floor` of a product. Cluster IM, step FX1
/// (`nir_fs.rs:9141`).
#[test]
#[ignore = "refused (Arithmetic: `floor` of a computed fp16 lane); pinned by refusals_pinned"]
fn im_max_draw_buffers() {
    assert_matches("im_max_draw_buffers");
}

/// `shaders.struct.local.basic_equal_fragment`: struct `==` of locals holding
/// `floor(v.x + 0.5)`: `floor` of a computed lane, then a select of the member
/// compares (FX4). Cluster IS, step FX1 (`nir_fs.rs:9141`).
#[test]
#[ignore = "refused (Arithmetic: `floor` of a computed fp16 lane); pinned by refusals_pinned"]
fn is_struct_local_eq() {
    assert_matches("is_struct_local_eq");
}

/// `shaders.random.all_features.fragment.13`: a constant tree whose fp16 halves
/// repeat across pairs (`builtin16`); Mesa folds it and draws
/// `sin`/`cos`/`exp2` kernels of the rest. Cluster KB, step FX2
/// (`nir_fs.rs:1691`).
#[test]
#[ignore = "refused (Arithmetic: a built-in of a constant (`builtin16`)); pinned by refusals_pinned"]
fn kb_rnd_all13() {
    assert_matches("kb_rnd_all13");
}

/// `shaders.random.all_features.fragment.31`: `exp2` of a constant folded by
/// Mesa; the rest is `exp2` of a uniform product and a texture with a computed
/// bias. Cluster KE, step FX2 (`nir_fs.rs:9548`).
#[test]
#[ignore = "refused (Arithmetic: `exp2` of a constant); pinned by refusals_pinned"]
fn ke_rnd_all31() {
    assert_matches("ke_rnd_all31");
}

/// `shaders.constant_expressions.builtin_functions.trigonometry.sin_vec2_fragment`:
/// `const vec2 x = sin(..)` compared in a highp `isOk`: Mesa folds `sin` and
/// keeps the fp32 compare. Cluster KH, step FX2 (`nir_fs.rs:5233`).
#[test]
#[ignore = "refused (Arithmetic: a highp constant built-in in the fp32 walk); pinned by refusals_pinned"]
fn kh_const_sin_vec2() {
    assert_matches("kh_const_sin_vec2");
}

/// `fragment_ops.interaction.basic_shader.76`: `!=` of two constants (the
/// folded compare); the rest is `trunc`, a 16-bit compare and `CSEL.u32`.
/// Cluster KN, step FX2 (`nir_fs.rs:9720`).
#[test]
#[ignore = "refused (control flow: an `if` on a varying and a uniform); pinned by refusals_pinned"]
fn kn_inter_76() {
    assert_matches("kn_inter_76");
}

/// `shaders.random.all_features.fragment.6`: `sqrt`/`inversesqrt` of a constant
/// folded by Mesa; the rest has `if`, `asin`, `atan` at fp32 and a computed
/// texture (95 words). Cluster KR, step FX2 (`nir_fs.rs:9634`).
#[test]
#[ignore = "refused (Arithmetic: `rsq` of a constant); pinned by refusals_pinned"]
fn kr_rnd_all6() {
    assert_matches("kr_rnd_all6");
}

/// `shaders.random.all_features.fragment.2`: a `log2`/`sin` of a constant
/// folded by Mesa; what is left is `exp2` of an int uniform times a constant.
/// Cluster KS, step FX2 (`nir_fs.rs:9507`).
#[test]
#[ignore = "refused (Arithmetic: a kernel of a constant); pinned by refusals_pinned"]
fn ks_rnd_all2() {
    assert_matches("ks_rnd_all2");
}

/// `shaders.algorithm.rgb_to_hsl_fragment`: `rgb_to_hsl`: `FRCP.f16` of `max +
/// min` / `2 - max - min` (a select) and of `max - min`. Cluster R, step FX8
/// (`nir_fs.rs:9295`).
#[test]
#[ignore = "refused (Arithmetic: `frcp` of a computed fp16 sum); pinned by refusals_pinned"]
fn r_rgb_to_hsl() {
    assert_matches("r_rgb_to_hsl");
}

/// `shaders.functions.array_arguments.copy_local_in_on_call_fragment`: `isOk`
/// of an array copied into a function: `FMAX.v2f16` tree of `abs` differences,
/// a 16-bit compare, `MUX.v2i16`. Cluster SA, step FX4 (`nir_fs.rs:9473`).
#[test]
#[ignore = "refused (Arithmetic: `bcsel` of a compare of an `fmax` tree with a constant and an undef arm); pinned by refusals_pinned"]
fn sa_arrarg_local_in() {
    assert_matches("sa_arrarg_local_in");
}

/// `shaders.operator.selection.bvec3_fragment`: `in0 ? in1 : in2` of `bvec3`:
/// `MUX.v2i16` of compare masks. Cluster SB, step FX4 (`nir_fs.rs:9473`).
#[test]
#[ignore = "refused (Arithmetic: `bcsel` of a 16-bit mask with mask arms); pinned by refusals_pinned"]
fn sb_sel_bvec3() {
    assert_matches("sb_sel_bvec3");
}

/// `shaders.operator.selection.mediump_ivec3_fragment`: `in0 ? in1 : in2` of
/// `ivec3`: `F32_TO_S32.rtz` arms, `S16_TO_S32` of the mask, `CSEL.u32.eq`,
/// `S32_TO_F32`. Cluster SI, step FX4 (`nir_fs.rs:9473`).
#[test]
#[ignore = "refused (Arithmetic: `bcsel` of a 16-bit mask with int arms); pinned by refusals_pinned"]
fn si_sel_ivec3() {
    assert_matches("si_sel_ivec3");
}

/// `shaders.operator.selection.mediump_vec3_fragment`: `in0 ? in1 : in2` of
/// mediump `vec3` varyings: `FCMP_OR.v2f16.lt.m1` + `MUX.v2i16` per pair.
/// Cluster SV, step FX4 (`nir_fs.rs:9473`).
#[test]
#[ignore = "refused (Arithmetic: `bcsel` of a 16-bit mask with two varying arms); pinned by refusals_pinned"]
fn sv_sel_vec3() {
    assert_matches("sv_sel_vec3");
}

/// `shaders.indexing.varying_array.vec2_static_write_dynamic_read`:
/// `v_var[ui_idx]` of a `vec2[4]` varying array: `CSEL.u32.eq` of the loaded
/// fp32 words, narrowed after the select. Cluster XA, step FX3
/// (`nir_fs.rs:9473`).
#[test]
#[ignore = "refused (Arithmetic: `bcsel` of an int-index compare of two varyings); pinned by refusals_pinned"]
fn xa_vec2_dyn_read() {
    assert_matches("xa_vec2_dyn_read");
}

/// `shaders.indexing.matrix_subscript.mat2_dynamic_write_static_read_fragment`:
/// a `mat2` column written at a dynamic index: `MUX.v2i16` of whole pairs on
/// one `ICMP_OR.s32.lt.m1`. Cluster XM, step FX3 (`nir_fs.rs:9473`).
#[test]
#[ignore = "refused (Arithmetic: `bcsel` of an int-index compare with an undef arm); pinned by refusals_pinned"]
fn xm_mat2_dyn_static() {
    assert_matches("xm_mat2_dyn_static");
}

/// `shaders.indexing.tmp_array.float_dynamic_write_static_read_fragment`: a
/// `float[4]` local written at dynamic indices: the `ICMP_OR.s32.lt.m1` range
/// tree with `LSHIFT_OR/AND.i32`, then `MUX.v2i16`. Cluster XT, step FX3
/// (`nir_fs.rs:9473`).
#[test]
#[ignore = "refused (Arithmetic: `bcsel` of an `iand` of int-index compares); pinned by refusals_pinned"]
fn xt_float_dyn_static() {
    assert_matches("xt_float_dyn_static");
}

/// `shaders.indexing.vector_subscript.vec2_direct_write_dynamic_subscript_read_fragment`:
/// `tmp[ui_one]` of a `vec2`: the select chain of a dynamic vector subscript
/// (`ICMP_OR.s32.lt.m1` + `MUX.v2i16`). Cluster XV, step FX3
/// (`nir_fs.rs:9473`).
#[test]
#[ignore = "refused (Arithmetic: `bcsel` of an int-index compare with computed arms); pinned by refusals_pinned"]
fn xv_vec2_direct_dyn() {
    assert_matches("xv_vec2_direct_dyn");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_fsarx_")?.strip_suffix(".expect.json").map(str::to_string))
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
    assert_eq!(names, listed, "FS_WORDS does not list every deqp_fsarx_* reference");
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_fsarx_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_fsarx_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fsarx_{name}.trace"));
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
/// (the whole `MaliError` message, not a substring), each of [`DIFFERS`]
/// compiles and differs, each of [`LOWERED`] is byte-equal, and the three
/// lists cover every `deqp_fsarx_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_fsarx_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_fsarx_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_fsarx_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_fsarx_{name}"));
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
