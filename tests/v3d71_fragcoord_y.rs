// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 7.1 uniform stream's gl_FragCoord / gl_PointCoord y transform words
//! (src/v3d/uniform71.rs, `Wpos`, `fb_y_word`, `word_y`, `fill_y`): the
//! four contents codes 0x10000..0x10003 the 7.1 compiler emits give the
//! words of the 4.2 writer `v3d_wpos_uniform()` (driver/src/v3d/v3d_frame.c,
//! which v3d_job71.c shares) from `v3d_wpos_gl()`'s pair, for a flipped
//! framebuffer (a window: -1.0, the height; gl_PointCoord -1.0, 1.0) and an
//! unflipped one (an FBO: 1.0, 0.0; gl_PointCoord 1.0, 0.0). These are Mesa
//! st/mesa's `STATE_FB_WPOS_Y_TRANSFORM` / `STATE_FB_PNTC_Y_TRANSFORM` XY
//! pairs for a GPU whose fragment origin is the upper left (the V3D's).
//!
//! Also: the same checks as the C writer (data 0, scale exactly +-1.0, the
//! offset that scale means), each refusal by name; the transform-less
//! `word`/`fill` still refuse the four words by name; and programs that
//! read gl_FragCoord (a triangles link) and gl_PointCoord (a points
//! compile) through the 7.1 link are admitted by `fill_y`, with the words
//! at the positions their streams name.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_fragcoord_y
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d"))]
#![allow(dead_code)]

#[path = "../src/v3d/uniform71.rs"]
mod uniform71;

use uniform71::*;
use yakogl::shaderc::online::codegen::{ProgramKey, ProgramPrim};
use yakogl::shaderc::online::v3d::link71::{compile_program71_shader, link_sources71};
use yakogl::shaderc::online::{lower, sema, store};
use yakogl::shaderc::{LodKey, ShcShader, ShcV3dUniform};

