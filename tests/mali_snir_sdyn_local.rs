// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The local half of gles2-triage's group O6 (contract C-STRUCT-DYNIDX,
//! plan #494, issue #27010) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md): the
//! dEQP-GLES2 `shaders.struct.local.*` programs that read an array of
//! structures held in a local at a run-time index, and those that compare
//! local structures of several slots with `==` and `!=`.
//!
//! What the last of them needed: `nested_struct_array_dynamic_index_*`
//! read `S s[2]` (`S` holding a `T b[3]`, `T` a `vec2 b[2]`) at up to
//! three run-time indices in one chain (`s[ui_one].b[ui_two].b[ui_zero+1]`,
//! 2 x 3 x 2 elements, past nir_lower_indirect_derefs_to_if_else_trees'
//! 8), so Panfrost keeps `s` in the thread's scratch memory
//! (bifrost_nir.c:975-1006). nir_lower_vars_to_explicit_types now lays
//! out a structure the translation made with every field in declaration
//! order (from_ir/aggregates.rs marks a local's structure whole): each
//! field at its natural alignment, the structure's size a multiple of its
//! most aligned field's (`glsl_get_explicit_type_for_size_align`), and
//! nir_lower_explicit_io adds a field's offset to its parent's address
//! (src/shaderc/online/nir/lower_explicit_io.rs). nir_opt_shrink_vectors
//! trims a `load_scratch` to the lanes read, as Mesa's list does
//! (src/shaderc/online/nir/opt_shrink_vectors.rs).
//!
//! The other programs were Mesa's words on the path already (the
//! translation of tests/mali_snir_structidx.rs, tests/mali_snir_snsl.rs);
//! they are pinned here beside them. The `loop_*` and `dynamic_loop_*`
//! programs of the group are tests/mali_snir_structidx.rs's.
//!
//! Each reference is the case's own program
//! (`tools/mali/testdata/deqp_snir_sdynl_<name>`, the case named in its
//! `.license`), drawn on Mesa 26.2.1's drm-shim with `tools/mali/deqp_ref.sh
//! <vert> <frag> tools/mali/testdata/deqp_snir_sdynl_<name> --instrument
//! shim` from the sources of the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml). Each must be Mesa's words in both stages on the
//! path (the FAU words are the product's record's, made after the path,
//! so not compared there) and in the product (the GL core's compile and
//! link under `mali-shader-nir`, `mali_ref::outcome`, every region and the
//! FAU words).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_sdyn_local
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs read at a run-time index: (reference, case under
/// `dEQP-GLES2.functional.shaders.struct.local.`).
const DYNAMIC_INDEX: &[(&str, &str)] = &[
    ("sadi_fs", "struct_array_dynamic_index_fragment"),
    ("sadi_vs", "struct_array_dynamic_index_vertex"),
    ("amdi_fs", "array_member_dynamic_index_fragment"),
    ("amdi_vs", "array_member_dynamic_index_vertex"),
    ("nsadi_fs", "nested_struct_array_dynamic_index_fragment"),
    ("nsadi_vs", "nested_struct_array_dynamic_index_vertex"),
];

/// The programs comparing local structures of several slots.
const COMPARES: &[(&str, &str)] = &[
    ("beq_fs", "basic_equal_fragment"),
    ("beq_vs", "basic_equal_vertex"),
    ("bne_fs", "basic_not_equal_fragment"),
    ("bne_vs", "basic_not_equal_vertex"),
    ("neq_fs", "nested_equal_fragment"),
    ("neq_vs", "nested_equal_vertex"),
    ("nne_fs", "nested_not_equal_fragment"),
    ("nne_vs", "nested_not_equal_vertex"),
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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Each program of `list` is Mesa's words on the path and in the product;
/// the failures otherwise.
fn assert_mesa_equal(list: &[(&str, &str)]) {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, case) in list {
        let full = format!("deqp_snir_sdynl_{name}");
        let r = mali_ref::Reference::load(&full);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name} ({case}), the path:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name} ({case}): the path refuses: {e}")),
        }
        match mali_ref::outcome(&full) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name} ({case}), the product:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name} ({case}): the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn local_struct_arrays_at_run_time_indices_are_mesa_s_words() {
    assert_mesa_equal(DYNAMIC_INDEX);
}

#[test]
fn compares_of_local_structures_are_mesa_s_words() {
    assert_mesa_equal(COMPARES);
}

/// Every `deqp_snir_sdynl_*` reference on disk is in one of the lists,
/// and each names its case in its `.license`.
#[test]
fn every_reference_is_listed() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .expect("testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_snir_sdynl_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = DYNAMIC_INDEX.iter().chain(COMPARES).map(|(n, _)| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed);
    for (name, case) in DYNAMIC_INDEX.iter().chain(COMPARES) {
        for ext in ["vert", "frag"] {
            let lic = std::fs::read_to_string(format!("{dir}/deqp_snir_sdynl_{name}.{ext}.license")).expect("licence");
            assert!(lic.contains(&format!("dEQP-GLES2.functional.shaders.struct.local.{case},")), "{name}.{ext}");
        }
    }
}
