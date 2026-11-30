// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_unif2_*` (plan #387, item unif-ref,
//! `docs/notes/mali-deqp-unif2.md`), in the form of `tests/mali_deqp_intval.rs`.
//! They are the uniform shapes of the dEQP-GLES2 shader pairs that no
//! `deqp_unitype_*` or `deqp_uniarray_*` reference covers (the note's section
//! 2 names the existing reference of each other shape). Drawn with
//! `tools/mali/drm_shim_ref.sh run` and `pan_ref_diff.py extract --draw
//! --attributes` (note, section 4), all with `--uniform-values`. The four
//! struct shapes (`arr_struct_array`, `fs_struct_uniform`,
//! `vs_mediump_struct`, `vs_struct_uniform`) were first drawn when `gl_ref.py`
//! could not set struct members (every uniform 0) and were redrawn with member
//! values (note, section 4a: only FAU data moved); `arr_struct_array` compiles
//! and is compared with those values, the other three are refused.
//!
//! `vs_mat_uniform` compiles byte-equal ([`LOWERED`]); the rest stay
//! `#[ignore]`d with their whole refusal ([`REFUSED`], asserted exactly by
//! `refusals_pinned`): the lowering that lifts one moves it in the same commit.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_unif2
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const LOOP_VS: &str = "Valhall: a loop in a vertex shader is not lowered yet";
/// `fs_other`'s fragment shader alone (glCompileShader, before the link
/// folds `b` and `c`): `d * b` of a uniform and a varying lane in one pair.
const FS_OTHER: &str = "Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane, or one declared highp, is not lowered yet";
/// The fragment colour `vec4(result, result, result, 1.0)` of a computed
/// `result` (the fclane broadcast, tests/mali_deqp_fclane.rs
/// `bcast_compare_*`): where the int and bool shapes stand once their
/// uniforms load, every vertex program of them byte-equal (plan #377
/// spike-uniform-rest3: nir.rs `array_element` of int and bool arrays,
/// `vs_b2f_and`, `vs_reduce`'s bvec2 arm; select.rs `UboLayout::fs16`).
const LANE: &str = "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// The references that compile byte-equal, without the `deqp_unif2_` prefix.
const LOWERED: &[&str] = &["arr_mat_array", "arr_struct_array", "fs_mat_uniform", "vs_mat_uniform"];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] = &[
    ("arr_bool_array", LANE),
    ("arr_int_array", LANE),
    ("fs_bool_uniform", LANE),
    ("fs_int_uniform", LANE),
    ("fs_other", FS_OTHER),
    ("fs_struct_uniform", LANE),
    ("vs_bool_uniform", LANE),
    /* the int uniform read as its word since plan #387 intval-vs16
     * (vs16-2); the loop it bounds is next */
    ("vs_int_uniform", LOOP_VS),
    ("vs_mediump_array", LANE),
    ("vs_mediump_struct", LANE),
    /* the struct's int member read as its word (vs16-2) and its compare
     * product lowered (plan #387 mali-train-3b: nir.rs `vs_reduce`'s
     * `ivec4 ==` and `vs_mask_tree`; the vertex words are Mesa's, measured
     * beside a fragment shader that reads the varying alone); the
     * fragment shader's colour is next */
    ("vs_struct_uniform", LANE),
];

#[test]
fn refusals_pinned() {
    let mut on_disk: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_unif2_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<&str> = LOWERED.iter().copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_unif2_* reference has no test here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_unif2_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(_) => changed.push(format!("{name}: now compiles; move it to LOWERED")),
            Err(e) => {
                if e != *refused {
                    changed.push(format!("{name}: the refusal changed to {e:?}"));
                }
            }
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

#[test]
fn vs_mat_uniform() {
    mali_ref::assert_matches("deqp_unif2_vs_mat_uniform");
}

/// A highp matrix varying plus a highp matrix uniform into the mediump
/// colour: the shader's floats are all highp, the highp path's (plan #387
/// item fclane-lower-1: a matrix local is not grafted, the loads stand in
/// slot order before `nir_opt_move` sinks them).
#[test]
fn fs_mat_uniform() {
    mali_ref::assert_matches("deqp_unif2_fs_mat_uniform");
}

/// `mediump mat3 u_var0[5]`, element 2 read: a plain mediump matrix array is
/// fp16, a column a load of its own (nir.rs `matrix_array`, step U8 of
/// docs/notes/mali-unif2-lowering.md as vsuarr's VA2; plan #387
/// mali-train-3b), `compare_mat3`'s product as Mesa's selects join it
/// (`vs_chain_step`) and the two halves of a word subtracted in one
/// `FADD_IMM.v2f16` (`vs_vectorize16`).
#[test]
fn arr_mat_array() {
    mali_ref::assert_matches("deqp_unif2_arr_mat_array");
}

/// The struct array's members of a nested struct array (`s[0].b[1].a`,
/// `s[0].b[1].b[0].x`): fp32 in the block whatever their precision, each
/// mediump read narrowed where read and the two words of one load paired
/// into one `V2F32_TO_V2F16` (nir.rs `vs_is_member32`, `pair_narrowings`;
/// select.rs `UboLayout::vs` keeps the unread members' words, a struct
/// member's split rows join). Compared with gl_ref.py's member values
/// (the redrawn reference, section 4a of the note).
#[test]
fn arr_struct_array() {
    let r = mali_ref::Reference::load("deqp_unif2_arr_struct_array");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "deqp_unif2_arr_struct_array: differs from its reference:\n{}", d.join("\n"));
}

/// An ignored test per refused reference: the byte-compare the lowering enables.
macro_rules! refused {
    ($($name:ident),* $(,)?) => {$(
        #[test]
        #[ignore = "refused: see REFUSED"]
        fn $name() {
            mali_ref::assert_matches(concat!("deqp_unif2_", stringify!($name)));
        }
    )*};
}

refused!(
    arr_bool_array,
    arr_int_array,
    fs_bool_uniform,
    fs_int_uniform,
    fs_other,
    fs_struct_uniform,
    vs_bool_uniform,
    vs_int_uniform,
    vs_mediump_array,
    vs_mediump_struct,
    vs_struct_uniform,
);
