// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The uniform half of gles2-triage's group O6 (contract C-STRUCT-DYNIDX,
//! plan #494 item snir-struct-dynidx, issue #27010) on the Mali's shader
//! NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md): the dEQP-GLES2
//! `shaders.struct.uniform.*` programs that read an array of structures
//! held in a uniform at run-time indices. tests/mali_snir_sdyn_local.rs is
//! the local half; tests/mali_snir_struct_dloop.rs pins
//! `dynamic_loop_struct_array_vertex`.
//!
//! What they needed: GLSL keeps one dereference of the uniform for
//! `s[0].b[j].b[i].y` or `s[ui_one].b[ui_two].b[ui_zero + 1]`, its indices
//! evaluated from the last to the first, and glsl_to_nir reads it with one
//! `load_deref`, which `nir_lower_io` makes one `load_uniform` at the sum
//! of `index * stride` over the indices. The front end makes the read a
//! select over the last index among selects over the one before it, and
//! evaluates an inner index again for every element of the outer one
//! (lower.rs `uniform_leaf`); snir/from_ir/aggregate_uniform.rs
//! (`struct_reads`) takes that tree as the one dereference, the index of
//! each level made once (a member array's row, `s[0].b[1].b` of `vec2
//! b[2]`, counts its element as a link). A vertex shader's
//! `s[ui_two].a` is no longer the walk's `LoadUniformIdx`
//! (glsl.rs `struct_array_reads` runs for the walks alone).
//!
//! Each reference is the case's own program
//! (`tools/mali/testdata/deqp_snir_sdyn_<name>`, the case named in its
//! `.license`), drawn on Mesa 26.2.1's drm-shim with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_snir_sdyn_<name>
//! --instrument shim` from the sources of the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml). The programs are in three lists:
//!
//! - [`MESA_EQUAL`]: Mesa's words in both stages on the path (the FAU
//!   words are the product's record's, made after the path, so not
//!   compared there) and in the product (the GL core's compile and link
//!   under `mali-shader-nir`, `mali_ref::compile_pair`, every region and
//!   the FAU words, the members' values gl_ref.py set included). A counted loop's indices are constant once
//!   `nir_opt_loop_unroll` has run, and the reads are the FAU's. The
//!   nested uniform indices of `nested_struct_array_dynamic_index_*` make
//!   an address of several terms, which `nir_opt_load_store_vectorize`
//!   parses as Mesa does (opt_load_store_vectorize.rs
//!   `parse_entry_key_from_offset`, plan #494 item snir-lsv).
//! - [`CAPPED`]: the same, but for the kept loops' pass counter
//!   (src/shaderc/online/mali/snir/loop_cap.rs): the indices of
//!   `dynamic_loop_nested_struct_array_*` are the counters of loops bound
//!   by uniforms, so the addresses hold the loops' phis, whose low zero
//!   bits come from `get_phi_num_lsb` (range_analysis.rs).
//! - [`LOADED`]: an index read from a uniform; the read is one `LD_PKA`
//!   from the block in memory, which the product's record does not carry
//!   yet (snir/product.rs `memory_loads`, as tests/mali_snir_uniidx.rs's
//!   `LOADED`). The path translates them and stops at that record step,
//!   never earlier; the words up to it are compared with Mesa's by the
//!   lib test `a_struct_array_member_at_a_uniform_s_index_is_mesa_s_ld_pka`
//!   (src/shaderc/online/mali/snir/uniform_index_tests.rs).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_struct_dynidx
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// Mesa's words on the path and in the product: (reference, case under
/// `dEQP-GLES2.functional.shaders.struct.uniform.`).
const MESA_EQUAL: &[(&str, &str)] = &[
    ("lnsa_fs", "loop_nested_struct_array_fragment"),
    ("lnsa_vs", "loop_nested_struct_array_vertex"),
    ("nsadi_fs", "nested_struct_array_dynamic_index_fragment"),
    ("nsadi_vs", "nested_struct_array_dynamic_index_vertex"),
];

