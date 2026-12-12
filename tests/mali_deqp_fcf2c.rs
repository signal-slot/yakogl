// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fcf2c_*` (plan #387, item
//! fcf2c-refs, `docs/notes/mali-fcf2c-lowering.md`): step FC-F2C of the
//! lowering schedule, the `gl_FragColor` lanes that are the float of a
//! compare or boolean (fclane mechanism C: the uniform_api check colour
//! `result *= compare_T(u, K)`, the shapes S3, S4, S5 and S9 of
//! `docs/notes/mali-fclres-lowering.md`). `tests/mali_ref` does the compare.
//! Every pair is a dEQP-GLES2 case's verbatim (the host `deqp-gles2` .qpa of
//! `tools/mali/deqp-host-measure.sh` at 758a4bb0a), drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`). The step ids (F2C-1..F2C-7) are the note's.
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds the whole refusal text ([`REFUSED`]). The lowering step that lifts one
//! moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with other
//! words than Mesa's) in the same commit, drops its `#[ignore]` and updates the
//! note. `references_parse` checks every file and the fragment word count the
//! note quotes ([`FS_WORDS`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fcf2c
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_fcf2c_` prefix.
const LOWERED: &[&str] = &[
    /* Plan #387 mali-train-5d, step F2C-1: the chain of selects of dEQP's
     * uniform check, `result *= compare(u_var[i], K)` over the elements of
     * a `float` or `vec4` array, folded to one compare of one `fmax` tree
     * in Mesa's association (nir_fs.rs `Fs::chain_fold`, `chain_product`,
     * `chain_mask`). */
    "arr_float_initial_fs",
    "arr_vec4_fs",
    /* Plan #387 mali-train-5d, step F2C-4: the same chain over the texels
     * of a `sampler2D` array's look-ups (`Fs::chain_leaf`'s texel kind). */
    "arr_sampler2d_fs",
    /* Plan #387 mali-train-5d, step F2C-2: a `mat4`'s four columns joined
     * as Mesa's rules meet them, `fmax(fmax(c3, c2), fmax(c0, c1))`
     * (`Fs::cmp_product`'s chain one level up), and the chain over the
     * array's elements; the elements compared with 0.0 only. */
    "arr_mat4_initial_fs",
    /* Plan #387 mali-train-5d, step F2C-5: a product whose masks are
     * 16-bit compares and 32-bit booleans both, one mask in the pairing
     * Mesa's rules leave (nir_fs.rs `Fs::mix_product`), an `ivec ==
     * ivec(0)` as `umax` (`Fs::mask_op`); the arrangements of
     * `Fs::mix_measured` only. */
    "multi_basic_fs",
    "random_42",
    /* Plan #387 mali-train-5d, step F2C-7: a quotient of two integer
     * constants is folded before `nir_lower_idiv`'s sequence (nir_fs.rs
     * `Fs::idiv`), so the constant expression is one constant and the
     * colour the float of one integer compare. */
    "const_math_int_fs",
    /* Plan #387 mali-train-5d, step F2C-6 (in part): one bool word's `==
     * false` beside one float compare, the compare the first source of a
     * 16-bit `iand` whichever factor comes first (nir_fs.rs
     * `Fs::mix_product`). */
    "random_19",
    /* Plan #435 fclane-uapi-lower, step F2C-3 (step A of the uniform_api
     * lowering): a chain of checks of float struct members, the members'
     * fp32 words narrowed in pairs of Mesa's packed words and each
     * vector's checks one operation of two lanes (nir_fs.rs
     * `pair_members16`), the `fmax` tree of `Fs::chain_tree`. Drawn with
     * the members set (tests/mali_ref `STRUCT_VALUES`). */
    "nested_float_vec4_fs",
    "sia_float_vec4_fs",
    "struct_float_vec4_fs",
    "struct_mat4_mat2_fs",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] = &[("random_47", TEXT_LANE), ("random_50", TEXT_LANE), ("random_89", TEXT_LANE)];

const TEXT_LANE: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// The words of each reference's `fs.fragment` region (Mesa's fragment
/// program, the tail and the blend branch included).
const FS_WORDS: &[(&str, usize)] = &[
    ("arr_float_initial_fs", 11),
    ("arr_mat4_initial_fs", 56),
    ("arr_sampler2d_fs", 41),
    ("arr_vec4_fs", 26),
    ("const_math_int_fs", 11),
    ("multi_basic_fs", 39),
    ("nested_float_vec4_fs", 58),
    ("random_19", 15),
    ("random_42", 31),
    ("random_47", 45),
    ("random_50", 41),
    ("random_89", 48),
    ("sia_float_vec4_fs", 44),
    ("struct_float_vec4_fs", 19),
    ("struct_mat4_mat2_fs", 48),
];

/// F2C-1: uniform_api.value.initial.render.basic_array.float_fragment: `float u_var[3]` against 0.0, the chain of three `abs(u) < 0.05` folded to one `FMAX` tree and `FCMP_OR.v2f16.lt.f1`, then the broadcast colour.
#[test]
fn arr_float_initial_fs() {
    mali_ref::assert_matches("deqp_fcf2c_arr_float_initial_fs");
}

/// F2C-2: uniform_api.value.initial.render.basic_array.mat4_fragment: `mat4 u_var[3]`, Mesa's column-pair `FMAX` order over 48 lanes.
#[test]
fn arr_mat4_initial_fs() {
    mali_ref::assert_matches("deqp_fcf2c_arr_mat4_initial_fs");
}

/// F2C-4: uniform_api.value.assigned.by_pointer.render.basic_array.sampler2D_fragment: three `TEX_SINGLE` look-ups compared lane by lane, the texel `FMAX` trees, one compare.
#[test]
fn arr_sampler2d_fs() {
    mali_ref::assert_matches("deqp_fcf2c_arr_sampler2d_fs");
}

/// F2C-1: uniform_api.value.assigned.by_value.render.basic_array.vec4_fragment: `vec4 u_var[3]`, three `FMAX` reductions of `FADD_IMM.v2f16` pairs, one compare.
#[test]
fn arr_vec4_fs() {
    mali_ref::assert_matches("deqp_fcf2c_arr_vec4_fs");
}

/// F2C-7: shaders.constant_expressions.operators.math_int_fragment: an integer constant expression Mesa folds to one constant (`ICMP_OR.u32.eq.m1 r0, 0x7060504.b3, u2.w0`).
#[test]
fn const_math_int_fs() {
    mali_ref::assert_matches("deqp_fcf2c_const_math_int_fs");
}

/// F2C-5: uniform_api.value.assigned.by_pointer.render.multiple_basic.fragment: float, int and bool uniforms: `ICMP_OR`/`ICMP_AND.u32`, `CSEL.u32.gt`, `FCMP_OR.v2f16.lt.m1` widened by `S16_TO_S32`, `LSHIFT_AND.i32`, `MUX.v2i16`.
#[test]
fn multi_basic_fs() {
    mali_ref::assert_matches("deqp_fcf2c_multi_basic_fs");
}

/// F2C-3: uniform_api.value.assigned.by_pointer.render.nested_structs_arrays.float_vec4_fragment: nested structs and arrays, eight links.
#[test]
fn nested_float_vec4_fs() {
    mali_ref::assert_matches("deqp_fcf2c_nested_float_vec4_fs");
}

/// F2C-6: uniform_api.random.19: a bool uniform beside a float compare: `LSHIFT_OR.i32 .not`, `LSHIFT_AND.v2i16`, `MUX.v2i16`.
#[test]
fn random_19() {
    mali_ref::assert_matches("deqp_fcf2c_random_19");
}

/// F2C-5: uniform_api.random.42: `ivec2`/`ivec3` equalities to zero (`CSEL.u32.gt` maxima, `ICMP_OR.u32.eq.m1`) and a `mat4` element chain.
#[test]
fn random_42() {
    mali_ref::assert_matches("deqp_fcf2c_random_42");
}

/// F2C-6: uniform_api.random.47: `bvec` equalities as `LSHIFT_OR.i32` chains with `.not`, a texture compare.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn random_47() {
    mali_ref::assert_matches("deqp_fcf2c_random_47");
}

/// F2C-6: uniform_api.random.50: `ior` chains of bool words, `.not`, two fp16 compares ANDed by `LSHIFT_AND.v2i16`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn random_50() {
    mali_ref::assert_matches("deqp_fcf2c_random_50");
}

/// F2C-6: uniform_api.random.89: `iand(b, inot(c))` of bool words with two fp16 compares widened by `S16_TO_S32`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn random_89() {
    mali_ref::assert_matches("deqp_fcf2c_random_89");
}

/// F2C-3: uniform_api.value.assigned.by_pointer.render.struct_in_array.float_vec4_fragment: a struct array, six links.
#[test]
fn sia_float_vec4_fs() {
    mali_ref::assert_matches("deqp_fcf2c_sia_float_vec4_fs");
}

/// F2C-3: uniform_api.value.assigned.by_pointer.render.basic_struct.float_vec4_fragment: fp32 struct member words narrowed (`V2F32_TO_V2F16`, `MKVEC.v2i16` re-pairs), then the F2C-1 fold.
#[test]
fn struct_float_vec4_fs() {
    mali_ref::assert_matches("deqp_fcf2c_struct_float_vec4_fs");
}

/// F2C-3: uniform_api.value.assigned.by_pointer.render.basic_struct.mat4_mat2_fragment: `mat4`/`mat2` struct members, ten pair conversions.
#[test]
fn struct_mat4_mat2_fs() {
    mali_ref::assert_matches("deqp_fcf2c_struct_mat4_mat2_fs");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_fcf2c_")?.strip_suffix(".expect.json").map(str::to_string))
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
    assert_eq!(names, listed, "FS_WORDS does not list every deqp_fcf2c_* reference");
    let mut bad = Vec::new();
    for (name, fs_words) in FS_WORDS {
        let r = mali_ref::Reference::load(&format!("deqp_fcf2c_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_fcf2c_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_fcf2c_{name}.trace"));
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
/// lists cover every `deqp_fcf2c_*` reference on disk.
#[test]
fn refusals_pinned() {
    let on_disk = on_disk();
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_fcf2c_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_fcf2c_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_fcf2c_{name}"));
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
        let r = mali_ref::Reference::load(&format!("deqp_fcf2c_{name}"));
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
