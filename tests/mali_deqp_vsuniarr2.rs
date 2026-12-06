// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsuniarr2_*` reference (Mesa
//! 26.2.1 on drm-shim, plan #402 item `ref-vsuniarr2b`) against the Mali online
//! compiler: the `random` shape `tests/mali_deqp_vsuniarr.rs` leaves uncovered.
//! The refusal was `MaliError::UniformArray`, "a uniform array is not lowered
//! yet", in the vertex shader; none is left with it since plan #377
//! lower-vsuniarr2-struct (a mediump struct's matrix member narrowed word by
//! word and paired by load pieces, nir.rs `pair_narrowings`). The ones a
//! lowering takes run ([`MATCHED`]); the rest are `#[ignore]`d with their
//! refusal. `refusals_pinned` runs now and
//! holds each refusal's exact text, so a lowering must move its pin.
//!
//! HOST-ONLY measure at 670913e1 (`deqp-host-measure.sh --cases`, 19 cases of
//! `dEQP-GLES2.functional.uniform_api.random.*` that the board slices
//! `2026-11-24-t6-gles2-S{1..4}-8ff01055` refused with the vertex-shader
//! uniform-array refusal): all 19 refuse on the host, in five shapes of the
//! measure (bool_array 8, mat_array 5, int_array 3, array_in_struct 2,
//! struct_array 1). Each case is one program with a random mix of uniforms of
//! one dEQP type set, compared in the vertex shader (and, in some, in the
//! fragment shader too) to constants; unread elements are `// UNUSED`.
//! Cases that declare a sampler (`sampler2D`, `samplerCube`) are left out:
//! `gl_ref.py --uniform-values` does not set one, so Mesa gives no reference.
//!
//! | Reference | Case | The vertex shader's arrays and members | Read |
//! |---|---|---|---|
//! | `mat3_part` | random.10 | `mat3 u_var0[5]`, `ivec4 u_var1` | `u_var0[2]` alone |
//! | `struct_mat4_arr` | random.15 | struct `{float m0; mat4 m1[3]}`, `float`, `ivec3`, `float` | `m1[1]` alone |
//! | `mat2_struct` | random.17 | `mat2 u_var0[4]`, `mat3`, struct `{ivec2, bvec2}` | `u_var0[0]`, `[2]` |
//! | `mat4_mixed` | random.53 | `mat4 u_var0[3]`, `vec3`, two `int`, `bool` | every element |
//! | `struct_vec3_mat2` | random.57 | `mat3`, struct `{vec3; vec3 m0[1]; mat3; mat2 m3[3]}` | `m3[0]`, `m3[2]` |
//! | `ivec3_part` | random.66 | `ivec3 u_var0[2]` | `u_var0[1]` alone |
//! | `bvec3_part` | random.67 | `vec3`, `bvec3 u_var1[5]` | `u_var1[1]`, `[3]` |
//! | `struct_nested` | random.74 | `float`, `bool[4]`, `float[4]`, struct array `{bool, vec3, bvec4[2], mat3[4], ivec3}` | `m0[1]`: bool, `m3[2]`, `m4` |
//!
//! Past the eight: random.6, 24, 37, 61 (each declares a sampler) and
//! random.71, 75, 76, 77, 83, 94, 99 (the same kinds of arrays and members as
//! above, other sizes and values).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsuniarr2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `struct_nested`'s refusal, without the `Valhall: ` prefix: the fragment
/// shader's. Its vertex chain (a struct's `mat3` member beside boolean
/// leaves) is byte-equal since plan #377 lower-intval-uniapi (nir.rs
/// `vs_member16_measured`; tests/mali_deqp_intval_uniapi.rs compares the
/// vertex regions).
const FRAG_LANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// The references the compiler makes byte-equal: `mat3_part`, plan #387
/// mali-train-3b step VA2 (a plain mediump matrix array, nir.rs
/// `matrix_array`); `struct_mat4_arr` and `struct_vec3_mat2`, plan #377
/// lower-vsuniarr2-struct: a mediump struct's matrix member is narrowed a
/// word at a time where a mediump operation reads it, and the narrowings
/// pair by the load pieces alignment cuts and the vectorizer joins
/// (select.rs `UboLayout::load_of`, `join_loads`), not by column. A column
/// at an odd block word pairs across columns (`m1[1]` from word 17:
/// `V2F32_TO_V2F16` of words 20 and 21), a word alone is `FADD.f32 .h0`,
/// and `MKVEC.v2i16` rebuilds the column's pairs (nir.rs
/// `rebuild_together`). Both are drawn with their struct members set
/// (mali_ref `STRUCT_VALUES`). `bvec3_part` and `mat2_struct`, plan #377
/// lower-vsuniarr2-rest: the fragment shader's product of 16-bit compares
/// and 32-bit booleans is plan #387 F2C-5's mixed product (nir_fs.rs
/// `Fs::mix_product`); their two arrangements (a `vec3` compare then two
/// `bvec3` masks; two `mat2` and a `mat3` compared with zeros then a
/// `bvec2` mask) are let through by `Fs::mix_measured`, measured on these
/// two references only. `mat2_struct` was drawn with its struct members
/// set ([`assert_matches_members`]).
const MATCHED: &[&str] =
    &["bvec3_part", "mat2_struct", "mat3_part", "mat4_mixed", "struct_mat4_arr", "struct_vec3_mat2"];