/// Mesa's words on the path and in the product but for the kept loops'
/// pass counter (src/shaderc/online/mali/snir/loop_cap.rs, the back end's
/// one DELIBERATE deviation, docs/notes/mali-loop-board-failures.md): the
/// bounds are uniforms, so Mesa keeps the loops. The path is compared
/// without the counter (`loop_cap::without`), the product with
/// `mali_ref::differences_members_but_cap`.
const CAPPED: &[(&str, &str)] = &[
    ("dlnsa_fs", "dynamic_loop_nested_struct_array_fragment"),
    ("dlnsa_vs", "dynamic_loop_nested_struct_array_vertex"),
];

/// Translated, stopped at the product's record of a load from memory.
const LOADED: &[(&str, &str)] = &[
    ("sadi_fs", "struct_array_dynamic_index_fragment"),
    ("sadi_vs", "struct_array_dynamic_index_vertex"),
    ("amdi_fs", "array_member_dynamic_index_fragment"),
    ("amdi_vs", "array_member_dynamic_index_vertex"),
];

/// The product's refusal of a program that loads from the block in
/// memory (snir/product.rs `memory_loads`).
const RECORD: &str =
    "the product's shader NIR program: a uniform load from memory (the record's block layout is not made)";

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

fn reference(name: &str) -> mali_ref::Reference {
    mali_ref::Reference::load(&format!("deqp_snir_sdyn_{name}"))
}

/// Each pair of `list` is Mesa's words on the path (`cap`: compiled
/// without the kept loops' pass counter) and in the product (the counter
/// left out of the compare where the path keeps a loop).
fn assert_mesa_equal(list: &[(&str, &str)], cap: bool) {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, case) in list {
        let r = reference(name);
        let path = if cap {
            yakogl::shaderc::online::mali::snir::loop_cap::without(|| program(&r.vs, &r.fs))
        } else {
            program(&r.vs, &r.fs)
        };
        match path {
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name} ({case}), the path:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name} ({case}): the path refuses: {e}")),
        }
        /* drawn with the members set (gl_ref.py), so compared with
         * them (mali_ref `differences_members`, not `STRUCT_VALUES`) */
        match mali_ref::compile_pair(&r.vs, &r.fs).map(|p| mali_ref::differences_members_but_cap(&r, &p, true)) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name} ({case}), the product:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name} ({case}): the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn counted_loop_indices_into_a_uniform_struct_array_are_mesa_s_words() {
    assert_mesa_equal(MESA_EQUAL, false);
}

/// The nested run-time indices of a dynamic loop: the address of a
/// `load_ubo` is a sum of terms, the loop counters' phis among them
/// (opt_load_store_vectorize.rs `parse_entry_key_from_offset`, the phi's
/// low zero bits from range_analysis.rs).
#[test]
fn dynamic_loop_indices_are_mesa_s_words_but_for_the_pass_counter() {
    assert_mesa_equal(CAPPED, true);
}

#[test]
fn a_uniform_s_index_into_a_uniform_struct_array_is_taken_up_to_the_record() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, case) in LOADED {
        let r = reference(name);
        match program(&r.vs, &r.fs) {
            /* the record made: the words must be Mesa's */
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name} ({case}):\n  {}", d.join("\n  ")));
                }
            }
            Err(e) if e == RECORD => {}
            Err(e) => bad.push(format!("{name} ({case}): refused before the record: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Every `deqp_snir_sdyn_*` reference on disk is in one of the lists, and
/// each names its case in its `.license`.
#[test]
fn every_reference_is_listed() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .expect("testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_snir_sdyn_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let all: Vec<(&str, &str)> = MESA_EQUAL.iter().chain(CAPPED).chain(LOADED).copied().collect();
    let mut listed: Vec<String> = all.iter().map(|(n, _)| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed);
    for (name, case) in &all {
        for ext in ["vert", "frag"] {
            let lic = std::fs::read_to_string(format!("{dir}/deqp_snir_sdyn_{name}.{ext}.license")).expect("licence");
            assert!(lic.contains(&format!("dEQP-GLES2.functional.shaders.struct.uniform.{case},")), "{name}.{ext}");
        }
    }
}
