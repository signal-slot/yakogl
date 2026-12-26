// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snsa_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words, drawn with `--uniform-values`) on the Mali's shader
//! NIR path (feature `mali-shader-nir`, src/shaderc/online/nir/,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! snsite-a measured them refusing at "a sampler in a structure"
//! (from_ir/tex.rs `sampler_of`); later stops followed (a look-up beside a
//! uniform of the block, a built-in's call inside a condition, a structure
//! holding a sampler and a value of the block). All are lowered now, the
//! last an array of structures holding a sampler and a value of the block
//! (`shaders.struct.uniform.sampler_array_fragment`, `S s[2]`; plan #494's
//! cause SSV, tests/mali_snir_ssv.rs). All eight give Mesa's words on the
//! path ([`EQUAL`]), in every region but the FAU words, which the
//! product's record fills after the path.
//!
//! The product (the GL core's compile and link) gives Mesa's words for all
//! eight too, the FAU words included, with their struct members set as
//! gl_ref.py sets them (tests/mali_ref `STRUCT_VALUES` does not list
//! these, so the product is compared with `members_set` here). The old
//! walk's gaps the table named before (a gl_FragColor lane, and for
//! `samparr_frag` a mediump fragment shader uniform other than a float or a
//! vector) are not reached: the product takes the path's program.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsa
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// Every `deqp_snsa_*` reference: Mesa's words on the path and in the
/// product.
const EQUAL: &[&str] = &[
    /* uniform_api.info_query.array_in_struct.sampler2D_samplerCube_both */
    "deqp_snsa_array_in_struct_both",
    /* uniform_api.random.37: bvec2[5] and bool uniforms beside the
     * structure's look-ups */
    "deqp_snsa_random_37",
    /* uniform_api.random.51: structType1 {samplerCube m0; vec3 m1} */
    "deqp_snsa_random_51",
    /* uniform_api.random.82: bvec4, bvec2, bool[5], int beside the
     * structure's look-up, u_var3.m0[0], [1] and [3] unread */
    "deqp_snsa_random_82",
    /* shaders.struct.uniform.sampler_vertex: S {float a; vec3 b;
     * sampler2D c} */
    "deqp_snsa_sam_vert",
    /* shaders.struct.uniform.sampler_nested_fragment: S {float a; T
     * {sampler2D a; vec2 b} b; int c} */
    "deqp_snsa_samnest_frag",
    /* shaders.struct.uniform.sampler_array_fragment: S s[2], s[0].c
     * unread (cause SSV) */
    "deqp_snsa_samparr_frag",
    /* uniform_api.info_query.unused_uniforms.sampler2D_samplerCube_both:
     * u_var.m1, m2[*], m3[0] and m3[2] unread */
    "deqp_snsa_unused_both",
];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

/// The path's differences from the reference: every one but the FAU
/// words, which the product's record fills after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The product's differences from the reference, its struct members
/// compared with gl_ref.py's values (the references were drawn with
/// `--uniform-values`, which sets them).
fn product_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs)?;
    Ok(mali_ref::differences_members_but_cap(&r, &pair, true))
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_pair_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in EQUAL {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_pair_is_mesa_s_words_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in EQUAL {
        match product_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The table names every `deqp_snsa_*` reference on disk, once.
#[test]
fn the_table_names_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snsa_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = EQUAL.iter().map(|n| n.to_string()).collect();
    named.sort();
    assert_eq!(named, on_disk, "EQUAL names each deqp_snsa_* reference once");
}