/// The references that compile with other words than Mesa's: `ivec3_part`,
/// its vertex shader compiling since plan #387 mali-train-3b (nir.rs
/// `vs_reduce`'s `ivec3 == ivec3(0)`), its fragment colour since plan #402
/// lower-fsunif-rest (nir_fs.rs `Fs::bool_product`), which compares the
/// uniform words before Mesa's first `LD_VAR_BUF_IMM`.
const DIFFERS: &[&str] = &["ivec3_part"];

/// Every refused reference with its refusal.
const REFUSED: &[(&str, &str)] = &[("struct_nested", FRAG_LANE)];

/// [`mali_ref::assert_matches`] with the struct members set as gl_ref.py's
/// `--uniform-values` set them (the reference was drawn so; it is not in
/// `mali_ref::STRUCT_VALUES`).
fn assert_matches_members(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            let f = e.unwrap().file_name().into_string().unwrap();
            f.strip_prefix("deqp_vsuniarr2_")?.strip_suffix(".expect.json").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        REFUSED.iter().map(|(n, _)| *n).chain(MATCHED.iter().chain(DIFFERS).copied()).map(str::to_string).collect();
    listed.sort();
    assert_eq!(on_disk, listed, "every deqp_vsuniarr2_* reference has a test and a pin");
    let mut changed: Vec<String> = REFUSED
        .iter()
        .filter_map(|(name, text)| mali_ref::refusal_change(&format!("deqp_vsuniarr2_{name}"), text))
        .collect();
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_vsuniarr2_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) if mali_ref::differences(&r, &pair).is_empty() => {
                changed.push(format!("{name}: now byte-equal; move it to MATCHED"))
            }
            Ok(_) => {}
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// `uniform mediump mat3 u_var0[5]`: only `u_var0[2]` is read.
#[test]
fn mat3_part() {
    mali_ref::assert_matches("deqp_vsuniarr2_mat3_part");
}

/// A struct with `mat4 m1[3]`: only `m1[1]` is read.
#[test]
fn struct_mat4_arr() {
    mali_ref::assert_matches("deqp_vsuniarr2_struct_mat4_arr");
}

/// `uniform mediump mat2 u_var0[4]`: elements 0 and 2 are read.
#[test]
fn mat2_struct() {
    assert_matches_members("deqp_vsuniarr2_mat2_struct");
}

/// `uniform mediump mat4 u_var0[3]`, every element compared, beside scalars.
#[test]
fn mat4_mixed() {
    mali_ref::assert_matches("deqp_vsuniarr2_mat4_mixed");
}

/// A struct with `vec3 m0[1]` and `mat2 m3[3]`: `m3[0]` and `m3[2]` are read.
#[test]
fn struct_vec3_mat2() {
    mali_ref::assert_matches("deqp_vsuniarr2_struct_vec3_mat2");
}

/// `uniform mediump ivec3 u_var0[2]`: `u_var0[1]` is read.
#[test]
#[ignore = "differs: the fragment shader compares the uniform words before Mesa's LD_VAR_BUF_IMM; pinned by refusals_pinned"]
fn ivec3_part() {
    mali_ref::assert_matches("deqp_vsuniarr2_ivec3_part");
}

/// `uniform bvec3 u_var1[5]`: elements 1 and 3 are read.
#[test]
fn bvec3_part() {
    mali_ref::assert_matches("deqp_vsuniarr2_bvec3_part");
}

/// A struct array holding `bvec4 m2[2]`, `mat3 m3[4]`: three members are read.
#[test]
#[ignore = "refused in the fragment shader: a gl_FragColor lane (the product of compare_float, compare_bool, compare_mat3 and compare_ivec3); the vertex shader is byte-equal"]
fn struct_nested() {
    mali_ref::assert_matches("deqp_vsuniarr2_struct_nested");
}
