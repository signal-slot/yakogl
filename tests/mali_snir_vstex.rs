// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) on the texture look-ups of a vertex
//! shader: the dEQP-GLES2 `shaders.texture_functions.vertex.*` programs,
//! `texture2D`, `texture2DProj`, `texture2DLod`, `texture2DProjLod`,
//! `textureCube` and `textureCubeLod` in the vertex shader (issue #31799).
//!
//! The selection refused them at two stops, "a texture look-up in a vertex
//! shader" (`emit_tex`) and, for a cube look-up, "an intrinsic other than
//! the vertex ones of step 1" (its `cubeface_pan`, `cube_ssel_pan` and
//! `cube_tsel_pan`). Mesa's `bi_emit_tex_valhall` (bifrost_compile.c:3489)
//! and the cube intrinsics of `bi_emit_intrinsic` (:2109-2137) take every
//! stage; a vertex look-up without a level gets the zero one
//! (`nir_lower_tex`'s `lower_invalid_implicit_lod`), one with a level reads
//! it as the explicit LOD. snir/select.rs follows them; this test pins the
//! words of each program, so a vertex look-up with and without an explicit
//! level, 2D and cube, is Mesa's on the path.
//!
//! Each program is Mesa 26.2.1's in words and facts (the FAU words are the
//! product's record's, made after the path). The fixtures are
//! `tests/fixtures/mali_snir_vstex/<name>.{vert,frag,expect.json}`: each
//! pair verbatim from the DEQP_ES2_PROGRAMS harvest (tools/cts/deps.toml;
//! the case is named in its `.license`), each `expect.json` drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <out> --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_vstex
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;
use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs, by their dEQP-GLES2 `shaders.texture_functions.vertex`
/// case name.
const PROGRAMS: &[&str] = &[
    "texture2d",
    "texture2dproj_vec3",
    "texture2dproj_vec4",
    "texture2dlod",
    "texture2dprojlod_vec3",
    "texture2dprojlod_vec4",
    "texturecube",
    "texturecubelod",
];

/// Fixture `name` of `tests/fixtures/mali_snir_vstex/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_vstex");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: true,
    }
}

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let p = match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    /* the programs read no uniform but the sampler: no rows */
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

/// Every program is taken and is Mesa's words.
#[test]
fn each_vertex_look_up_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in PROGRAMS {
        let r = load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                /* the FAU words are the record's (mali::record fills them
                 * from the program's layout after the path) */
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name}:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
