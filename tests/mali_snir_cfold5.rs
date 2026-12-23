// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_cfold5_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words; the remaining CONST_FOLD indexing modes of
//! dEQP-GLES2 functional.shaders.indexing.*, plan #435 item cfold5-refs)
//! on the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/nir/, issue #11251, docs/notes/mali-shader-nir.md).
//!
//! The `vecsub` modes read or write a vector's lane at a run-time index
//! (`tmp[i] = x`, `tmp[i]`, `i` a loop's or a uniform's). The path refused
//! the front end's selects for them as a `?:` at from_ir/int_bool.rs;
//! from_ir/lanes.rs makes them GLSL's `vector_insert` and
//! `vector_extract` as glsl_to_nir and nir_builder.h make them (the
//! insert's one `bcsel`, the extract's binary tree of `ilt`s).
//! [`no_reference_is_refused_as_a_select`] holds that site lowered for
//! all of them.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`REFUSED`]: the path refuses the program at a later site of its own
//!   (the reason); the product still compiles it.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_cfold5
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The refusal of the site the `vecsub` modes stopped at.
const SITE: &str = "a select (?: is an if in GLSL IR";

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_cfold5_idx_mat2_dloop_static",
    "deqp_cfold5_idx_mat2_sloop_sloop",
    "deqp_cfold5_idx_mat3_dloop_dyn",
    "deqp_cfold5_idx_mat3_sloop_dloop",
    "deqp_cfold5_idx_mat4_dloop_sloop",
    "deqp_cfold5_idx_tmp_vec2_dloop_dloop",
    "deqp_cfold5_idx_tmp_vec3_dloop_static",
    "deqp_cfold5_idx_tmp_vec3_sloop_sloop",
    "deqp_cfold5_idx_tmp_vec4_sloop_dyn",
    "deqp_cfold5_idx_varying_vec2_sloop_dyn",
    "deqp_cfold5_idx_varying_vec3_dloop_dloop",
    "deqp_cfold5_idx_varying_vec3_sloop_sloop",
    "deqp_cfold5_idx_varying_vec4_sloop_static",
    /* a vector's lane at a run-time index (from_ir/lanes.rs) */
    "deqp_cfold5_idx_vecsub_vec2_sloop_sloop",
    "deqp_cfold5_idx_vecsub_vec3_sloop_dyn",
    "deqp_cfold5_idx_vecsub_vec4_sloop_static",
];

/// A program the path still refuses past this site: its name and the
/// path's refusal when the test was written (a site of its own). The
/// product compiles each of them (the old walk), to other words than
/// Mesa's when the test was written.
struct Refused {
    name: &'static str,
    path: &'static str,
}

/// The programs the path still refuses, each at a later site of its own.
const REFUSED: &[Refused] = &[
    /* the fragment shader reads `var[ui_zero]`, an array varying at a
     * run-time index: an input load at a run-time offset, which
     * nir_lower_io_indirect_loads is not built for (the program's
     * refusal since the vertex shader passes the fragment shader's on,
     * tests/mali_snir_prroute2.rs) */
    Refused { name: "deqp_cfold5_idx_varying_vec4_dloop_dyn", path: "an IO access at a run-time offset" },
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

/// Every reference of the file, the lowered and the refused.
fn every_name() -> impl Iterator<Item = &'static str> {
    LOWERED.iter().copied().chain(REFUSED.iter().map(|r| r.name))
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

#[test]
fn each_refused_pair_stays_at_a_site_of_its_own() {
    let _one = serial();
    let mut bad = Vec::new();
    for r in REFUSED {
        let name = r.name;
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => println!("{name}: the product gives Mesa's words now"),
            Ok(d) => println!("{name}: the product differs: {}", d[0].lines().next().unwrap_or("")),
            Err(e) => bad.push(format!("{name}: the product refuses (it compiled): {e}")),
        }
        match path_differences(name) {
            Err(e) if e.contains(r.path) => println!("{name}: the path refuses: {e}"),
            Err(e) => println!("{name}: the path refuses at another site than {:?}: {e}", r.path),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The site stays lowered: no stage of any reference is refused as a
/// select (`?:`), the form a vector's lane at a run-time index took.
#[test]
fn no_reference_is_refused_as_a_select() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in every_name() {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = program(&r.vs, &r.fs) {
            if e.contains(SITE) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused at the int_bool select site:\n{}", bad.join("\n"));
}

/// The tables name every `deqp_cfold5_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_cfold5_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = every_name().map(str::to_string).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED and REFUSED name each deqp_cfold5_* reference once");
}
