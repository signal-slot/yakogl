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
//! values (note, section 4a: only FAU data moved); `arr_struct_array`,
//! `fs_struct_uniform` and `vs_mediump_struct` compile and are compared
//! with those values, `vs_struct_uniform` compiles with other words than
//! Mesa's.
//!
//! `vs_mat_uniform` compiles byte-equal ([`LOWERED`]); the ones that compile
//! with other words than Mesa's are `#[ignore]`d in [`DIFFERS`]; the rest
//! stay `#[ignore]`d with their whole refusal ([`REFUSED`]). `refusals_pinned`
//! asserts both lists exactly: the lowering that lifts one moves it in the
//! same commit.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_unif2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `fs_other`'s fragment shader alone (glCompileShader, before the link
/// folds `b` and `c`): `d * b` of a uniform and a varying lane in one pair.
const FS_OTHER: &str = "Valhall: a mediump fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane, or one declared highp, is not lowered yet";

/// The references that compile byte-equal, without the `deqp_unif2_` prefix.
/// `vs_mediump_array` since plan #387 mali-train-5d, step F2C-1 (the select
/// chain over a `vec4` array's elements with the varying kept, nir_fs.rs
/// `Fs::chain_fold`). `arr_bool_array` and `arr_int_array` since plan #402
/// lower-fsunif5 (the 32-bit masks' chain times the kept varying paired
/// as `Fs::mix_product`'s, the narrowed lane's `MUX.v2i16`).
/// `fs_struct_uniform` since plan #402 lower-fsunif6 (`Fs::bool_product`'s
/// De Morgan pairs of member words). `vs_mediump_struct` since plan #435
/// fclane-uapi-lower (the members' checks paired, nir_fs.rs
/// `pair_members16`).
const LOWERED: &[&str] = &[
    "fs_struct_uniform",
    "vs_mediump_struct",
    "arr_bool_array",
    "arr_int_array",
    "arr_mat_array",
    "arr_struct_array",
    "fs_bool_uniform",
    "fs_int_uniform",
    "fs_mat_uniform",
    "vs_mat_uniform",
    "vs_mediump_array",
];

/// The references that compile with other words than Mesa's (plan #402
/// item lower-fsunif-rest, the colour of a 32-bit boolean's float times a
/// varying's lane): Mesa narrows the varying first (`FADD.f32 r0.h0`) and
/// selects with `MUX.v2i16 r0, 0x0, r0^.h00, mask.h00` where ours is a
/// 32-bit `CSEL.u32` then `FADD.f32 .h0`; `arr_int_array` also orders its
/// `ICMP_OR`/`ICMP_AND` pair differently (`arr_bool_array` and
/// `arr_int_array` byte-equal since lower-fsunif5), `vs_struct_uniform`'s
/// fragment program is a word longer.
const DIFFERS: &[&str] = &["vs_bool_uniform", "vs_struct_uniform"];

/// The references that compile with other words than Mesa's since plan
/// #377 lower-dynwrite (a select with one undef arm folded to its other
/// arm, the first `arr[i] = ...` store of `vs_int_uniform`'s loop): Mesa
/// keeps the mediump values at fp16 (vsunif V3), ours are fp32.
const DIFFERS_DYNWRITE: &[&str] = &["vs_int_uniform"];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] = &[("fs_other", FS_OTHER)];

#[test]
fn refusals_pinned() {
    let mut on_disk: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_unif2_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<&str> =
        LOWERED.iter().chain(DIFFERS).chain(DIFFERS_DYNWRITE).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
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
    for name in DIFFERS.iter().chain(DIFFERS_DYNWRITE) {
        let r = mali_ref::Reference::load(&format!("deqp_unif2_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) if mali_ref::differences(&r, &pair).is_empty() => {
                changed.push(format!("{name}: now byte-equal; move it to LOWERED"))
            }
            Ok(_) => {}
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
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

/// `{ bool m0; bvec4 m1; bool m2[3]; bvec4 m3[3]; }` compared member after
/// member in the fragment shader: the words' masks paired in
/// `Fs::bool_product`'s rounds, two `inot`s as the `inot` of their `ior`
/// (plan #402 lower-fsunif6). Compared with gl_ref.py's member values.
#[test]
fn fs_struct_uniform() {
    let r = mali_ref::Reference::load("deqp_unif2_fs_struct_uniform");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "deqp_unif2_fs_struct_uniform: differs from its reference:\n{}", d.join("\n"));
}

/// `struct { float m0; vec4 m1; }` compared member after member times the
/// kept varying: the members' fp32 words narrowed in pairs of Mesa's packed
/// words (`m0` with `m1.x`, `MKVEC.v2i16` of the misaligned `vec4`'s
/// halves), each vector's checks one `.v2f16` operation, the varying's
/// lane selected by the chain's mask (plan #435 fclane-uapi-lower,
/// nir_fs.rs `pair_members16`). Compared with gl_ref.py's member values.
#[test]
fn vs_mediump_struct() {
    let r = mali_ref::Reference::load("deqp_unif2_vs_mediump_struct");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "deqp_unif2_vs_mediump_struct: differs from its reference:\n{}", d.join("\n"));
}

/// `uniform bool u_var[3]`, `result *= compare_bool(u_var[i], true)` of
/// each element times the varying: the three 32-bit words' compares one
/// `iand` tree (plan #402 item lower-fsunif-rest, nir_fs.rs
/// `Fs::bool_product`).
#[test]
fn fs_bool_uniform() {
    mali_ref::assert_matches("deqp_unif2_fs_bool_uniform");
}

/// `uniform mediump int u_var[3]`, as [`fs_bool_uniform`] with
/// `compare_int`.
#[test]
fn fs_int_uniform() {
    mali_ref::assert_matches("deqp_unif2_fs_int_uniform");
}

/// `uniform mediump vec4 u_var[3]` compared element after element in both
/// stages: the fragment shader's select chain is one compare of one `fmax`
/// tree, `fmax(fmax(e2, e1), e0)`, and one `MUX.v2i16` of the varying's
/// lane (plan #387 mali-train-5d, step F2C-1; nir_fs.rs `Fs::chain_fold`).
#[test]
fn vs_mediump_array() {
    mali_ref::assert_matches("deqp_unif2_vs_mediump_array");
}

/// `uniform bool u_var[3]` and `uniform mediump int u_var[3]` compared in
/// both stages: the fragment shader's 32-bit masks paired as
/// `Fs::mix_product`'s, then `MUX.v2i16` of the narrowed varying (plan #402
/// lower-fsunif5).
#[test]
fn arr_bool_array() {
    mali_ref::assert_matches("deqp_unif2_arr_bool_array");
}

/// The `int` array of [`arr_bool_array`].
#[test]
fn arr_int_array() {
    mali_ref::assert_matches("deqp_unif2_arr_int_array");
}

/// An ignored test per reference that compiles with other words than Mesa's.
macro_rules! differs {
    ($($name:ident),* $(,)?) => {$(
        #[test]
        #[ignore = "differs: see DIFFERS"]
        fn $name() {
            mali_ref::assert_matches(concat!("deqp_unif2_", stringify!($name)));
        }
    )*};
}

differs!(vs_bool_uniform, vs_struct_uniform);
differs!(vs_int_uniform);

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

refused!(fs_other);
