// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GL path on the G31 against Mesa 26.2.1's own frames, field by field,
//! scene by scene: each scene of jm_ref/scenes.txt and of the GL path's
//! own jm_ref/gl/scenes.txt drawn through YakoGL's
//! EGL and GL calls (src/gl_scene.rs, gl_ref.py's calls), the back end's
//! arch-7 path (src/mali/backend_jm.rs), the frame of src/mali/jm/ and the
//! programs our Bifrost compile made, over the G31 mock OSAL
//! (src/mock_g31.rs). The frame the mock was given (every chain of the
//! scene's kicks, over every buffer the mock holds) is walked with
//! src/jm_walk.rs and compared with Mesa's excerpt of the scene
//! (jm_ref/<scene>.mem, which tests/jm_ref.rs holds jm's own frame to;
//! jm_ref/gl/<scene>.mem for the GL path's own scenes, written by
//! `JM_REF_DIR=tools/mali/panfrost/jm_ref/gl jm_ref.sh <shim>`)
//! as jm_ref.rs compares: every differing line must be explained by a rule
//! of jm_ref/gl/<scene>.allow or jm_ref/gl/common.allow, and a rule that
//! explains nothing is stale. The two walks are written to
//! build/gl_ref/<scene>.{mesa,gl}.lines.
//!
//! Where jm_ref.rs gives jm Mesa's programs, here the programs are ours:
//! what the Renderer States say of them (registers, preloads, FAU slots,
//! message preloads, varyings) is compared too; their bytes are not walked.
//!
//! A scene the GL path refuses names its refusal in [`REFUSED`], the
//! whole string (a draw's refusal, or the arch-7 compile's at the link,
//! which the program's info log names); one this driver cannot draw is in
//! [`NOT_DRIVEN`] (in a `report-es2` build, an ES 2.0 context, also
//! [`NOT_DRIVEN_ES2`]). A `report-es2` build's differences from Mesa's ES 3
//! context are the rules of jm_ref/gl/es2.allow, read in that build only.
//!
//! `cargo test -p yakogl-mali-panfrost --test gl_ref`

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use yakogl_mali_panfrost::gl_scene;
use yakogl_mali_panfrost::jm_walk::{walk, Excerpt, Memory};
use yakogl_mali_panfrost::mock_g31;

mod walk_compare;

use walk_compare::{differences, rules};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("jm_ref")
}

/// The scenes the GL path refuses, with the refusal (whole).
const REFUSED: &[(&str, &str)] = &[];

/// The scenes a `report-es2` build does not draw, and why: it is an ES 2.0
/// context, where Mesa's context of gl_ref.py's EGL_CONTEXT_CLIENT_VERSION
/// 2 is the highest ES version the driver has, an ES 3 one (jm_ref/gl/
/// es2.allow), so a scene that uses an ES 3.0 enum, or an ES 2.0 extension
/// this build does not report, has no such call here. A scene of an ES 3.0
/// target (`Scene::es3_target`) is not drawn in that build either, unlisted.
const NOT_DRIVEN_ES2: &[(&str, &str)] = &[
    ("indexed32", "GL_UNSIGNED_INT indices: GL_OES_element_index_uint, which report-es2 does not report"),
    ("int_attribs", "an ES 3.00 shader pair and glVertexAttribIPointer"),
    ("flat_depth", "an ES 3.00 shader pair"),
    ("centroid", "an ES 3.00 shader pair"),
    ("blend_shader_min", "GL_MIN: GL_EXT_blend_minmax, which report-es2 does not report"),
];

/// The scenes src/gl_scene.rs does not draw, and why.
const NOT_DRIVEN: &[(&str, &str)] = &[
    ("xrgb8888", "a pbuffer target (the default framebuffer), which gl_scene.rs does not draw into"),
    ("preload_xrgb8888", "a pbuffer target (the default framebuffer), which gl_scene.rs does not draw into"),
];

/// [`NOT_DRIVEN_ES2`] in a `report-es2` build, else none.
fn not_driven_es2() -> &'static [(&'static str, &'static str)] {
    if yakogl::REPORT_ES2 {
        NOT_DRIVEN_ES2
    } else {
        &[]
    }
}

/// A scene of ES 3.0 textures (`--texture`: sized formats, base level, LOD
/// clamps, swizzle), of an instanced draw or of an occlusion query, which a
/// `report-es2` build has no calls for.
fn es3_only(scene: &gl_scene::Scene) -> bool {
    yakogl::REPORT_ES2
        && scene.args.iter().any(|a| a == "--texture" || a == "--instances" || a.starts_with("--occlusion"))
}

