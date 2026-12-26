// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pf_gltest --mock` on the host: gl_test's cases through the whole binary
//! (the parent, a `--one` child each, gl_test.c, the GL core, the arch-7
//! path) over the G31 mock OSAL (src/mock_g31.rs). No GPU runs the kicks,
//! so a built case reads PASS or FAIL by what the CPU left in the target;
//! what is held here is which cases the GL path builds and the whole
//! reason of a refused one, as the board's run will print it.
//!
//! `cargo test -p yakogl-mali-panfrost --test gltest_mock`

use std::process::Command;

/// What `pf_gltest --mock <cases>` printed.
fn run(cases: &[u32]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_pf_gltest"))
        .arg("--mock")
        .args(cases.iter().map(u32::to_string))
        .args(["--timeout", "120"])
        .output()
        .expect("pf_gltest runs");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The verdict lines of `pf_gltest --mock <cases>`, as (case, verdict word,
/// the rest).
fn verdicts(cases: &[u32]) -> Vec<(u32, String, String)> {
    let text = run(cases);
    text.lines()
        .filter_map(|l| l.strip_prefix("pf_gltest: verdict case "))
        .map(|l| {
            let (case, rest) = l.split_once(' ').unwrap();
            let (_, rest) = rest.split_once(": ").unwrap();
            let (word, why) = rest.split_once(' ').unwrap_or((rest, ""));
            (case.parse().unwrap(), word.to_string(), why.to_string())
        })
        .collect()
}

/// A case the arch-7 path builds reads PASS or FAIL on the mock, never
/// REFUSED or FAULT: 1 (the clear and a triangle), 191 (`varyfma`, a
/// vertex shader's varying from uniforms, which Mesa types uint32:
/// jm_ref/gl/uniform_varying), 249 (`linewidth`); 18 (`image`, an EGLImage
/// of a native buffer) and 248 (`tearbars`, a window surface), which need
/// the OSAL's `map_phys`. The frame shaders and the clear quad: 5
/// (`scissor`), 58 (`clearscis`) and 59 (`clearmask`), clears drawn as the
/// quad; 11 (`persist`), 21 (`rgb565`), 171 (`viewwin`, a window whose
/// stride is wider than its width), 173 (`splitzs`) and 183 (`unipad`,
/// many draws of one program in a frame), frames that keep their target
/// (the colour preload); 13 (`zls`) and 172 (`swapzs`), frames that keep
/// their depth and stencil (the depth/stencil preload). Blend shaders: 8
/// (`blend`) and 190 (`blendonce`), equations the blend unit cannot do
/// (src/mali/backend_jm.rs `draw_blend_shader`). gl_PointSize, a vertex
/// shader without IDVS drawn by a vertex job and a tiler job: 10
/// (`prims`), 83 (`pointcoord`) and 105 (`pointcoordvary`, gl_PointCoord).
/// 40 (`qtstrip`):
/// an indexed draw whose indices an element buffer holds, read in place,
/// its bounds from the GL core's per-buffer cache of them
/// (jm_ref/gl/elements16). Frames of no colour target (a framebuffer
/// object of a depth attachment alone, Mesa's dummy render target:
/// jm_ref/gl/depth_only): 177 (`zonly`), 178 (`heldfree`), 179 (`retile`)
/// and 215 (`shadowmap`).
#[test]
fn the_cases_the_arch7_path_builds_are_not_refused() {
    let cases =
        [1, 18, 191, 248, 249, 5, 58, 59, 11, 21, 171, 173, 183, 13, 172, 8, 190, 10, 83, 105, 40, 177, 178, 179, 215];
    let v = verdicts(&cases);
    assert_eq!(v.len(), cases.len());
    for (case, word, why) in v {
        assert!(word == "PASS" || word == "FAIL", "case {case}: {word} {why}");
    }
}

/// 26 (`heavy`): four draws of 6144 vertices a frame, whose varying
/// buffers outgrow the slot's first varying chunk; the pool grows as
/// Mesa's varying pool takes another BO, and no draw is lost (gl_test
/// reads glGetError after each kick, so the verdict is the GL path's, not
/// the pixels').
#[test]
fn a_frame_s_varyings_grow_past_the_first_chunk() {
    let v = verdicts(&[26]);
    assert_eq!(v.len(), 1);
    let (_, word, why) = &v[0];
    assert_eq!((word.as_str(), why.as_str()), ("PASS", ""));
}

/// A refused case names the refusal whole: an occlusion query (196,
/// `occl`) is refused by the query's begin and by its counted draw, with
/// no fault (the arch-10 counter block is not the job manager's). A
/// `report-es2` build is an ES 2.0 context, which has no query: its
/// glBeginQuery is GL_INVALID_OPERATION before any back end is asked
/// (src/gl/es3.rs `glBeginQuery`), so the case reads GL's error and fails
/// at its first check with nothing refused.
#[test]
fn an_occlusion_query_is_refused_whole() {
    let v = verdicts(&[196]);
    assert_eq!(v.len(), 1);
    let (_, word, why) = &v[0];
    if yakogl::REPORT_ES2 {
        assert_eq!(word, "FAIL", "{why}");
        assert!(why.starts_with("rc -1, first bad check -1 "), "{why}");
    } else {
        assert_eq!((word.as_str(), why.as_str()), ("REFUSED", "draw: mali jm: an occlusion query is not built yet"));
    }
}

/// 90 (`churn`): 1000 programs created, compiled, linked, drawn once and
/// deleted. Each link compiles its program for the G31 (the Bifrost
/// compile, kept in the program's fragment record) and no Valhall code
/// is made; every cycle links and draws, and the compiler's keep region
/// holds at the end what it held at the start: each program's record is
/// freed with the program. The pixels are the GPU's, which the mock does
/// not run, so the verdict is FAIL at the first pixel check.
#[test]
fn churn_links_and_draws_every_program_and_frees_them() {
    let text = run(&[90]);
    let line = text
        .lines()
        .find_map(|l| l.strip_prefix("gl_test: churn: 1000 cycles, "))
        .unwrap_or_else(|| panic!("no churn summary in:\n{text}"));
    assert!(line.starts_with("0 refused; "), "churn: {line}");
    let held = line.split_once("keep held ").and_then(|(_, r)| r.split_once(" (")).map(|(h, _)| h);
    let (start, end) = held.and_then(|h| h.split_once(" -> ")).unwrap_or_else(|| panic!("churn: {line}"));
    assert_eq!(start, end, "churn: the keep region holds more after the cycles: {line}");
    let verdict = text
        .lines()
        .find_map(|l| l.strip_prefix("pf_gltest: verdict case 90 churn: "))
        .unwrap_or_else(|| panic!("no verdict in:\n{text}"));
    assert!(verdict.starts_with("FAIL rc -1, first bad check 1 "), "case 90: {verdict}");
}