fn read(p: &str) -> String {
    std::fs::read_to_string(format!("{}/{p}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

const Y_CODES: [u32; 4] = [FB_WPOS_Y_SCALE, FB_WPOS_Y_OFFSET, FB_PNTC_Y_SCALE, FB_PNTC_Y_OFFSET];

/// What `v3d_wpos_gl()` + `v3d_wpos_uniform()` give, written out: the four
/// words in `Y_CODES` order.
fn want(flip_y: bool, h: u32) -> [u32; 4] {
    if flip_y {
        [(-1.0f32).to_bits(), (h as f32).to_bits(), (-1.0f32).to_bits(), 1.0f32.to_bits()]
    } else {
        [1.0f32.to_bits(), 0.0f32.to_bits(), 1.0f32.to_bits(), 0.0f32.to_bits()]
    }
}

fn vp() -> Viewport {
    Viewport::new(64, 48, 0.0, 1.0)
}

/// The 4.2 sources still say what `want` writes out: `v3d_wpos_gl`'s pair
/// and `v3d_wpos_uniform`'s four words (C), and `state::wpos` (the 4.2 Rust
/// side), and the contents codes are the 4.2 ones.
#[test]
fn the_4_2_writer_states_the_same_words() {
    let c = read("driver/src/v3d/v3d_frame.c");
    for l in [
        "w->y_scale = y0_top ? -1.0f : 1.0f;",
        "w->y_offset = y0_top ? (float)fb_height : 0.0f;",
        "if (data != 0)",
        "if (w->y_scale == 1.0f)\n\t\toffset = 0.0f;",
        "else if (w->y_scale == -1.0f)\n\t\toffset = (float)fb_height;",
        "if (w->y_offset != offset)",
        "if (contents == V3D_QUNIFORM_FB_WPOS_Y_SCALE)\n\t\t*out = v3d_cl_float_bits(w->y_scale);",
        "else if (contents == V3D_QUNIFORM_FB_WPOS_Y_OFFSET)\n\t\t*out = v3d_cl_float_bits(w->y_offset);",
        "else if (contents == V3D_QUNIFORM_FB_PNTC_Y_SCALE)\n\t\t*out = v3d_cl_float_bits(w->y_scale);",
        "else if (contents == V3D_QUNIFORM_FB_PNTC_Y_OFFSET)\n\t\t*out = v3d_cl_float_bits(w->y_scale == -1.0f ? 1.0f : 0.0f);",
    ] {
        assert!(c.contains(l), "v3d_frame.c no longer has: {l}");
    }
    let job71 = read("driver/src/v3d/v3d_job71.c");
    assert!(job71.contains("v3d_wpos_uniform(wpos, fb_height, u[i].contents, u[i].data, &v)"));
    let st = read("src/v3d/state.rs");
    assert!(st.contains("V3dWpos { y_scale: -1.0, y_offset: d.target_h as f32 }"));
    assert!(st.contains("V3dWpos { y_scale: 1.0, y_offset: 0.0 }"));
    let h = read("driver/src/v3d/v3d_frame.h");
    for (n, v) in [
        ("FB_WPOS_Y_SCALE ", FB_WPOS_Y_SCALE),
        ("FB_WPOS_Y_OFFSET", FB_WPOS_Y_OFFSET),
        ("FB_PNTC_Y_SCALE ", FB_PNTC_Y_SCALE),
        ("FB_PNTC_Y_OFFSET", FB_PNTC_Y_OFFSET),
    ] {
        assert!(h.contains(&format!("#define V3D_QUNIFORM_{n} {v:#x}u")), "{n}");
    }
    use yakogl::shaderc::online::v3d::select as sel;
    assert_eq!(
        [
            sel::QUNIFORM_FB_WPOS_Y_SCALE,
            sel::QUNIFORM_FB_WPOS_Y_OFFSET,
            sel::QUNIFORM_FB_PNTC_Y_SCALE,
            sel::QUNIFORM_FB_PNTC_Y_OFFSET
        ],
        Y_CODES
    );
}

/// `Wpos::gl` is `v3d_wpos_gl`, and the four words for a flipped and an
/// unflipped framebuffer are the 4.2 writer's.
#[test]
fn flipped_and_unflipped_framebuffers_give_the_4_2_words() {
    assert_eq!(Wpos::gl(true, 480), Wpos { y_scale: -1.0, y_offset: 480.0 });
    assert_eq!(Wpos::gl(false, 480), Wpos { y_scale: 1.0, y_offset: 0.0 });
    for (flip, h) in [(true, 480), (false, 480), (true, 1), (false, 1), (true, 1080), (true, 4096), (false, 4096)] {
        let wpos = Wpos::gl(flip, h);
        let got: Vec<u32> = Y_CODES.iter().map(|&c| fb_y_word(c, 0, &wpos, h).unwrap()).collect();
        assert_eq!(got, want(flip, h), "flip {flip}, height {h}");
        /* word_y gives the same, beside the other words */
        let via: Vec<u32> =
            Y_CODES.iter().map(|&c| word_y(Word { contents: c, data: 0 }, &vp(), &wpos, h, &[]).unwrap()).collect();
        assert_eq!(via, got);
    }
    /* the floats, spelled out once */
    assert_eq!(want(true, 480), [0xbf80_0000, 0x43f0_0000, 0xbf80_0000, 0x3f80_0000]);
    assert_eq!(want(false, 480), [0x3f80_0000, 0, 0x3f80_0000, 0]);
    /* a stream with the y words between the others */
    let list = [
        Word { contents: CONSTANT, data: 7 },
        Word { contents: FB_WPOS_Y_SCALE, data: 0 },
        Word { contents: UNIFORM, data: 1 },
        Word { contents: FB_WPOS_Y_OFFSET, data: 0 },
        Word { contents: VIEWPORT_Z_SCALE, data: 0 },
    ];
    let mut out = [0u32; 5];
    assert_eq!(fill_y(&list, &vp(), &Wpos::gl(true, 48), 48, &[10, 11], &mut out), Ok(5));
    assert_eq!(out, [7, (-1.0f32).to_bits(), 11, 48.0f32.to_bits(), 0.5f32.to_bits()]);
}

/// The C writer's checks, each a named refusal; `word` and `fill` (no
/// transform) refuse the four words by name.
#[test]
fn every_y_refusal_is_named() {
    for c in Y_CODES {
        /* no transform */
        let e = word(Word { contents: c, data: 0 }, &vp(), &[]).unwrap_err();
        assert_eq!(e, Refusal::FragCoordY { contents: c });
        assert_eq!(
            e.to_string(),
            format!(
                "gl_FragCoord/gl_PointCoord y transform (contents {c:#x}): the draw gives no framebuffer y transform"
            )
        );
        assert_eq!(fb_y_word(c, 0, &Wpos::ABSENT, 480), Err(Refusal::FragCoordY { contents: c }));
        /* data not 0, checked first as v3d_wpos_uniform does */
        let e = fb_y_word(c, 1, &Wpos::gl(true, 480), 480).unwrap_err();
        assert_eq!(e, Refusal::FragCoordYData { contents: c, data: 1 });
        assert_eq!(
            e.to_string(),
            format!("gl_FragCoord/gl_PointCoord y transform (contents {c:#x}) with data 0x1, not 0")
        );
        /* a pair that is not (1, 0) or (-1, height) */
        for (w, h) in [
            (Wpos { y_scale: 0.5, y_offset: 0.0 }, 480),
            (Wpos { y_scale: 1.0, y_offset: 480.0 }, 480),
            (Wpos { y_scale: -1.0, y_offset: 0.0 }, 480),
            (Wpos { y_scale: -1.0, y_offset: 479.0 }, 480),
            (Wpos::gl(true, 480), 240),
        ] {
            let e = fb_y_word(c, 0, &w, h).unwrap_err();
            assert_eq!(
                e,
                Refusal::FragCoordYTransform {
                    contents: c,
                    y_scale: w.y_scale.to_bits(),
                    y_offset: w.y_offset.to_bits(),
                    fb_height: h
                }
            );
            assert!(e.to_string().ends_with(&format!("are not (1, 0) or (-1, {h})")), "{e}");
        }
    }
    let e = fb_y_word(FB_WPOS_Y_SCALE, 0, &Wpos { y_scale: -1.0, y_offset: 0.0 }, 480).unwrap_err();
    assert_eq!(
        e.to_string(),
        "gl_FragCoord/gl_PointCoord y transform (contents 0x10000): scale/offset f32 bits 0xbf800000/0x0 are not (1, 0) or (-1, 480)"
    );
    /* no message says the words are missing on 7.1 */
    assert!(!read("src/v3d/uniform71.rs").contains("is not given on 7.1 yet"));
    /* fill without a transform stops at the first y word */
    let list = [Word { contents: CONSTANT, data: 1 }, Word { contents: FB_PNTC_Y_OFFSET, data: 0 }];
    let mut out = [0u32; 2];
    assert_eq!(fill(&list, &vp(), &[], &mut out), Err(Refusal::FragCoordY { contents: FB_PNTC_Y_OFFSET }));
}

// ---- programs from the 7.1 link ---------------------------------------------

const VS: &str = "attribute vec4 a_pos;
void main() { gl_Position = a_pos; gl_PointSize = 4.0; }
";
const FS_FRAGCOORD: &str = "precision mediump float;
uniform vec4 u_tint;
void main() { gl_FragColor = u_tint * vec4(gl_FragCoord.xy / 64.0, gl_FragCoord.y, 1.0); }
";
const FS_POINTCOORD: &str = "precision mediump float;
void main() { gl_FragColor = vec4(gl_PointCoord, 0.0, 1.0); }
";

fn stream(u: *const ShcV3dUniform, n: u32) -> Vec<Word> {
    if n == 0 {
        return Vec::new();
    }
    // SAFETY: the record's stream of `n` entries, in the open keep.
    unsafe { core::slice::from_raw_parts(u, n as usize) }
        .iter()
        .map(|u| Word { contents: u.contents, data: u.data })
        .collect()
}

/// The three stage lists of a linked 7.1 program (fs, vs, cs).
fn lists(sh: &ShcShader) -> [Vec<Word>; 3] {
    let p = sh.v3d;
    [
        stream(p.fs.uniforms, p.fs.num_uniforms),
        stream(p.vs.uniforms, p.vs.num_uniforms),
        stream(p.cs.uniforms, p.cs.num_uniforms),
    ]
}

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The lists of `vs`/`fs` through `link_sources71` (Triangles), or through
/// `compile_program71_shader` with `prim`.
fn link(vs: &str, fs: &str, prim: Option<ProgramPrim>) -> [Vec<Word>; 3] {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _keep = store::begin_keep().expect("keep");
    store::with_scratch(|a| match prim {
        None => link_sources71(vs.as_bytes(), None, LodKey::NONE, fs.as_bytes(), &[], a, store::keep())
            .map(|r| lists(&r.0))
            .unwrap_or_else(|e| panic!("link: {e:?}")),
        Some(prim) => {
            let v = lower::compile_to_ir(a, sema::Stage::Vertex, a.alloc_str(vs).unwrap()).map_err(|e| e.msg).unwrap();
            let f =
                lower::compile_to_ir(a, sema::Stage::Fragment, a.alloc_str(fs).unwrap()).map_err(|e| e.msg).unwrap();
            compile_program71_shader(&v, &f, ProgramKey { prim, ..ProgramKey::LINK }, a, store::keep())
                .map(|sh| lists(&sh))
                .unwrap_or_else(|e| panic!("{prim:?}: {e:?}"))
        }
    })
    .expect("scratch")
}

/// Fill every list of a program with `wpos` on a `h`-row framebuffer; the
/// y words of the fragment list are checked against `want`.
fn admit(name: &str, l: &[Vec<Word>; 3], codes: &[u32], flip: bool, h: u32) {
    let gl = [0.25f32.to_bits(); 8];
    for (s, list) in l.iter().enumerate() {
        let mut out = vec![0u32; list.len()];
        fill_y(list, &vp(), &Wpos::gl(flip, h), h, &gl, &mut out)
            .unwrap_or_else(|e| panic!("{name} stage {s} flip {flip}: {e}"));
        for (w, o) in list.iter().zip(&out) {
            if let Some(i) = Y_CODES.iter().position(|&c| c == w.contents) {
                assert_eq!(*o, want(flip, h)[i], "{name}: contents {:#x} flip {flip}", w.contents);
            }
        }
    }
    let fs = &l[0];
    for &c in codes {
        assert!(fs.contains(&Word { contents: c, data: 0 }), "{name}: the fragment list has {c:#x}");
    }
    /* every y word the 7.1 compiler emits is one of the four, data 0, and
     * only in the fragment list */
    for (s, list) in l.iter().enumerate() {
        for w in list.iter().filter(|w| w.contents >= 0x1_0000) {
            assert!(Y_CODES.contains(&w.contents) && w.data == 0, "{name} stage {s}: {w:?}");
            assert_eq!(s, 0, "{name}: a y word outside the fragment list");
        }
    }
    /* without a transform the fragment list is refused by name */
    let mut out = vec![0u32; fs.len()];
    assert!(matches!(fill(fs, &vp(), &gl, &mut out), Err(Refusal::FragCoordY { .. })), "{name}");
}

/// A program reading gl_FragCoord, linked at 7.1, is admitted by `fill_y`
/// for a window and an FBO.
#[test]
fn a_gl_fragcoord_program_is_admitted() {
    let l = link(VS, FS_FRAGCOORD, None);
    for (flip, h) in [(true, 48), (false, 48), (true, 1080)] {
        admit("gl_FragCoord", &l, &[FB_WPOS_Y_SCALE, FB_WPOS_Y_OFFSET], flip, h);
    }
}

/// A points program reading gl_PointCoord, compiled at 7.1, is admitted by
/// `fill_y` for a window and an FBO.
#[test]
fn a_gl_pointcoord_program_is_admitted() {
    let l = link(VS, FS_POINTCOORD, Some(ProgramPrim::Points));
    for (flip, h) in [(true, 48), (false, 48)] {
        admit("gl_PointCoord", &l, &[FB_PNTC_Y_SCALE, FB_PNTC_Y_OFFSET], flip, h);
    }
}
