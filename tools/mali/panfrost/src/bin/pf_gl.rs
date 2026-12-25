// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pf_gl: a GL triangle on the Mali-G31 through YakoGL (src/gl_tri.rs):
//! EGL and the GL entry points of the library, its `gpu-mali` back end on
//! the arch-7 path (src/mali/backend_jm.rs, the frame of src/mali/jm/),
//! the programs compiled for the G31 by our Bifrost compile at their first
//! draw, and the panfrost development OSAL ([`yakogl_mali_panfrost::osal`]).
//! No Mesa.
//!
//!     pf_gl [--pf-tri | --cells]
//!
//! - default: tools/mali/panthor's `panthor-gl` default program (two red
//!   triangles over the left half of a 64x64 FBO cleared blue); expect red
//!   2048, blue 2048, other 0, misplaced 0.
//! - `--pf-tri`: `pf_tri`'s scene through GL (tri/pf_tri.{vert,frag}, its
//!   three coloured vertices), held to `pf_tri`'s verdict (tri::check).
//! - `--cells`: one frame of four draws of 64516 vertices each from client
//!   arrays, each a quarter of the FBO in its own colour (the shape of
//!   dEQP-GLES2.functional.texture.vertex.*'s frames, gl_tri::cell); expect
//!   every pixel its quarter's colour.
//!
//! The render node is the panfrost OSAL's (`YAKOGL_MALI_DEV`, else
//! src/dev.rs `DEFAULT_PATH`). The last line is `pf_gl: <what>: PASS`,
//! `FAIL` or `ERROR <why>`; exit 0 on PASS, 1 otherwise.

use std::process::ExitCode;

use yakogl_mali_panfrost::gl_tri::{self, GlScene};
use yakogl_mali_panfrost::{osal, tri};

fn main() -> ExitCode {
    let mut scene = GlScene::Red;
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "--pf-tri" => scene = GlScene::PfTri,
            "--cells" => scene = GlScene::Cells,
            s => {
                eprintln!("pf_gl: unknown argument {s} (pf_gl [--pf-tri | --cells])");
                return ExitCode::from(2);
            }
        }
    }
    let what = scene.what();
    println!("pf_gl: {what}");
    osal::install();
    let verdict = gl_tri::run(scene).map(|r| {
        let (subs, open, live, held) = osal::counts().unwrap_or_default();
        println!("pf_gl: gpu work lost {}, draws refused {}", r.lost, r.refused);
        println!("pf_gl: osal submits {subs}, unwaited fences {open}, BOs live {live}, held for a kick {held}");
        let ok = r.lost == 0 && r.refused == 0;
        match scene {
            GlScene::Red => {
                let t = gl_tri::tally(&r.px);
                println!(
                    "pf_gl: read-back: red {} green {} blue {} other {} (fill {}) misplaced {}",
                    t.red, t.green, t.blue, t.other, t.fill, t.misplaced
                );
                ok && t == gl_tri::Tally { red: 2048, blue: 2048, ..gl_tri::Tally::default() }
            }
            GlScene::PfTri => {
                let v = tri::check(tri::Scene::Tri, &r.px);
                println!(
                    "pf_gl: read-back: covered {} (sure {}, either {}), mismatches {}",
                    v.covered,
                    v.covered_sure,
                    v.covered_either,
                    v.mismatches.len()
                );
                for (x, y, got, want) in v.mismatches.iter().take(8) {
                    println!("pf_gl: mismatch at ({x}, {y}): {got:?}, expected {want:?}");
                }
                ok && v.pass()
            }
            GlScene::Cells => {
                let (right, wrong) = gl_tri::cells_tally(&r.px);
                println!("pf_gl: read-back: of their quarter's colour {right}, other {wrong}");
                ok && wrong == 0
            }
        }
    });
    match verdict {
        Ok(true) => {
            println!("pf_gl: {what}: PASS");
            ExitCode::SUCCESS
        }
        Ok(false) => {
            println!("pf_gl: {what}: FAIL");
            ExitCode::FAILURE
        }
        Err(e) => {
            println!("pf_gl: {what}: ERROR {e}");
            ExitCode::FAILURE
        }
    }
}
