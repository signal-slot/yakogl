// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The ES 2.0 magnification switch of a vertex look-up on the GL path of
//! the G31 (docs/notes/mali-arch7-backend.md section 10): dEQP-GLES2's
//! texture.vertex.cube program (tools/mali/testdata/v7/texc/
//! vertex_cube_lod) drawn over the G31 mock OSAL in every filter state.
//! GL ES 2.0 3.7.8 magnifies at levels up to 0.5 with mag LINEAR and min
//! NEAREST_MIPMAP_*, the texture unit at levels up to 0. So in a
//! `report-es2` build the frames of those two states hold Mesa's program
//! of the source with the switch written in it (vertex_cube_lod_switch:
//! the draw's sampler-state variant), and every other state's, and every
//! state's of an ES 3.0 build, Mesa's program of the source as it is.
//!
//! `cargo test -p yakogl-mali-panfrost --test gl_magswitch`, and with
//! `--features report-es2`

use std::path::Path;

use yakogl_mali_panfrost::gl_scene;
use yakogl_mali_panfrost::mock_g31;

fn unhex(s: &str) -> Vec<u8> {
    let s = s.trim();
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

#[test]
fn the_vertex_program_switches_at_one_half_in_an_es2_context() {
    mock_g31::install();
    let texc = Path::new(env!("CARGO_MANIFEST_DIR")).join("../testdata/v7/texc");
    let mesa = |n: &str| unhex(&std::fs::read_to_string(texc.join(format!("{n}.vs.varying.code"))).unwrap());
    let (plain, switched) = (mesa("vertex_cube_lod"), mesa("vertex_cube_lod_switch"));
    let mins = [
        "NEAREST",
        "LINEAR",
        "NEAREST_MIPMAP_NEAREST",
        "NEAREST_MIPMAP_LINEAR",
        "LINEAR_MIPMAP_NEAREST",
        "LINEAR_MIPMAP_LINEAR",
    ];
    for min in mins {
        for mag in ["NEAREST", "LINEAR"] {
            let text = format!(
                "s vertex_cube_lod.vert vertex_cube_lod.frag --uniform-values \
                 --cube-filter {min},{mag},CLAMP_TO_EDGE,CLAMP_TO_EDGE"
            );
            /* the mock keeps every buffer: clear them, so what is found
             * below is this frame's */
            mock_g31::with(|m| m.bufs.iter_mut().for_each(|(_, b, _)| b.fill(0)));
            let r = gl_scene::run(&texc, &gl_scene::scenes(&text)[0]).unwrap_or_else(|e| panic!("{min} {mag}: {e}"));
            assert_eq!((r.lost, r.refused, r.error), (0, 0, 0), "{min} {mag}: {:?}", r.refusal);
            let holds = |code: &[u8]| {
                mock_g31::with(|m| {
                    m.bufs.iter().any(|(_, b, _)| b.chunks(16).enumerate().any(|(k, _)| b[16 * k..].starts_with(code)))
                })
            };
            let want = yakogl::REPORT_ES2 && mag == "LINEAR" && min.starts_with("NEAREST_MIPMAP");
            assert_eq!(
                (holds(&plain), holds(&switched)),
                (!want, want),
                "{min} {mag}: Mesa's program, the switched one"
            );
        }
    }
}
