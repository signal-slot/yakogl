// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) builds a stage whose samplers are looked
//! up first in another order than their declarations'. The translation
//! refused it ("samplers looked up first in another order than their
//! declarations'", #25284): it declared each sampler's variable at its
//! first look-up, and `opaque_indices` numbers the variables in list
//! order, so the indices would have followed the look-ups. Mesa declares
//! the uniforms in the source's order (glsl_to_nir.cpp:185, :441) and
//! `gl_nir_link_uniforms` gives the samplers their indices in that order
//! (`get_next_index`, gl_nir_link_uniforms.c:798-829), the rule
//! `nir_fs::sampler_desc_index` of the old path shows too. Now every
//! sampler the stage's look-ups name is declared at the first look-up, in
//! the declarations' order (from_ir/tex.rs `declare_samplers`).
//!
//! Each program here is a dEQP-GLES2 program that stopped there and is now
//! Mesa 26.2.1's words and facts on the path (the FAU words are the
//! product's record's, made after the path)
//! (`tools/mali/testdata/<name>.expect.json`, drawn by the gather and ref
//! stages of tools/mali/corpus_diff.py, the drm-shim draw of
//! tools/mali/deqp_ref.sh). The path is reached here through
//! `snir::product::compile_program`.
//!
//! The other programs that stopped there stop elsewhere now; each is named
//! with its next stop in [`REST`] (measured at the commit of this file).
//!
//! A build that reports ES 2.0 (`report-es2`) sends two kinds of program
//! to the old path, which it compiles there as before: one whose explicit
//! level the draw's magnification-switch variant remaps (snir/product.rs
//! `look_ups_without_variants`, asked after the path's runs), and one
//! whose vertex shader reads a cube map, which that build reads as six
//! layers. Both programs of [`REST`] are one of them; the second gate row
//! holds that they pass the sampler order there too and stop at that
//! route.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_tex_sorder
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir,report-es2
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs whose samplers are looked up out of their order, Mesa's
/// words on the path, each a reference pair: `deqp_snir_tsord_<group>
/// <stage><n>` is shaders.random.<group>.<stage>.<n> (`tex` texture,
/// `allf` all_features; `f` fragment, `v` vertex).
const PROGRAMS: &[&str] = &[
    "deqp_snir_tsord_allff4",
    "deqp_snir_tsord_allff54",
    "deqp_snir_tsord_texf1",
    "deqp_snir_tsord_texf2",
    "deqp_snir_tsord_texf3",
    "deqp_snir_tsord_texf55",
    "deqp_snir_tsord_texf73",
    "deqp_snir_tsord_texf139",
];

/// The programs that stopped at the sampler order and stop later now: the
/// program, and a piece of its next refusal's text.
const REST: &[(&str, &str)] = &[
    ("deqp_snir_tsord_texv1", "bi_emit_instr: a texture look-up in a vertex shader"),
    ("deqp_snir_tsord_texv4", "bi_emit_instr: an intrinsic other than the vertex ones of step 1"),
];

/// In a build that reports ES 2.0, the route that sends each program of
/// [`REST`] to the old path after the path's own steps (snir/product.rs):
/// the program, and a piece of that refusal's text.
const REST_ES2: &[(&str, &str)] = &[
    ("deqp_snir_tsord_texv1", "a look-up whose level a sampler-state variant remaps"),
    ("deqp_snir_tsord_texv4", "a vertex shader's cube look-up in a build that reports ES 2.0"),
];

/// The text of the refusal this file is about.
const SITE: &str = "another order than their declarations'";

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
fn each_program_of_samplers_out_of_order_is_mesa_s_words_on_the_path() {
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

/// The programs of [`REST`] pass the sampler order and stop at their next
/// refusal; one that compiles now is an improvement, printed for the next
/// pin. In a build that reports ES 2.0 each stops at its route
/// ([`REST_ES2`]).
#[test]
fn the_rest_pass_the_sampler_order() {
    let _one = serial();
    let mut bad = Vec::new();
    let rest = if cfg!(feature = "report-es2") { REST_ES2 } else { REST };
    for (name, next) in rest {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Err(e) if e.contains(SITE) => bad.push(format!("{name}: still refused at the sampler order: {e}")),
            Err(e) if !e.contains(next) => bad.push(format!("{name}: refused elsewhere than `{next}`: {e}")),
            Err(_) => {}
            Ok(_) => eprintln!("{name}: compiles now (was refused at `{next}`)"),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Two or three samplers looked up in any order, in either stage, are
/// built, not refused by their order.
#[test]
fn samplers_looked_up_out_of_order_are_not_refused_by_name() {
    let _one = serial();
    let vs = "attribute highp vec4 a_position;\nvarying mediump vec4 v_coords;\n\
              void main() { gl_Position = a_position; v_coords = a_position; }\n";
    let fs_of = |body: &str| {
        format!(
            "precision mediump float;\nvarying mediump vec4 v_coords;\n\
             uniform sampler2D s; uniform samplerCube c; uniform sampler2D t;\n\
             void main() {{ gl_FragColor = {body}; }}\n"
        )
    };
    for body in [
        "texture2D(t, v_coords.xy) + texture2D(s, v_coords.zw)",
        "textureCube(c, v_coords.xyz) + texture2D(s, v_coords.zw)",
        "texture2D(t, v_coords.xy) + textureCube(c, v_coords.xyz) + texture2D(s, v_coords.zw)",
    ] {
        if let Err(e) = program(vs, &fs_of(body)) {
            assert!(!e.contains(SITE), "{body}: {e}");
        }
    }
    let vs2 = "attribute highp vec4 a_position;\nuniform highp sampler2D s;\nuniform highp sampler2D t;\n\
               varying mediump vec4 v_coords;\n\
               void main() { gl_Position = a_position; \
               v_coords = texture2DLod(t, a_position.xy, 0.0) + texture2DLod(s, a_position.zw, 0.0); }\n";
    let fs = "precision mediump float;\nvarying mediump vec4 v_coords;\nvoid main() { gl_FragColor = v_coords; }\n";
    if let Err(e) = program(vs2, fs) {
        assert!(!e.contains(SITE), "vertex: {e}");
    }
}
