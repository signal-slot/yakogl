// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) builds a stage that looks a texture up
//! and also reads a uniform of the block. The translation refused it ("a
//! look-up and a uniform of the block", #25284 J1): the IR lists the
//! samplers after the block's uniforms, so where Mesa declares the sampler
//! among them is lost. No word depends on that place (from_ir/tex.rs, the
//! file's head): st/mesa gives an opaque uniform no parameter storage
//! (`add_parameter`, gl_nir_link_uniforms.c:745-747), so the block's
//! offsets are those of its non-opaque uniforms in their order, and a
//! sampler takes the next sampler unit in the samplers' own order
//! (`st_nir_assign_uniform_locations`; nir/io_link.rs `lower_uniforms`),
//! which `sampler_var` still checks.
//!
//! Each program here is a dEQP-GLES2 program that stopped there and is now
//! Mesa 26.2.1's words and facts on the path (the FAU words are the
//! product's record's, made after the path)
//! (`tools/mali/testdata/<name>.expect.json`, drawn by the gather and ref
//! stages of tools/mali/corpus_diff.py, the drm-shim draw of
//! tools/mali/deqp_ref.sh), and `deqp_snsc_tex24`, the reference
//! snir-m4forms left at this stop. The path is reached here through
//! `snir::product::compile_program`.
//!
//! The other programs that stopped there stop elsewhere now (measured with
//! tools/mali/snir_deqp.py at the commit of this file; the step named first,
//! a stage that waits on the other's translation left out):
//!
//! - samplers looked up first in another order than their declarations'
//!   (#25284, snir-tex-sorder): shaders.random.all_features.fragment.4,
//!   .54; shaders.random.texture.fragment.1, .2, .3, .55, .73, .139;
//!   shaders.random.texture.vertex.1, .4
//! - a built-in's call inside an if's condition, mediump or read more than
//!   once (its _retval): shaders.random.all_features.fragment.21, .24, .53;
//!   uniform_api.random.0, .5, .11, .22, .33, .37, .47, .55, .82, .95, .96
//! - a built-in's call inside an if's condition whose body is built:
//!   shaders.discard.dynamic_loop_texture;
//!   shaders.random.all_features.fragment.2, .7, .39
//! - a grafted right-hand side with a shared value or a matrix product:
//!   shaders.random.texture.fragment.18, .51, .77, .135;
//!   shaders.random.texture.vertex.18
//! - a swizzle of a constant in a 16-bit tree (item J2):
//!   shaders.random.texture.vertex.2, .3
//! - a mediump matrix product: negative_api.shader.uniform_matrixfv_incompatible_type
//! - the selection, a texture look-up in a vertex shader:
//!   shaders.random.texture.vertex.11, .13, .14, .29, .44, .45, .48
//! - the selection, an intrinsic other than the vertex ones of step 1:
//!   shaders.random.texture.vertex.0, .10, .28, .37, .38, .39
//! - the selection, a load_ubo of 1, 8 or 64 bits:
//!   texture.format.a8_2d_npot, texture.format.a8_cube_npot
//! - the selection, `iand`: shaders.random.all_features.fragment.74, .84
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_tex_ublock
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs that read a uniform of the block beside a look-up, each a
/// reference pair: `deqp_snir_texub_<group><stage><n>` is
/// shaders.random.<group>.<stage>.<n> (`tex` texture, `allf` all_features;
/// `f` fragment, `v` vertex).
const PROGRAMS: &[&str] = &[
    "deqp_snsc_tex24",
    "deqp_snir_texub_allff1",
    "deqp_snir_texub_allff18",
    "deqp_snir_texub_allff31",
    "deqp_snir_texub_allff92",
    "deqp_snir_texub_allff99",
    "deqp_snir_texub_texf0",
    "deqp_snir_texub_texf4",
    "deqp_snir_texub_texf5",
    "deqp_snir_texub_texf10",
    "deqp_snir_texub_texf11",
    "deqp_snir_texub_texf13",
    "deqp_snir_texub_texf14",
    "deqp_snir_texub_texf24",
    "deqp_snir_texub_texf29",
    "deqp_snir_texub_texf34",
    "deqp_snir_texub_texf37",
    "deqp_snir_texub_texf38",
    "deqp_snir_texub_texf39",
    "deqp_snir_texub_texf44",
    "deqp_snir_texub_texf45",
    "deqp_snir_texub_texf48",
    "deqp_snir_texub_texf61",
    "deqp_snir_texub_texf64",
    "deqp_snir_texub_texf66",
    "deqp_snir_texub_texf70",
    "deqp_snir_texub_texf74",
    "deqp_snir_texub_texf76",
    "deqp_snir_texub_texf80",
    "deqp_snir_texub_texf81",
    "deqp_snir_texub_texf82",
    "deqp_snir_texub_texf95",
    "deqp_snir_texub_texf106",
    "deqp_snir_texub_texf111",
    "deqp_snir_texub_texf112",
    "deqp_snir_texub_texf116",
    "deqp_snir_texub_texf117",
    "deqp_snir_texub_texf118",
    "deqp_snir_texub_texf119",
    "deqp_snir_texub_texf123",
    "deqp_snir_texub_texf129",
    "deqp_snir_texub_texf132",
    "deqp_snir_texub_texf133",
    "deqp_snir_texub_texf134",
    "deqp_snir_texub_texf136",
    "deqp_snir_texub_texf138",
    "deqp_snir_texub_texf142",
    "deqp_snir_texub_texf145",
    "deqp_snir_texub_texf147",
    "deqp_snir_texub_texf149",
    "deqp_snir_texub_texv24",
];