#[test]
fn the_gl_path_builds_mesa_s_frames() {
    mock_g31::install();
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../build/gl_ref");
    let _ = std::fs::create_dir_all(&out);
    let gdir = dir().join("gl");
    let mut common = rules(&gdir.join("common.allow"));
    if yakogl::REPORT_ES2 {
        common.extend(rules(&gdir.join("es2.allow")));
    }
    let mut failures = Vec::new();
    let mut names = BTreeSet::new();
    /* jm_ref's scenes, then the GL path's own (jm_ref/gl/scenes.txt), each
     * with its excerpt beside its scenes.txt */
    let mut all = Vec::new();
    for d in [dir(), gdir.clone()] {
        let text = std::fs::read_to_string(d.join("scenes.txt")).expect("scenes.txt");
        for s in gl_scene::scenes(&text) {
            /* a scene of ES 3.0 targets is drawn into renderbuffers, then
             * into textures, whose storage class is the GL core's choice:
             * Mesa's frame (into textures) is the reference of both */
            if s.es3_target() {
                let mut t = s.clone();
                t.args.push("--texture-targets".into());
                all.push((d.clone(), t));
            }
            all.push((d.clone(), s));
        }
    }
    for (sdir, scene) in all {
        names.insert(scene.name.clone());
        if NOT_DRIVEN.iter().chain(not_driven_es2()).any(|(n, _)| *n == scene.name) || es3_only(&scene) {
            continue;
        }
        if yakogl::REPORT_ES2 && scene.es3_target() {
            continue;
        }
        let k0 = mock_g31::with(|m| m.kicks.len());
        let refused = REFUSED.iter().find(|(n, _)| *n == scene.name).map(|(_, w)| *w);
        let r = match gl_scene::run(&sdir, &scene) {
            Ok(r) => r,
            /* a program the arch-7 compile refuses fails its link, the
             * refusal named in the info log */
            Err(e) if refused.is_some_and(|w| e.starts_with("link: ") && e.contains(w)) => {
                println!("{}: refused at its link as listed: {e}", scene.name);
                continue;
            }
            Err(e) => {
                failures.push(format!("{}: did not run: {e}", scene.name));
                continue;
            }
        };
        if r.lost != 0 {
            failures.push(format!("{}: work lost {}", scene.name, r.lost));
            continue;
        }
        match (refused, r.refused, r.refusal) {
            (None, 0, _) if r.error == 0 => {}
            (None, 0, _) => {
                failures.push(format!("{}: GL error {:#x} with nothing refused", scene.name, r.error));
                continue;
            }
            (Some(want), n, Some(got)) if n != 0 && got == want => {
                println!("{}: refused as listed: {got}", scene.name);
                continue;
            }
            (want, n, got) => {
                failures.push(format!("{}: refused {n} ({got:?}), listed {want:?}", scene.name));
                continue;
            }
        }
        let (mem, heads) = mock_g31::with(|m| {
            let mut mem = Memory::new();
            for (gpu, bytes, _) in &m.bufs {
                mem.add(*gpu, bytes.to_vec());
            }
            let heads: Vec<u64> =
                m.kicks[k0..].iter().flat_map(|k| [k.vertex_tiler, k.fragment]).filter(|&h| h != 0).collect();
            (mem, heads)
        });
        let mine = walk(&heads.iter().map(|&h| (h, &mem)).collect::<Vec<_>>());
        let ref_text = std::fs::read_to_string(sdir.join(format!("{}.mem", scene.name)))
            .unwrap_or_else(|e| panic!("{}.mem: {e} (tools/mali/panfrost/jm_ref.sh writes it)", scene.name));
        let theirs = Excerpt::parse(&ref_text).unwrap();
        let mesa = walk(&theirs.iter().map(|(h, m)| (*h, m)).collect::<Vec<_>>());
        let _ = std::fs::write(out.join(format!("{}.mesa.lines", scene.name)), mesa.join("\n") + "\n");
        let _ = std::fs::write(out.join(format!("{}.gl.lines", scene.name)), mine.join("\n") + "\n");
        let mut own = rules(&gdir.join(format!("{}.allow", scene.name)));
        for (side, line) in differences(&mesa, &mine) {
            let hit = own.iter_mut().chain(common.iter_mut()).find(|r| r.side == side && r.re.is_match(&line));
            match hit {
                Some(r) => {
                    r.used = true;
                    println!("{}: explained {}:{} {side} {line}", scene.name, r.file, r.id);
                }
                None => failures.push(format!("{}: UNEXPLAINED {side} {line}", scene.name)),
            }
        }
        for r in own.iter().filter(|r| !r.used) {
            failures.push(format!("{}: STALE rule {}:{} {} {}", scene.name, r.file, r.id, r.side, r.re.as_str()));
        }
    }
    for r in common.iter().filter(|r| !r.used) {
        failures.push(format!("STALE rule {}:{} {} {}", r.file, r.id, r.side, r.re.as_str()));
    }
    for e in std::fs::read_dir(&gdir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if let Some(stem) = n.strip_suffix(".allow").or_else(|| n.strip_suffix(".mem")) {
            if stem != "common" && stem != "es2" && !names.contains(stem) {
                failures.push(format!("jm_ref/gl/{n} belongs to no scene of scenes.txt"));
            }
        }
    }
    for (n, _) in REFUSED.iter().chain(NOT_DRIVEN).chain(NOT_DRIVEN_ES2) {
        if !names.contains(*n) {
            failures.push(format!("{n}: listed, but no scene of scenes.txt"));
        }
    }
    assert!(failures.is_empty(), "the GL path against Mesa:\n{}", failures.join("\n"));
}
