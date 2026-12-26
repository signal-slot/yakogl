// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snsv_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa's words) on the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/nir/, issue #11251, docs/notes/mali-shader-nir.md).
//!
//! They are programs the path refused at the matrix constructor site of
//! src/shaderc/online/nir/from_ir/locals.rs (`SITE`). [`LOWERED`] names
//! each: the path compiles the program to Mesa's words, and the product is
//! byte-equal to the reference in every region. The last two, a
//! constructor of converted arguments (`mat2(bvec2, bvec2)`,
//! `mat2(int, ivec2, int)`), came with from_ir/mat_ctor.rs reading a
//! conversion of a variable's whole read as an argument
//! (tests/mali_snir_matctor.rs).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsv
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The refusal of the site these references were made for.
const SITE: &str = "glsl_to_nir: a matrix constructor (GLSL's mat_ctor and mat_ctor_vec temporaries; the IR does not keep the arguments)";

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_snsv_bool_mat2_vs",
    "deqp_snsv_bvec2x2_mat2_vs",
    "deqp_snsv_float4_mat2_fs",
    "deqp_snsv_float_mat3_fs",
    "deqp_snsv_int_ivec2_int_mat2_fs",
    "deqp_snsv_mat2_mat3_fs",
    "deqp_snsv_mat4_mat2_vs",
    "deqp_snsv_vec2_vec2_mat2_fs",
    "deqp_snsv_vec3_float_mat2_vs",
    "deqp_snsv_vec4x4_mat4_vs",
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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The site stays pinned: LOWERED pairs are not refused at it.
#[test]
fn no_lowered_reference_is_refused_at_the_site() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = program(&r.vs, &r.fs) {
            if e.contains(SITE) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused at the site:\n{}", bad.join("\n"));
}

/// The tables name every `deqp_snsv_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snsv_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = LOWERED.iter().map(|n| n.to_string()).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED names each deqp_snsv_* reference once");
}
