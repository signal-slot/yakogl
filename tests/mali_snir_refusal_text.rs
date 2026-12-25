// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The reason a refused program reports with the Mali's shader NIR path
//! (feature `mali-shader-nir`, issue #11251): the shader NIR path's own
//! refusal, the pass and the shape it stopped at, and not the text of the
//! old walks that the stage waited with at glCompileShader.
//!
//! A stage the old walks refuse and the shader NIR path may own compiles
//! to a record without code (`MaliShader::awaits_program`); at
//! glLinkProgram the shader NIR path is asked for the program, and when
//! it refuses, the link reports that refusal (`MaliError::ShaderNir`,
//! "... is not lowered yet (<pass>: <shape>)"), with the old walks' refusal
//! of the stage after it ("; the old path's refusal: ... is not lowered
//! yet"). tools/cts/mali-deqp-tally.py groups it by text as any other gap.
//! Only the text changes: which programs compile, and their words, are as
//! before; a build without the feature reports the old path's text.
//!
//! The programs are dEQP-GLES2 pairs of tools/mali/testdata the shader NIR
//! path refused when this test was written; a program that compiles now,
//! as the lowerings reach it, is left out, and the test needs one refusal
//! left.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_refusal_text
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "host-test", feature = "mali-shader-nir"))]
mod mali_ref;

const PAIRS: [&str; 3] =
    ["deqp_snir_selmisc_allf_f22", "deqp_fsunires_struct_sampler_array", "deqp_sndyn_fs_struct_uni"];

#[test]
fn a_refused_program_reports_the_shader_nir_reason() {
    let mut refused = 0;
    for name in PAIRS {
        let r = mali_ref::Reference::load(name);
        let Err(e) = mali_ref::route(&r.vs, &r.fs).program else {
            println!("{name}: compiles now");
            continue;
        };
        let text = e.text();
        println!("{name}: {text}");
        refused += 1;
        assert!(
            text.contains("a shape the shader NIR path refuses is not lowered yet (") && text.contains(": "),
            "{name}: the reported reason is not the shader NIR path's: {text}"
        );
        /* the old walks' refusal of the stage follows, as it waited */
        assert!(
            text.contains("; the old path's refusal: Valhall: "),
            "{name}: the old path's text is not after: {text}"
        );
        assert!(!text.starts_with("Valhall: a fragment shader"), "{name}: the old path's text is first: {text}");
        /* what tools/cts/mali-deqp-tally.py reads of a link refusal */
        assert!(text.contains("is not lowered yet"), "{name}: the tally's gap form: {text}");
    }
    assert!(refused > 0, "no program of PAIRS is refused any more: name another the shader NIR path refuses");
}
