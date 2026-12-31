// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//!
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references of INTVAL piece I1 (plan #435, item intval-lower-i1b): the
//! vertex shaders of `dEQP-GLES2.functional.uniform_api` whose product of
//! compares `v_vtxOut *= compare_vec4(texture2D(..), ..)` has texel leaves,
//! `tools/mali/testdata/deqp_ivtex_*` and `deqp_intval_uniapi_texmixed`,
//! `deqp_intval_uniapi_mixvec`. `tests/mali_ref` does the compare.
//!
//! Before this item every one of them was refused at nir.rs
//! `vs_chain_step` (the poisoned chain of more than three factors): a
//! look-up through a sampler that is a struct member was built at fp32
//! (the front end classes it High: it reads the struct's variable), so its
//! compares were 32-bit leaves no model of the chain takes. Mesa 26.2.1
//! narrows it at the store to `compare_vec4`'s mediump parameter and folds
//! the conversion into the look-up (`TEX_SINGLE...16`); nir.rs
//! `vs_tex_to_medium_local` does the same, and the leaves join the fp16
//! `fmax` tree the worklist model already gives. A sampler in an array of
//! structs takes Mesa's descriptor order (nir.rs `vs_sampler_key`: the
//! member's leaves over the array's elements, member by member).
//!
//! Every reference here reads a cube in its vertex shader: a build that
//! reports ES 2.0 reads it as the 2D array of its faces (`cube_noseam`,
//! docs/notes/mali-cube-noseam.md), other words than Mesa's, so the
//! byte-compares are ignored there and the ES 3.0 rows pin them.
//!
//! Plan #494 fix-vs-chain-member16 lets the chains beside a struct's
//! mediump matrix member into nir/chain_step.rs's mixed worklist model
//! (`vs_model_mixed`) whatever their leaf order: `rand25`'s and `rand94`'s
//! vertex shaders are byte-equal to Mesa's (their fragment shaders refuse),
//! `rand6` compiles on the old walks with other words (Mesa pushes the `mat4`
//! member's first word in another FAU slot, so its narrowings pair
//! otherwise), and
//! `rand21` and `rand79` stopped at the vertex NIR's node table (nir/nodes.rs
//! `MAX_NODES`: every statement's tree stayed in it).
//!
//! Plan #494 fix-vs-nodetable: the tree a statement's model replaces leaves
//! the table (nir/nodes.rs `Nir::leave`, its slot taken again by
//! `Nir::slot` once the table has no new one), so `rand21`, `rand3` and
//! `rand79` no longer meet it. None compiles yet: each stops at the gap
//! that stood behind the table, `rand21` at a uniform past the FAU's 128
//! words, `rand3` and `rand79` at an integer or boolean value
//! ([`REFUSED`]; [`node_table_not_met`]).
//!
//! Plan #435 intval-i2-nir: that integer or boolean value was the chain's
//! 33rd factor (nir/mask_chain.rs held 32). With the bound lifted, `rand3`
//! and `rand79` walk on to the node table again, now at their 47th and
//! 38th statement (tests/mali_deqp_c/mali_deqp_intval_i2.rs).
//!
//! A reference the compiler refuses is `#[ignore]`d and listed in
//! [`REFUSED`] with the gap that refused it when written (printed only);
//! `refusals_pinned` holds it to a gap's refusal or Mesa's words
//! (`mali_ref::unlowered_change`), and prints either; the lowering that lifts one
//! moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with other
//! words than Mesa's) in the same commit and drops its `#[ignore]`.
//! `deqp_intval_uniapi_texmixed` and `_mixvec` are pinned in
//! `tests/mali_deqp_c/mali_deqp_intval_uniapi.rs` and `tests/mali_deqp_c/mali_deqp_intval.rs` too.
//!
//! Both paths (the cfg `mali_snir` of build.rs): with the shader NIR path
//! `deqp_intval_uniapi_mixvec`, `_texmixed`, `rand29`, `rand82`, `rand94`,
//! `rand37`, `rand72`, `rand6`, `rand21`, `rand24`, `rand25`, `rand3` and
//! `rand79` ([`SNIR_LOWERED`]) are byte-equal and pinned so (the last two
//! since their translation fits the product's scratch arena, plan #630
//! arena-ssa and arena-chunk-srcs). The old walks keep every refusal
//! of [`REFUSED`] under `not(mali_snir)`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_deqp_nir mali_deqp_intval_i1::
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks --test mali_deqp_nir mali_deqp_intval_i1::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

#[cfg(not(mali_snir))]
const FRAG_LANE: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";
const TOO_LARGE: &str =
    "Valhall: a shader of more than 2048 IR values (or 1536 instructions before selection) is not lowered yet";
#[cfg(not(mali_snir))]
const UBO_FALLBACK: &str =
    "Valhall: a uniform past the FAU's 128 words (Mesa loads it from the UBO) is not lowered yet";

/// The byte-equal references (full names): the three below on both paths,
/// the others of [`SNIR_LOWERED`] with the shader NIR path.
const LOWERED: &[&str] = &["deqp_ivtex_arrinstruct", "deqp_ivtex_nested", "deqp_ivtex_structinarr"];

/// The references that compile with other words than Mesa's.
#[cfg(not(mali_snir))]
const DIFFERS: &[&str] = &["deqp_ivtex_rand6"];
#[cfg(mali_snir)]
const DIFFERS: &[&str] = &[];

/// With the shader NIR path (`cfg(mali_snir)`) these compile byte-equal to
/// Mesa's words (those of [`MEMBERS_SET`] with their struct members set, as
/// `mali_ref::differences_members(.., true)` compares them): tests
/// [`snir_byte_equal`] and [`snir_byte_equal_members`] pin them.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &[
    "deqp_intval_uniapi_mixvec",
    "deqp_intval_uniapi_texmixed",
    "deqp_ivtex_rand21",
    "deqp_ivtex_rand24",
    "deqp_ivtex_rand25",
    "deqp_ivtex_rand29",
    "deqp_ivtex_rand3",
    "deqp_ivtex_rand37",
    "deqp_ivtex_rand6",
    "deqp_ivtex_rand72",
    "deqp_ivtex_rand79",
    "deqp_ivtex_rand82",
    "deqp_ivtex_rand94",
];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// Those of [`SNIR_LOWERED`] whose reference was drawn with its struct
/// members set; [`snir_byte_equal`] compares the others as
/// `mali_ref::differences` does.
#[cfg(mali_snir)]
const MEMBERS_SET: &[&str] = &["deqp_ivtex_rand3", "deqp_ivtex_rand37", "deqp_ivtex_rand72"];

