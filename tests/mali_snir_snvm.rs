// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snvm_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/nir/ and
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! snvm-refs measured the path refusing each of them in glsl_to_nir at
//! from_ir/vec_mat.rs with the text of from_ir/alu.rs, "a variable read
//! once for several users (v * m, or a built-in's expansion)": ten
//! dEQP-GLES2 `shaders.matrix.mul.*_highp_vecN_matN` programs of a highp
//! vector times a highp matrix (`vec2 * mat2`, `vec3 * mat3`,
//! `vec4 * mat4`, in the vertex or the fragment shader), the matrix a
//! `const` global, a uniform or an input. The lowp and mediump products
//! are tests/mali_snir_snsn.rs. At 32 bits `lower_precision` converts
//! nothing, so both operands are dereferences and `do_mat_op_to_vec` makes
//! no `mat_op_to_vec` temporary: from_ir/vec_mat.rs `highp_vec_mat` builds
//! `do_mul_vec_mat` alone, per column the vector's read, the column's, the
//! dot and its store to a lane of the 32-bit `flattening_tmp`. The
//! matrix's variable is made after the vector's first read, the order
//! `gl_nir_lower_packed_varyings` unpacks the inputs in
//! (`deqp_snvm_dyn_highp_v3m3_frag`, whose `mat3` and `vec3` varyings share
//! their slots).
//!
//! [`LOWERED`]: the path compiles the program to Mesa's words, and the
//! product (the GL core's compile and link, `mali_ref::outcome`) is
//! byte-equal to the reference in every region, the FAU words included.
//! [`REFUSED`]: none; a reference the path no longer lowers fails.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snvm
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_snvm_const_highp_v2m2_vert",
    "deqp_snvm_const_highp_v3m3_frag",
    "deqp_snvm_const_highp_v4m4_vert",
    "deqp_snvm_dyn_highp_v2m2_frag",
    "deqp_snvm_dyn_highp_v2m2_vert",
    "deqp_snvm_dyn_highp_v3m3_frag",
    "deqp_snvm_dyn_highp_v4m4_vert",
    "deqp_snvm_unif_highp_v2m2_frag",
    "deqp_snvm_unif_highp_v3m3_vert",
    "deqp_snvm_unif_highp_v4m4_frag",
];

/// The programs the path refuses, with its refusal: none.
const REFUSED: &[(&str, &str)] = &[];

/// The refusal of the site these references were made for.
const SITE: &str = "a variable read once for several users";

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

/// The site stays lowered: no stage of any reference is refused as a
/// variable read once for several users.
#[test]
fn no_reference_is_refused_at_the_shared_read_site() {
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
    assert!(bad.is_empty(), "refused at the alu.rs shared read site:\n{}", bad.join("\n"));
}

/// Each pinned refusal is still the path's.
#[test]
fn each_refused_pair_is_refused_as_pinned() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, want) in REFUSED {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Err(e) if e.contains(want) => {}
            Err(e) => bad.push(format!("{name}: refused as {e}, pinned {want}")),
            Ok(_) => bad.push(format!("{name}: the path compiles it now (move it to LOWERED)")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The tables name every `deqp_snvm_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snvm_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = LOWERED.iter().chain(REFUSED.iter().map(|r| &r.0)).map(|s| s.to_string()).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED and REFUSED name each deqp_snvm_* reference once");
}