/// The text of the refusal this file is about.
const SITE: &str = "a look-up and a uniform of the block";

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    /* the uniform rows are the record's, like the FAU words: none here */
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

#[test]
fn each_look_up_beside_a_block_uniform_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                /* the FAU words are the record's (mali::record fills them
                 * from the program's layout after the path), not the
                 * path's: every other difference */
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

/// A look-up beside a uniform of the block, the uniform declared before,
/// after or between the samplers, in either stage, is built, not refused
/// by the place of its sampler.
#[test]
fn a_look_up_beside_a_block_uniform_is_not_refused_by_name() {
    let _one = serial();
    let vs = "attribute highp vec4 a_position;\nvarying mediump vec4 v_coords;\n\
              void main() { gl_Position = a_position; v_coords = a_position; }\n";
    let fs_of = |decls: &str| {
        format!(
            "precision mediump float;\nvarying mediump vec4 v_coords;\n{decls}\n\
             void main() {{ gl_FragColor = texture2D(s, v_coords.xy) * u + texture2D(t, v_coords.zw); }}\n"
        )
    };
    for decls in [
        "uniform mediump vec4 u; uniform sampler2D s; uniform sampler2D t;",
        "uniform sampler2D s; uniform mediump vec4 u; uniform sampler2D t;",
        "uniform sampler2D s; uniform sampler2D t; uniform mediump vec4 u;",
    ] {
        if let Err(e) = program(vs, &fs_of(decls)) {
            assert!(!e.contains(SITE), "{decls}: {e}");
        }
    }
    let vs_lod = "attribute highp vec4 a_position;\nuniform highp sampler2D s;\nuniform highp float u;\n\
                  varying mediump vec4 v_coords;\n\
                  void main() { gl_Position = a_position; v_coords = texture2DLod(s, a_position.xy, u); }\n";
    let fs = "precision mediump float;\nvarying mediump vec4 v_coords;\nvoid main() { gl_FragColor = v_coords; }\n";
    if let Err(e) = program(vs_lod, fs) {
        assert!(!e.contains(SITE), "vertex: {e}");
    }
}
