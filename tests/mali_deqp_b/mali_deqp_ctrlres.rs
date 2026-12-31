// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_ctrlres_*` (plan #387, item
//! ctrlres-refs, `docs/notes/mali-ctrlres-lowering.md`): the `ControlFlow`
//! residue at the integration tip `349f989f`, the dEQP-GLES2 shapes of CT1
//! steps 3 and 4 (`docs/notes/mali-deqp-ctrlflow.md` section 5) and of the
//! new step CR1 (nested fragment `if`s) that no `deqp_ctrlflow_*`,
//! `deqp_cfdead_*` or `deqp_loops2_*` reference pins. Each pair is verbatim
//! from the `.qpa` of `tools/mali/deqp-host-measure.sh` (VK-GL-CTS
//! 93bca01), the dEQP case its `.license` names, drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610
//! drm-shim, `--uniform-values`); `.nir.sha` is from `tools/mali/nir_refs.sh`.
//! `tests/mali_ref` does the compare.
//!
//! A reference the compiler refuses is `#[ignore]`d. `contract` checks every
//! `deqp_ctrlres_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`LOWERED`] stays byte-equal, each of [`DIFFERS`] (compiles with other words
//! than Mesa's) keeps compiling, and every other one compiles or is refused as
//! a gap, never a back-end defect or a panic. The lowering step that lifts one
//! moves it to [`LOWERED`] or [`DIFFERS`] in the same commit, drops its
//! `#[ignore]` and updates the note. `references_parse` checks every file and
//! the fragment word count of [`FS_WORDS`].
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default Mali build) the
//! references of [`SNIR_LOWERED`] compile byte-equal to Mesa's: their tests
//! run there and `contract` keeps them byte-equal. What this file says of
//! them as refused or as compiling to other words is the old walks'
//! (`mali-old-walks`), which the ignores and lists under
//! `cfg(not(mali_snir))` hold.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_ctrlres::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references that compile byte-equal at the tip, without the
/// `deqp_ctrlres_` prefix. `vs_nested_long` (CT-4, plan #387 mali-train-5f):
/// its nested `if` writes only values a later store overwrites, so its
/// selects are dead and the flat `if` after it is the shader's only one.
///
/// `fs_ivec_uniform_eq` (plan #494 ctrl-fs-intcond): its `ivec4 ==` is the
/// 32-bit `iand` chain of lane compares, the colour joined at 32 bits
/// (walk_if.rs `sel32_lanes`).
///
/// `vs_side_over_limit` and `vs_peep_allfeat_10` (ctrl-vs-peephole64):
/// a vertex `if` side of more than the GL front end's 8 operations is
/// flattened under bifrost's limit of 64, its compare at the first select.
///
/// `vs_nested_bool` (plan #494 ctrl-vs-nested): the else-if ladder `if (c)
/// .. else if (x) v = y;` whose then side leaves `v` as it was is Mesa's
/// collapsed `if (x && !c)`, one select per lane on the `iand` of the masks
/// (nir/ifs.rs `vs_collapse`).
const LOWERED: &[&str] = &[
    "vs_nested_long",
    "fs_ivec_uniform_eq",
    "vs_side_over_limit",
    "vs_peep_allfeat_10",
    "vs_nested_bool",
    /* plan #494 fix-fsopform-twins: byte-equal since fix-fsopform-admit's
     * measure; its test no longer ignored (cdf62204b) */
    "vs_one_side_lane",
    "vs_peep_comb_10",
];

/// The references the old walks compile with other words than Mesa's.
/// `vs_peep_cond_96`: compiles at main as well, its flattened `if` equal;
/// the `vec4(..) - f.stpq` after it is `FADD.v2f16 -c, f` where Mesa has
/// `FADD.v2f16 c, -f`, the constants pushed in the other order (not
/// control flow).
const DIFFERS: &[&str] = &["vs_peep_cond_96"];

/// The references the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's and the old walks
/// (`mali-old-walks`) do not: their tests are ignored on the old walks only.
const SNIR_LOWERED: &[&str] = &[
    "fs_float_cond_bvec_else",
    "fs_float_ne_const_nested",
    "fs_int_elseif_nested",
    "fs_int_nested_bool",
    "fs_int_uniform_colours",
    "fs_int_uniform_dead_bvec",
    "fs_ivec4_eq_else_colour",
    "fs_ivec_nested",
    "fs_struct_nested_select",
    "vs_nested_int_bool",
    "vs_peep_cond_96",
];

/// [`LOWERED`], and [`SNIR_LOWERED`] on the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let mut v = LOWERED.to_vec();
    if cfg!(mali_snir) {
        v.extend_from_slice(SNIR_LOWERED);
    }
    v
}

