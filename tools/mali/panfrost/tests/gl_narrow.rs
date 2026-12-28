// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A texture whose format lacks channels its store has, drawn into on a
//! job manager's Mali: GL_R8 and GL_RG8 are held as RGBA8 texels, and a
//! look-up reads the store as it is, so a draw writes the format's channels
//! alone and a clear stores 0 in the ones it lacks and 1 in alpha
//! (`backend::state_per_target`; dEQP-GLES3 fbo.render.shared_colorbuffer*).
//! Mesa has native R8 and RG8 targets, so these frames have no jm_ref one.
//!
//! `cargo test -p yakogl-mali-panfrost --test gl_narrow`; it draws nothing in
//! a `report-es2` build.

use std::path::Path;
use yakogl_mali_panfrost::gl_scene::{self, Scene};
use yakogl_mali_panfrost::jm_walk::{walk, Memory};
use yakogl_mali_panfrost::mock_g31;

/// The lines of the frame of pf_tri into a texture of `format`.
fn frame(format: &str) -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tri");
    let args = ["--target", format, "--texture-targets", "--clear-color", "0.2,0.4,0.6,0.8"];
    let scene = Scene {
        name: format.into(),
        vs: "pf_tri.vert".into(),
        fs: "pf_tri.frag".into(),
        args: args.map(String::from).to_vec(),
    };
    let k0 = mock_g31::with(|m| m.kicks.len());
    let r = gl_scene::run(&dir, &scene).expect(format);
    assert_eq!((r.error, r.refused, r.lost), (0, 0, 0), "{format}");
    mock_g31::with(|m| {
        let mut mem = Memory::new();
        for (gpu, bytes, _) in &m.bufs {
            mem.add(*gpu, bytes.to_vec());
        }
        let heads = m.kicks[k0..].iter().flat_map(|k| [k.vertex_tiler, k.fragment]).filter(|&h| h != 0);
        walk(&heads.map(|h| (h, &mem)).collect::<Vec<_>>())
    })
}

#[test]
fn a_draw_writes_the_channels_the_texture_has() {
    if yakogl::REPORT_ES2 {
        return;
    }
    mock_g31::install();
    for (format, mask, clear) in
        [("r8", 0b0001, 0xff00_0033u32), ("rg8", 0b0011, 0xff00_6633), ("rgba8", 0xf, 0xcc99_6633)]
    {
        let lines = frame(format);
        for want in [
            format!("c0/j1/fragment_draw/state/blend/0/equation/color_mask: {mask}"),
            format!("c1/j1/payload/fbd/rt/0/clear/color_0: {clear}"),
        ] {
            assert!(lines.contains(&want), "{format}: no line {want}");
        }
    }
}
