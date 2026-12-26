// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The product's arch-7 compile ([`compile_pair`]) of the jm_ref scenes'
//! programs (tools/mali/panfrost/jm_ref/), held to what Mesa 26.2.1's
//! compiler says of the same programs on the G31: the push words, the
//! uniform block's rows and `ubo_count`, as read off the Renderer States
//! and uniform buffers of Mesa's frames. Those frames (`jm_ref/<scene>.mem`)
//! and the tests that hold the driver's to them (tools/mali/panfrost/tests/
//! jm_programs.rs, tests/gl_ref.rs) are not in this tree: they come with the
//! driver half. The sources of the programs are here.
//!
//! `cargo test -p yakogl-shaderc-mali --no-default-features --features
//! host-test,gpu-mali,shaderc-online,no-shader-table --lib product_bifrost`

extern crate std;
use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

use super::super::fau::FauWord;
use super::product_bifrost::{compile_pair, BiPush, BifrostProgram};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::mali_codegen::Sources;
use crate::shaderc::online::store;

/// The Mali-G31's GPU_ID (tools/mali/drm_shim_ref.sh --gpu g31).
const G31: u32 = 0x7093_0000;

fn jm_ref(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/panfrost/jm_ref").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

pub(super) fn compile(vs: &str, fs: &str) -> Result<BifrostProgram, String> {
    let _k = store::test_keep();
    let mut buf = vec![0u8; 64 << 20];
    let arena = Arena::new(&mut buf);
    compile_pair(Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, G31, &arena).map_err(|e| format!("{e:?}"))
}

/// The sysval words, component by component, slot after slot within a
/// component: the viewport's (scale and offset, x y z: Mesa's VS_PUSH of
/// the driver half's jm_programs.rs, scale x, offset x, scale y, ...) and the blend
/// constants' (a fragment shader's first slot, r g b a).
fn sysval_words(slots: u16, words: u16) -> Vec<BiPush> {
    (0..words).flat_map(|c| (0..slots).map(move |s| BiPush::Sysval { offset: 16 * s + 4 * c })).collect()
}

/// jm_ref/uniforms.vert reads a column of mvp at a run-time index, which
/// the shared front end does not translate yet: refused by name (the
/// scene is `REFUSED` in the driver half's tests/gl_ref.rs).
#[test]
fn a_matrix_column_at_a_run_time_index_is_refused() {
    let e = compile(&jm_ref("uniforms.vert"), &jm_ref("uniforms.frag")).expect_err("refused");
    assert!(e.contains("a select of a run-time index"), "{e}");
}

/// jm_ref/gl/uniform_array.{vert,frag}, whose frame the driver half's
/// tests/gl_ref.rs holds to Mesa's (jm_ref/gl/uniform_array.mem, which comes
/// with it): the vertex shader pushes the
/// viewport's words, mvp's 16 dwords and offs[0], idx and scale (front-end
/// dwords 16, 20, 22-23; Mesa pushes the run-time-indexed array's first
/// word and repeats the push of the variant's second run) and reads offs at
/// idx from its block in memory; the fragment shader pushes the blend
/// constants, tint as two fp16 words and k as one with no high half
/// (mediump); both name two uniform buffers.
#[test]
fn uniform_array_pushes_and_loads_the_block() {
    let p = compile(&jm_ref("gl/uniform_array.vert"), &jm_ref("gl/uniform_array.frag")).expect("compiles");
    let mut want = sysval_words(2, 3);
    let u = |d: u16| BiPush::Uniform(FauWord::Uniform { dword: d });
    want.extend((0..16).map(u));
    want.extend([20, 22, 23, 20, 22, 23].map(u));
    assert_eq!(p.vs.stage.push, want, "vertex push words");
    let rows: Vec<_> = p.vs.stage.ubo.iter().map(|r| (r.dword, r.word, r.comps, r.halves)).collect();
    assert_eq!(rows, [(0, 0, 16, false), (16, 16, 4, false), (20, 20, 1, false), (22, 21, 2, false)], "vertex block");
    let mut want = sysval_words(1, 4);
    want.extend(
        [
            FauWord::UniformHalves { lo: 0, hi: Some(1) },
            FauWord::UniformHalves { lo: 2, hi: Some(3) },
            FauWord::UniformHalves { lo: 4, hi: None },
        ]
        .map(BiPush::Uniform),
    );
    assert_eq!(p.fs.stage.push, want, "fragment push words");
    assert!(p.fs.stage.ubo.is_empty(), "the fragment block is pushed whole");
    assert_eq!((p.vs.stage.ubo_count, p.fs.stage.ubo_count), (2, 2));
}

/// A program without user uniforms keeps pf_tri's record: the sysvals
/// alone, two uniform buffers (the block's slot unused), no block.
#[test]
fn pf_tri_has_no_uniform_block() {
    let p = compile(&jm_ref("../tri/pf_tri.vert"), &jm_ref("../tri/pf_tri.frag")).expect("pf_tri compiles");
    assert_eq!(p.vs.stage.push, sysval_words(2, 3));
    assert_eq!(p.fs.stage.push, sysval_words(1, 4));
    assert!(p.vs.stage.ubo.is_empty() && p.fs.stage.ubo.is_empty());
    assert_eq!((p.vs.stage.ubo_count, p.fs.stage.ubo_count), (2, 2));
}

/// jm_ref's sampling programs (the driver half's jm_programs.rs `sampling_fs`, the
/// tex2d_vs record): one texture at descriptor index 0 in the stage that
/// samples, none in the other; an implicit-LOD fragment look-up needs the
/// quads' helper invocations, the vertex shader's level-0 one none.
#[test]
fn sampling_programs_read_index_0() {
    for (v, f, vs_tex, fs_tex, helper) in [
        ("../tri/pf_tri.vert", "tex2d.frag", 0, 1, true),
        ("../tri/pf_tri.vert", "texcube.frag", 0, 1, true),
        ("tex2d_vs.vert", "../tri/pf_tri.frag", 1, 0, false),
    ] {
        let p = compile(&jm_ref(v), &jm_ref(f)).unwrap_or_else(|e| panic!("{v} {f}: {e}"));
        assert_eq!(
            (p.vs.stage.textures, p.fs.stage.textures, p.fs.helper_threads),
            (vs_tex, fs_tex, helper),
            "{v} {f}"
        );
    }
}