/// `list` without the references of [`SNIR_LOWERED`] when the shader NIR path is
/// in the product: the old walks' verdicts.
fn old_walks_only(list: &[&'static str]) -> Vec<&'static str> {
    let snir: &[&str] = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    list.iter().copied().filter(|n| !snir.contains(n)).collect()
}

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("fs_float_cond_bvec_else", 37),
    ("fs_float_ne_const_nested", 26),
    ("fs_int_elseif_nested", 33),
    ("fs_int_nested_bool", 25),
    ("fs_int_uniform_colours", 13),
    ("fs_int_uniform_dead_bvec", 15),
    ("fs_ivec4_eq_else_colour", 19),
    ("fs_ivec_nested", 22),
    ("fs_ivec_uniform_eq", 41),
    ("fs_struct_nested_select", 21),
    ("vs_nested_bool", 7),
    ("vs_nested_int_bool", 7),
    ("vs_nested_long", 7),
    ("vs_one_side_lane", 13),
    ("vs_peep_allfeat_10", 7),
    ("vs_peep_comb_10", 7),
    ("vs_peep_cond_96", 7),
    ("vs_side_over_limit", 9),
];

/// `dEQP-GLES2.functional.shaders.random.conditionals.fragment.92` (CT1 step 3; refused at `nir_fs.rs:5619`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn fs_float_cond_bvec_else() {
    mali_ref::assert_matches("deqp_ctrlres_fs_float_cond_bvec_else");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.fragment.39` (CT1 step 3; refused at `nir_fs.rs:5578`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn fs_float_ne_const_nested() {
    mali_ref::assert_matches("deqp_ctrlres_fs_float_ne_const_nested");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.fragment.94` (step CR1; refused at `nir_fs.rs:5578`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn fs_int_elseif_nested() {
    mali_ref::assert_matches("deqp_ctrlres_fs_int_elseif_nested");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.fragment.88` (step CR1; refused at `nir_fs.rs:5603`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn fs_int_nested_bool() {
    mali_ref::assert_matches("deqp_ctrlres_fs_int_nested_bool");
}

/// `dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.41` (CT1 step 3; refused at `nir_fs.rs:5603`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: differs in fs.fragment; checked by contract")]
fn fs_int_uniform_colours() {
    mali_ref::assert_matches("deqp_ctrlres_fs_int_uniform_colours");
}

/// `dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.68` (CT1 step 3; refused at `nir_fs.rs:5654`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn fs_int_uniform_dead_bvec() {
    mali_ref::assert_matches("deqp_ctrlres_fs_int_uniform_dead_bvec");
}

/// `dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.4` (CT1 step 3; refused at `nir_fs.rs:5578`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn fs_ivec4_eq_else_colour() {
    mali_ref::assert_matches("deqp_ctrlres_fs_ivec4_eq_else_colour");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.fragment.82` (step CR1; refused at `nir_fs.rs:5578`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn fs_ivec_nested() {
    mali_ref::assert_matches("deqp_ctrlres_fs_ivec_nested");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.fragment.23`: byte-equal
/// since plan #494 ctrl-fs-intcond.
#[test]
fn fs_ivec_uniform_eq() {
    mali_ref::assert_matches("deqp_ctrlres_fs_ivec_uniform_eq");
}

/// `dEQP-GLES2.functional.shaders.struct.local.nested_conditional_assignment_fragment` (CT1 step 3; refused at `nir_fs.rs:5654`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn fs_struct_nested_select() {
    mali_ref::assert_matches("deqp_ctrlres_fs_struct_nested_select");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.vertex.6` (CT1 step 4;
/// the collapsed else-if ladder, nir/ifs.rs `vs_collapse`).
#[test]
fn vs_nested_bool() {
    mali_ref::assert_matches("deqp_ctrlres_vs_nested_bool");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.vertex.79` (CT1 step 4):
/// its ladder collapses, then its varying lanes 1 and 3 hold one select,
/// which Mesa stores twice (refused as `VaryingDuplicate`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn vs_nested_int_bool() {
    mali_ref::assert_matches("deqp_ctrlres_vs_nested_int_bool");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.vertex.82` (CT1 step 4: the nested `if` is dead).
#[test]
fn vs_nested_long() {
    mali_ref::assert_matches("deqp_ctrlres_vs_nested_long");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.combined.66` (CT1 step 4; refused at `nir.rs:5223`).
#[test]
fn vs_one_side_lane() {
    mali_ref::assert_matches("deqp_ctrlres_vs_one_side_lane");
}

/// `dEQP-GLES2.functional.shaders.random.all_features.vertex.10`: a vertex
/// `if` side over 8 operations, flattened ([`LOWERED`]).
#[test]
fn vs_peep_allfeat_10() {
    mali_ref::assert_matches("deqp_ctrlres_vs_peep_allfeat_10");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.combined.10`
/// (the same pair as `deqp_constres_n3_cond_combined_10`): its `if` over 8
/// operations is flattened, and the varying `a` its dropped side computes is
/// a link constant the fragment shader's `fmul(a, -1.0)` negates, as Mesa's
/// `fneg` before the link does ([`LOWERED`]).
#[test]
fn vs_peep_comb_10() {
    mali_ref::assert_matches("deqp_ctrlres_vs_peep_comb_10");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.vertex.96`: compiles,
/// the vertex shader differs ([`DIFFERS`]).
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: differs in the vertex shader's constant subtraction")]
fn vs_peep_cond_96() {
    mali_ref::assert_matches("deqp_ctrlres_vs_peep_cond_96");
}

/// `dEQP-GLES2.functional.shaders.random.conditionals.combined.30`: a then
/// side of more than 8 IR operations, flattened as bifrost's second
/// `nir_opt_peephole_select` (limit 64) does ([`LOWERED`]).
#[test]
fn vs_side_over_limit() {
    mali_ref::assert_matches("deqp_ctrlres_vs_side_over_limit");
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
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_ctrlres_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_ctrlres_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_ctrlres_{name}.trace"));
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

/// The contract of every `deqp_ctrlres_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_ctrlres_", &lowered(), &old_walks_only(DIFFERS));
}
