// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A uniform array's element read at a run-time index from a uniform's
//! value (`u_arr[ui_one]`, from_ir/uniform_index.rs): the dEQP-GLES2
//! programs of `shaders.indexing.uniform_array.*_dynamic_read_*` through
//! the translation, the pass pipeline and the selection, as
//! deqp_measure_tests.rs `new_path` runs them, to Mesa 26.2.1's words
//! (tools/mali/testdata/<name>.expect.json: words, work registers and
//! preload of every region). The element is one `LD_PKA` from the block
//! in memory (select.rs `emit_load_ubo_at`) at the offset
//! `nir_opt_load_store_vectorize` parses into one term
//! (opt_load_store_vectorize.rs `parse_entry_offset`); the vec3 and vec4
//! programs combine two groups of loads in one block, which is order-free
//! there (`order_free`). The product does not take these programs yet
//! (its record has no block layout: product.rs `memory_loads`), so
//! tests/mali_snir_uniidx.rs cannot compare these words.

extern crate std;

use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use super::io_link::VaryingLink;
use super::pipeline::{self, Options, Variant};
use super::pipeline_tests::{link_places, refusal, shader_precisions, translated_at_ssa};
use super::select_tests::{self, Verdict};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::store;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

const NO_BINDS: &[(String, u8)] = &[];

/// The pairs, each with the stage that reads the array at a run-time
/// index (the other stage of each is Mesa's too).
const PAIRS: &[&str] = &[
    "deqp_uniarray_dyn_vec2_fs",
    "deqp_uniarray_dyn_vec3_fs",
    "deqp_uniarray_dyn_vec4_fs",
    "deqp_uniarray_dyn_vec2_vs",
    "deqp_uniarray_dyn_vec3_vs",
    "deqp_uniarray_dyn_vec4_vs",
    "deqp_res_runtime_index_float_dyn_vs",
];

