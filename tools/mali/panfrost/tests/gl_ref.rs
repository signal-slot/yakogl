// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GL path on the G31 against Mesa 26.2.1's own frames, field by field,
//! scene by scene: each scene of jm_ref/scenes.txt and of the GL path's
//! own jm_ref/gl/scenes.txt drawn through YakoGL's
//! EGL and GL calls (src/gl_scene.rs, gl_ref.py's calls), the back end's
//! arch-7 path (src/mali/backend_jm.rs), the frame of src/mali/jm/ and the
//! programs our Bifrost compile made, over the G31 mock OSAL
//! (mock_g31.rs). The frame the mock was given (every chain of the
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
//! whole string; one this driver cannot draw is in [`NOT_DRIVEN`].
//!
//! `cargo test -p yakogl-mali-panfrost --test gl_ref`

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use yakogl_mali_panfrost::gl_scene;
use yakogl_mali_panfrost::jm_walk::{walk, Excerpt, Memory};

mod mock_g31;
mod walk_compare;

use walk_compare::{differences, rules};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("jm_ref")
}

/// The scenes the GL path refuses, with the refusal (whole).
const REFUSED: &[(&str, &str)] = &[
    ("zs", ZS),
    ("zs_stencil", ZS),
    ("cull_front_cw", ZS),
    ("color_mask_off", ZS),
    ("rgb565_blend", ZS),
    ("clear_zs", ZS),
    ("preload_zs", ZS),
    ("indexed16", INDEXED),
    ("indexed32", INDEXED),
    ("psiz", PSIZ),
    ("pair_tri", PSIZ),
    (
        "uniforms",
        "a select of a run-time index that is not the elements of one array at one place of a chain (not built)",
    ),
    ("tex2d", TEXTURE),
    ("tex2d_mip", TEXTURE),
    ("tex2d_mip_nearest", TEXTURE),
    ("tex2d_npot", TEXTURE),
    ("texcube", TEXTURE),
    ("tex2d_vs", TEXTURE),
    ("preload", PRELOAD),
    ("preload_rgb565", PRELOAD),
];
const ZS: &str = "mali jm: depth and stencil buffers are not built yet";
const INDEXED: &str = "mali jm: indexed draws are not built yet";
const PSIZ: &str = "an IDVS variant of a vertex shader without IDVS (gl_PointSize below arch 9: Variant::None)";
const TEXTURE: &str = "a texture look-up (the arch-7 frame builds no texture yet)";
const PRELOAD: &str =
    "mali jm: a frame that does not start from a whole colour clear (a colour preload) is not built yet";

/// The scenes src/gl_scene.rs does not draw, and why.
const NOT_DRIVEN: &[(&str, &str)] = &[
    ("occlusion", "EXT_occlusion_query_boolean, which gl_scene.rs does not call"),
    ("xrgb8888", "a pbuffer target (the default framebuffer), which gl_scene.rs does not draw into"),
    ("preload_xrgb8888", "a pbuffer target (the default framebuffer), which gl_scene.rs does not draw into"),
];

#[test]
fn the_gl_path_builds_mesa_s_frames() {
    mock_g31::install();
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../build/gl_ref");
    let _ = std::fs::create_dir_all(&out);
    let gdir = dir().join("gl");
    let mut common = rules(&gdir.join("common.allow"));
    let mut failures = Vec::new();
    let mut names = BTreeSet::new();
    /* jm_ref's scenes, then the GL path's own (jm_ref/gl/scenes.txt), each
     * with its excerpt beside its scenes.txt */
    let mut all = Vec::new();
    for d in [dir(), gdir.clone()] {
        let text = std::fs::read_to_string(d.join("scenes.txt")).expect("scenes.txt");
        all.extend(gl_scene::scenes(&text).into_iter().map(|s| (d.clone(), s)));
    }
    for (sdir, scene) in all {
        names.insert(scene.name.clone());
        if NOT_DRIVEN.iter().any(|(n, _)| *n == scene.name) {
            continue;
        }
        let k0 = mock_g31::with(|m| m.kicks.len());
        let r = match gl_scene::run(&sdir, &scene) {
            Ok(r) => r,
            Err(e) => {
                failures.push(format!("{}: did not run: {e}", scene.name));
                continue;
            }
        };
        let refused = REFUSED.iter().find(|(n, _)| *n == scene.name).map(|(_, w)| *w);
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
            if stem != "common" && !names.contains(stem) {
                failures.push(format!("jm_ref/gl/{n} belongs to no scene of scenes.txt"));
            }
        }
    }
    for (n, _) in REFUSED.iter().chain(NOT_DRIVEN) {
        if !names.contains(*n) {
            failures.push(format!("{n}: listed, but no scene of scenes.txt"));
        }
    }
    assert!(failures.is_empty(), "the GL path against Mesa:\n{}", failures.join("\n"));
}