/// Every ignored reference with its whole `MaliError` message: the vertex
/// shader's (`TOO_LARGE`), or the fragment shader's once the vertex shader
/// compiles. With the shader NIR path the programs of [`SNIR_LOWERED`] are
/// out of it, and none is left: every one of them is in that list.
#[cfg(not(mali_snir))]
const REFUSED: &[(&str, &str)] = &[
    ("deqp_intval_uniapi_mixvec", FRAG_LANE),
    ("deqp_intval_uniapi_texmixed", FRAG_LANE),
    ("deqp_ivtex_rand21", UBO_FALLBACK),
    ("deqp_ivtex_rand24", FRAG_LANE),
    ("deqp_ivtex_rand25", FRAG_LANE),
    ("deqp_ivtex_rand29", FRAG_LANE),
    ("deqp_ivtex_rand3", TOO_LARGE),
    ("deqp_ivtex_rand37", FRAG_LANE),
    ("deqp_ivtex_rand72", FRAG_LANE),
    ("deqp_ivtex_rand79", TOO_LARGE),
    ("deqp_ivtex_rand82", FRAG_LANE),
    ("deqp_ivtex_rand94", FRAG_LANE),
];
#[cfg(mali_snir)]
const REFUSED: &[(&str, &str)] = &[];

/// A fragment shader that reads the cases' varying and nothing else.
const PLAIN_FS: &str = "varying mediump float v_vtxOut;\n\
    void main (void) { gl_FragColor = vec4(v_vtxOut, v_vtxOut, v_vtxOut, 1.0); }\n";