fn testdata(name: &str) -> String {
    let p = format!("{}/tools/mali/testdata/{name}", repo_root!());
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

/// One stage of the pair through the path, against the reference.
fn stage_verdict(vs: &str, fs: &str, json: &str, stage: u32, buf: &mut [u8]) -> Verdict {
    let fp16 = [
        super::from_ir_tests::fp16_names(SHC_STAGE_VERTEX, vs),
        super::from_ir_tests::fp16_names(SHC_STAGE_FRAGMENT, fs),
    ];
    let places: Vec<_> = match link_places(vs, fs) {
        Ok((named, _, _)) => named.iter().map(|x| x.1).collect(),
        Err(e) => return Verdict::Refused(format!("the link's model: {e}")),
    };
    let _k = store::test_keep();
    let src = if stage == SHC_STAGE_VERTEX { vs } else { fs };
    let variants: &[Option<Variant>] =
        if stage == SHC_STAGE_VERTEX { &[Some(Variant::Position), Some(Variant::Varying)] } else { &[None] };
    let mut layout = super::super::fau::Layout::EMPTY;
    let mut vs_progs = Vec::new();
    for variant in variants {
        let arena = Arena::new(buf);
        let mut vsh = translated_at_ssa(&arena, SHC_STAGE_VERTEX, vs, fs, &fp16[0], NO_BINDS);
        let mut fsh = translated_at_ssa(&arena, SHC_STAGE_FRAGMENT, fs, vs, &fp16[1], NO_BINDS);
        let vs_prec = vsh.as_ref().ok().map(|s| shader_precisions(s, super::mode::SHADER_OUT));
        let fs_prec: Option<Vec<(u8, u8)>> = fsh
            .as_ref()
            .ok()
            .map(|s| shader_precisions(s, super::mode::SHADER_IN).iter().map(|x| (x.0, x.2)).collect());
        let link =
            VaryingLink { fs_precision: fs_prec.as_deref(), vs_precision: vs_prec.as_deref(), places: Some(&places) };
        let m = match super::super::lower_source(stage, src.as_bytes(), &[], &arena) {
            Ok(l) => l.module,
            Err(e) => return Verdict::Refused(format!("the old front end: {e:?}")),
        };
        if stage == SHC_STAGE_VERTEX {
            let Ok(vsh) = vsh.as_mut() else { return Verdict::Refused("the stage does not translate".to_string()) };
            let opts = Options { arch: 10, link };
            if let Err(e) = pipeline::vertex(vsh, fsh.as_mut().ok(), variant.expect("a variant"), &opts, None) {
                return Verdict::Refused(refusal(e));
            }
            match select_tests::variant_of(&m, vsh, &mut layout, &arena) {
                Ok(p) => vs_progs.push(p),
                Err(e) => return Verdict::Refused(e),
            }
        } else {
            let Ok(fsh) = fsh.as_mut() else { return Verdict::Refused("the stage does not translate".to_string()) };
            let opts = pipeline::FragmentOptions { arch: 10, link, nr_cbufs_for_fragcolor: 1 };
            let info = match pipeline::fragment(fsh, vsh.as_mut().ok(), &opts, None) {
                Ok(info) => info,
                Err(e) => return Verdict::Refused(refusal(e)),
            };
            return match select_tests::fs_program_of(&m, fsh, &info, &arena) {
                Ok(p) => select_tests::fragment_verdict(&p, json),
                Err(e) => Verdict::Refused(e),
            };
        }
    }
    select_tests::vertex_verdict(&vs_progs, json)
}

/// Both stages of every pair are Mesa's words.
#[test]
fn an_element_at_a_uniform_s_index_is_mesa_s_ld_pka() {
    let mut buf = std::vec![0u8; 32 << 20];
    let mut bad = Vec::new();
    for &name in PAIRS {
        let (vs, fs, json) = (
            testdata(&format!("{name}.vert")),
            testdata(&format!("{name}.frag")),
            testdata(&format!("{name}.expect.json")),
        );
        for (stage, what) in [(SHC_STAGE_VERTEX, "vs"), (SHC_STAGE_FRAGMENT, "fs")] {
            let v = stage_verdict(&vs, &fs, &json, stage, &mut buf);
            if v != Verdict::Equal {
                bad.push(format!("{name} {what}: {v:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The int, ivecN, bool and bvecN arrays read at a uniform's index
/// (tests/fixtures/mali_snir_uniidx_types/, tests/mali_snir_uniidx_types.rs):
/// the element's `LD_PKA`, a bool's narrowed by `nir_lower_io`'s `b2b1`.
const TYPED_PAIRS: &[&str] = &[
    "uniidx_int_fs",
    "uniidx_int_vs",
    "uniidx_ivec4_fs",
    "uniidx_ivec4_vs",
    "uniidx_bool_fs",
    "uniidx_bool_vs",
    "uniidx_bvec2_fs",
    "uniidx_bvec2_vs",
];

/// Both stages of every typed pair are Mesa's words.
#[test]
fn an_int_or_bool_element_at_a_uniform_s_index_is_mesa_s_ld_pka() {
    let fixture = |name: &str| {
        let p = format!("{}/tests/fixtures/mali_snir_uniidx_types/{name}", repo_root!());
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
    };
    let mut buf = std::vec![0u8; 32 << 20];
    let mut bad = Vec::new();
    for &name in TYPED_PAIRS {
        let (vs, fs, json) = (
            fixture(&format!("{name}.vert")),
            fixture(&format!("{name}.frag")),
            fixture(&format!("{name}.expect.json")),
        );
        for (stage, what) in [(SHC_STAGE_VERTEX, "vs"), (SHC_STAGE_FRAGMENT, "fs")] {
            let v = stage_verdict(&vs, &fs, &json, stage, &mut buf);
            if v != Verdict::Equal {
                bad.push(format!("{name} {what}: {v:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The matrix array pairs (tests/fixtures/mali_snir_uniidx_mat, from
/// aggregates.rs `uniform_select`).
const MATRIX_PAIRS: &[&str] =
    &["uniidx_mat2_fs", "uniidx_mat2_vs", "uniidx_mat3_fs", "uniidx_mat3_vs", "uniidx_mat4_fs", "uniidx_mat4_vs"];

/// Both stages of every matrix array pair are Mesa's words: each column
/// of the product is the element's `deref_array` at the index, read again
/// per term.
#[test]
fn a_matrix_array_element_at_a_uniform_s_index_is_mesa_s_ld_pka() {
    let fixture = |name: &str| {
        let p = format!("{}/tests/fixtures/mali_snir_uniidx_mat/{name}", repo_root!());
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
    };
    let mut buf = std::vec![0u8; 32 << 20];
    let mut bad = Vec::new();
    for &name in MATRIX_PAIRS {
        let (vs, fs, json) = (
            fixture(&format!("{name}.vert")),
            fixture(&format!("{name}.frag")),
            fixture(&format!("{name}.expect.json")),
        );
        for (stage, what) in [(SHC_STAGE_VERTEX, "vs"), (SHC_STAGE_FRAGMENT, "fs")] {
            let v = stage_verdict(&vs, &fs, &json, stage, &mut buf);
            if v != Verdict::Equal {
                bad.push(format!("{name} {what}: {v:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The mediump matrix array pairs and the grafted-vector pairs
/// (tests/fixtures/mali_snir_uniidx_mp, from_ir/matrix.rs
/// `convert_element_at_index` and `is_stored_lanes_read`).
const MEDIUMP_PAIRS: &[&str] = &[
    "uniidx_mp2_fs",
    "uniidx_mp2_vs",
    "uniidx_mp3_fs",
    "uniidx_mp3_vs",
    "uniidx_mp4_fs",
    "uniidx_mp4_vs",
    "uniidx_graft_highp_fs",
    "uniidx_graft_highp_vs",
    "uniidx_graft_mediump_fs",
    "uniidx_graft_mediump_vs",
];

/// Both stages of every mediump matrix array pair and grafted-vector pair
/// are Mesa's words: a 16-bit element is `f2f32` of each column read at
/// the index, ahead of the product; a grafted local's swizzle is the
/// product's vector.
#[test]
fn a_mediump_matrix_array_element_or_a_grafted_vector_at_a_uniform_s_index_is_mesa_s_ld_pka() {
    let fixture = |name: &str| {
        let p = format!("{}/tests/fixtures/mali_snir_uniidx_mp/{name}", repo_root!());
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
    };
    let mut buf = std::vec![0u8; 32 << 20];
    let mut bad = Vec::new();
    for &name in MEDIUMP_PAIRS {
        let (vs, fs, json) = (
            fixture(&format!("{name}.vert")),
            fixture(&format!("{name}.frag")),
            fixture(&format!("{name}.expect.json")),
        );
        for (stage, what) in [(SHC_STAGE_VERTEX, "vs"), (SHC_STAGE_FRAGMENT, "fs")] {
            let v = stage_verdict(&vs, &fs, &json, stage, &mut buf);
            if v != Verdict::Equal {
                bad.push(format!("{name} {what}: {v:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The structure uniform arrays read at a uniform's index
/// (tools/mali/testdata/deqp_snir_sdyn_*, tests/mali_snir_struct_dynidx.rs
/// `LOADED`; snir/from_ir/aggregate_uniform.rs `struct_reads`).
const STRUCT_PAIRS: &[&str] =
    &["deqp_snir_sdyn_sadi_fs", "deqp_snir_sdyn_sadi_vs", "deqp_snir_sdyn_amdi_fs", "deqp_snir_sdyn_amdi_vs"];

/// Both stages of every structure array pair are Mesa's words: the
/// member's `deref_struct` of the element's `deref_array` at the index,
/// one `LD_PKA` at `index * stride` plus the member's offset.
#[test]
fn a_struct_array_member_at_a_uniform_s_index_is_mesa_s_ld_pka() {
    let mut buf = std::vec![0u8; 32 << 20];
    let mut bad = Vec::new();
    for &name in STRUCT_PAIRS {
        let (vs, fs, json) = (
            testdata(&format!("{name}.vert")),
            testdata(&format!("{name}.frag")),
            testdata(&format!("{name}.expect.json")),
        );
        for (stage, what) in [(SHC_STAGE_VERTEX, "vs"), (SHC_STAGE_FRAGMENT, "fs")] {
            let v = stage_verdict(&vs, &fs, &json, stage, &mut buf);
            if v != Verdict::Equal {
                bad.push(format!("{name} {what}: {v:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
