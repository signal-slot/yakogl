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

/// The verdict lines of `pf_gltest --mock <cases>`, as (case, verdict word,
/// the rest).
fn verdicts(cases: &[u32]) -> Vec<(u32, String, String)> {
    let out = Command::new(env!("CARGO_BIN_EXE_pf_gltest"))
        .arg("--mock")
        .args(cases.iter().map(u32::to_string))
        .args(["--timeout", "120"])
        .output()
        .expect("pf_gltest runs");
    let text = String::from_utf8_lossy(&out.stdout);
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
/// the OSAL's `map_phys`.
#[test]
fn the_cases_the_arch7_path_builds_are_not_refused() {
    let v = verdicts(&[1, 18, 191, 248, 249]);
    assert_eq!(v.len(), 5);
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

/// A window surface reaches the arch-7 path through `map_phys` (171,
/// `viewwin`, a window whose stride is wider than its width): what stops it
/// now is the frame builder's named refusal, not EGL.
#[test]
fn a_window_surface_reaches_the_frame_builder() {
    let v = verdicts(&[171]);
    assert_eq!(v.len(), 1);
    let (_, word, why) = &v[0];
    assert_eq!(
        (word.as_str(), why.as_str()),
        (
            "REFUSED",
            "draw: mali jm: a frame that does not start from a whole colour clear (a colour preload) is not built yet"
        )
    );
}

/// A refused case names the refusal whole: an occlusion query (196,
/// `occl`) is refused by the query's begin and by its counted draw, with
/// no fault (the arch-10 counter block is not the job manager's).
#[test]
fn an_occlusion_query_is_refused_whole() {
    let v = verdicts(&[196]);
    assert_eq!(v.len(), 1);
    let (_, word, why) = &v[0];
    assert_eq!((word.as_str(), why.as_str()), ("REFUSED", "draw: mali jm: an occlusion query is not built yet"));
}