/// `uniform_api.info_query.array_in_struct.sampler2D_samplerCube_vertex`: a
/// struct of samplers and sampler arrays, eight `compare_vec4` of look-ups.
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn arrinstruct() {
    mali_ref::assert_matches("deqp_ivtex_arrinstruct");
}

/// `uniform_api.info_query.nested_structs_arrays.sampler2D_samplerCube_vertex`:
/// nested structs with sampler leaves, an array of structs among them
/// (Mesa's descriptor order 4, 6, 5, 7 for `m1.ms2[*]`).
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn nested() {
    mali_ref::assert_matches("deqp_ivtex_nested");
}

/// `uniform_api.info_query.struct_in_array.sampler2D_samplerCube_vertex`:
/// three structs of a `sampler2D` and a `samplerCube` (Mesa's descriptor
/// order 0, 3, 1, 4, 2, 5).
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn structinarr() {
    mali_ref::assert_matches("deqp_ivtex_structinarr");
}

/// `uniform_api.random.37`'s vertex shader (two struct-member look-ups,
/// five `compare_bvec2` and a `compare_bool`) is byte-equal to Mesa's: the
/// position and varying programs, their facts and FAU words. The fragment
/// shader is a plain one, since the case's own is still refused
/// ([`REFUSED`]); the fragment region is not compared.
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn rand37_vertex_matches() {
    let r = mali_ref::Reference::load("deqp_ivtex_rand37");
    let pair = mali_ref::compile_pair(&r.vs, PLAIN_FS).unwrap_or_else(|e| panic!("the vertex shader is refused: {e}"));
    let d: Vec<String> =
        mali_ref::differences_members(&r, &pair, true).into_iter().filter(|l| !l.starts_with("fs")).collect();
    assert!(d.is_empty(), "rand37's vertex shader differs from its reference:\n{}", d.join("\n"));
}

/// The vertex shader of `uniform_api.random.{n}`, whose own fragment shader
/// is still refused ([`REFUSED`]), against a plain one: byte-equal to
/// Mesa's position and varying programs, their facts and FAU words.
fn vertex_matches(n: u32) {
    let name = format!("deqp_ivtex_rand{n}");
    let r = mali_ref::Reference::load(&name);
    let pair = mali_ref::compile_pair(&r.vs, PLAIN_FS).unwrap_or_else(|e| panic!("the vertex shader is refused: {e}"));
    let d: Vec<String> = mali_ref::differences(&r, &pair).into_iter().filter(|l| !l.starts_with("fs")).collect();
    assert!(d.is_empty(), "{name}'s vertex shader differs from its reference:\n{}", d.join("\n"));
}

/// `uniform_api.random.25`: four structs of a `vec4`, two `ivec3`, a
/// `bvec3`, a `sampler2D` look-up and a `mat2` member, one chain of 24
/// factors beside the `mat2` members (plan #494 fix-vs-chain-member16).
#[test]
fn rand25_vertex_matches() {
    vertex_matches(25);
}

/// `uniform_api.random.94`: `compare_ivec2`, a struct's `mat4` and `mat2`
/// members and a `sampler2D` look-up; the `ivec2`'s `ICMP_OR.u32.eq` stands
/// before the products' `FCMP_OR.v2f16` (nir/model_mixed.rs
/// `move_compares16_late`). The same shaders as
/// tests/mali_deqp_c/mali_deqp_intvalvs.rs `rnd94_vertex_matches`.
#[test]
fn rand94_vertex_matches() {
    vertex_matches(94);
}

/// The vertex shader of `uniform_api.random.21` is not refused at the
/// vertex NIR's node table (plan #494 fix-vs-nodetable: a statement's
/// replaced tree leaves it); it is refused at a gap behind it
/// ([`REFUSED`]) or compiles. `.3` and `.79` met the table again once
/// their chains of more than 32 factors were taken (plan #435
/// intval-i2-nir, tests/mali_deqp_c/mali_deqp_intval_i2.rs).
#[test]
fn node_table_not_met() {
    let n = 21;
    let r = mali_ref::Reference::load(&format!("deqp_ivtex_rand{n}"));
    if let Err(e) = mali_ref::compile_pair(&r.vs, PLAIN_FS) {
        assert_ne!(e, TOO_LARGE, "random.{n}'s vertex shader meets the node table");
        assert!(mali_ref::is_gap(&e), "random.{n}: refused with no gap's message: {e}");
    }
}

/// `uniform_api.random.6`. The shader NIR path is byte-equal
/// ([`SNIR_LOWERED`]). The old walks compile it with other words than Mesa's
/// ([`DIFFERS`]): Mesa pushes the first word of `u_var4[0].m0[1]` (a
/// struct's `mat4`) in a later FAU slot (`FADD.f32 r1.h0, u23.w0, 0x0.neg`)
/// and pairs the column's words around it, where this build pushes the
/// member's words in order.
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
#[cfg_attr(all(not(mali_snir), not(feature = "report-es2")), ignore = "compiles with other words than Mesa's")]
fn rand6() {
    mali_ref::assert_matches("deqp_ivtex_rand6");
}

/// Of the differences `d` from reference `r`, those this build has to
/// answer for: in a build that reports ES 2.0 the fragment stage's alone for
/// a program whose vertex shader looks up a cube (read as six array layers
/// there, docs/notes/mali-cube-noseam.md); else every one.
#[cfg(mali_snir)]
fn es2_compared(r: &mali_ref::Reference, d: Vec<String>) -> Vec<String> {
    let layered = cfg!(feature = "report-es2") && r.vs.contains("textureCube");
    d.into_iter().filter(|d| !layered || d.starts_with("fs")).collect()
}

/// With the shader NIR path each of [`SNIR_LOWERED`] but those of
/// [`MEMBERS_SET`] is byte-equal to Mesa's words, whole pair.
#[cfg(mali_snir)]
#[test]
fn snir_byte_equal() {
    for name in SNIR_LOWERED.iter().filter(|n| !MEMBERS_SET.contains(n)) {
        let r = mali_ref::Reference::load(name);
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
        let d = es2_compared(&r, mali_ref::differences_but_cap(&r, &pair));
        assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
    }
}

/// Those of [`MEMBERS_SET`] are byte-equal with their struct members set
/// (`differences_members(.., true)`), whole pair.
#[cfg(mali_snir)]
#[test]
fn snir_byte_equal_members() {
    for name in MEMBERS_SET {
        let r = mali_ref::Reference::load(name);
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
        let d = es2_compared(&r, mali_ref::differences_members(&r, &pair, true));
        assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
    }
}

/// Refused by the old walks (see [`REFUSED`]); the shader NIR path has no
/// such reference, so the test is not built there.
#[cfg(not(mali_snir))]
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn refused_assert_matches() {
    for (name, _) in REFUSED {
        mali_ref::assert_matches(name);
    }
}

/// Each refused reference of [`REFUSED`] is refused as a gap or compiles to
/// Mesa's words, each of [`DIFFERS`] may also compile to other words
/// (`mali_ref::unlowered_change`, printed), and the lists cover every `deqp_ivtex_*` reference on disk and
/// the two `deqp_intval_uniapi_*` ones of I1.
#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_ivtex_"))
        .chain(["deqp_intval_uniapi_mixvec".to_string(), "deqp_intval_uniapi_texmixed".to_string()])
        .collect();
    on_disk.sort();
    let mut listed: Vec<&str> = LOWERED
        .iter()
        .chain(SNIR_LOWERED.iter())
        .chain(DIFFERS.iter())
        .copied()
        .chain(REFUSED.iter().map(|(n, _)| *n))
        .collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "an I1 reference has no test here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        changed.extend(mali_ref::unlowered_change(name, &mali_ref::outcome(name), mali_ref::Product::Equal, refused));
    }
    for name in DIFFERS {
        changed.extend(mali_ref::unlowered_change(
            name,
            &mali_ref::outcome(name),
            mali_ref::Product::Differs,
            "other words",
        ));
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
