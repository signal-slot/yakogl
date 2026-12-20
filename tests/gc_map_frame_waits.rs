// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (X2): a vector map's frame -- stencil clip masks, fills with a
//! packed colour, background quads -- is one kick, reads nothing back on the
//! CPU and never waits for the GPU inside a draw.
//!
//! The draws are the shapes of the peer's Mapbox Streets trace on the X2:
//!
//! - the clip masks: colour writes off, no blending, no depth test, one
//!   quad (6 u16 indices) per tile, each with its own stencil reference
//!   (`glStencilFunc(GL_ALWAYS, ref, 0)`);
//! - the fills (program "80"): `glStencilFunc(GL_EQUAL, ref, 255)`, then
//!   3375 u16 indices from an element buffer; `a_pos` an `ivec2` from a
//!   GL_SHORT x2 integer array, `a_color` a `vec4` from a GL_FLOAT x2 array
//!   (the packed colour), `a_opacity` a `vec2` from a GL_FLOAT x2 array;
//! - the background (program "74"): `glDepthRangef` near 1, the stencil test
//!   off, one quad per tile.
//!
//! On the board the mask and background quads blocked 5-15 ms each, all of
//! it in one GPU wait inside glDrawElements, and every fill spent 0.8-1.1 us
//! per index on the CPU. Both came from `a_color`. The GL core converted
//! that array (narrower than its input) to four floats per vertex, so it
//! read every index and every vertex from their non-cacheable mapping, and
//! the back end copied each converted array into its 1 MB frame arena. A
//! frame of fills filled the arena several times over. Each time it was
//! full the back end submitted the stream and opened the next of its four
//! stream slots (`frame_open`), and a slot is reused only once its kick has
//! completed. With four or more kicks a frame, the first draw of the next
//! frame -- a clip mask or a background quad -- waited for this frame's
//! first kick: the wait the board measured. The fill draws rarely waited,
//! because the GPU had by then retired the slot they opened.
//!
//! The GC7000's fetch fills the components an array lacks with (0, 0, 0, 1)
//! (`GLES_ATTRIBF_NARROW`, tests/gc_narrow_attrib_in_place.rs), so the packed
//! colour is fetched in place: nothing goes into the arena, the frame is one
//! kick, and no draw waits. Without that (the claim taken out of the back
//! end's table) this scene makes 4 kicks a frame, 4 waits outside the swap
//! (the first in a clip mask) and 100 CPU reads of element buffers.
//!
//! How it runs: the real GL core and the real Vivante back end over the
//! stand-in OSAL of `common/gc_scenes.rs` (a kick completes when the CPU
//! waits for it or for a later one, `Gpu::Lag`), frames 3..=6 counted.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_map_frame_waits
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

#[path = "common/gc_scenes.rs"]
mod gc_scenes;

use core::ffi::c_void;
use gc_scenes::{no_error, run, shader, step, Counts, Gpu};
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawElements;
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram,
};
use yakogl::gl::state::{
    glClear, glClearStencil, glColorMask, glDepthRangef, glDisable, glEnable, glStencilFunc, glStencilMask, glStencilOp,
};
use yakogl::gl::types::*;
use yakogl::gl::vao::{glBindVertexArray, glGenVertexArrays};
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribIPointer, glVertexAttribPointer};

const MASK_VS: &str = "#version 300 es\nin highp ivec2 a_pos;\n\
    void main() { gl_Position = vec4(vec2(a_pos) / 8192.0 - 0.5, 0.0, 1.0); }\n";
const MASK_FS: &str = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
const FILL_VS: &str = "#version 300 es\nin highp ivec2 a_pos;\nin highp vec4 a_color;\nin highp vec2 a_opacity;\n\
    out highp vec4 v;\n\
    void main() { v = a_color * a_opacity.x; gl_Position = vec4(vec2(a_pos) / 8192.0 - 0.5, 0.0, 1.0); }\n";
const FILL_FS: &str =
    "#version 300 es\nprecision mediump float;\nin highp vec4 v;\nout vec4 o;\nvoid main() { o = v; }\n";
const BG_FS: &str =
    "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(0.9, 0.9, 0.8, 1.0); }\n";

/// Tiles of the frame: one clip mask, one fill and one background quad each.
const TILES: GLint = 100;
/// The fill's vertices and indices (the trace's fills draw 894..4122).
const FILL_VERTS: usize = 2000;
const FILL_INDICES: usize = 3375;

/// A linked program with its attributes at 0, 1, 2 in the order named.
fn program(vs: &str, fs: &str, attribs: &[&core::ffi::CStr]) -> GLuint {
    // SAFETY: plain GL calls; the names are NUL-terminated.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        for (i, name) in attribs.iter().enumerate() {
            glBindAttribLocation(p, i as GLuint, name.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed: {vs:?}");
        p
    }
}

/// A buffer object on `target` holding `bytes`, left bound.
fn buffer(target: GLenum, bytes: &[u8]) -> GLuint {
    let mut b: GLuint = 0;
    // SAFETY: plain GL calls; `bytes` outlives glBufferData.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(target, b);
        glBufferData(target, bytes.len() as GLsizeiptr, bytes.as_ptr() as *const c_void, GL_STATIC_DRAW);
    }
    b
}

fn le16(v: impl Iterator<Item = u16>) -> Vec<u8> {
    v.flat_map(u16::to_le_bytes).collect()
}

/// The programs, the two vertex array objects, and the frame.
fn map() -> Box<dyn FnMut()> {
    let mask = program(MASK_VS, MASK_FS, &[c"a_pos"]);
    let fill = program(FILL_VS, FILL_FS, &[c"a_pos", c"a_color", c"a_opacity"]);
    let bg = program(MASK_VS, BG_FS, &[c"a_pos"]);
    let (mut quad, mut tile) = (0, 0);
    // SAFETY: plain GL calls; the pointers are buffer offsets.
    unsafe {
        glGenVertexArrays(1, &mut quad);
        glBindVertexArray(quad);
        buffer(GL_ARRAY_BUFFER, &le16([0u16, 0, 8192, 0, 0, 8192, 8192, 8192].into_iter()));
        glVertexAttribIPointer(0, 2, GL_SHORT, 4, core::ptr::null());
        glEnableVertexAttribArray(0);
        buffer(GL_ELEMENT_ARRAY_BUFFER, &le16([0u16, 1, 2, 2, 1, 3].into_iter()));

        glGenVertexArrays(1, &mut tile);
        glBindVertexArray(tile);
        buffer(GL_ARRAY_BUFFER, &le16((0..FILL_VERTS * 2).map(|i| (i * 37 % 8192) as u16)));
        glVertexAttribIPointer(0, 2, GL_SHORT, 4, core::ptr::null());
        let floats: Vec<u8> = (0..FILL_VERTS * 2).flat_map(|i| (i as f32 / 4096.0).to_le_bytes()).collect();
        buffer(GL_ARRAY_BUFFER, &floats);
        glVertexAttribPointer(1, 2, GL_FLOAT, 0, 8, core::ptr::null());
        buffer(GL_ARRAY_BUFFER, &floats);
        glVertexAttribPointer(2, 2, GL_FLOAT, 0, 8, core::ptr::null());
        for i in 0..3 {
            glEnableVertexAttribArray(i);
        }
        buffer(GL_ELEMENT_ARRAY_BUFFER, &le16((0..FILL_INDICES).map(|i| (i * 7 % FILL_VERTS) as u16)));
        glBindVertexArray(0);
        glDisable(GL_CULL_FACE);
    }
    no_error("the map's setup");
    // SAFETY: plain GL calls on the objects made above.
    Box::new(move || unsafe {
        step("stencil clear");
        glStencilMask(0xff);
        glClearStencil(0);
        glClear(GL_STENCIL_BUFFER_BIT);
        step("clip masks");
        glEnable(GL_STENCIL_TEST);
        glDisable(GL_BLEND);
        glColorMask(0, 0, 0, 0);
        glDisable(GL_DEPTH_TEST);
        glUseProgram(mask);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        glBindVertexArray(quad);
        for t in 0..TILES {
            glStencilFunc(GL_ALWAYS, 4 + t, 0);
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, core::ptr::null());
        }
        step("fills");
        glColorMask(1, 1, 1, 1);
        glEnable(GL_BLEND);
        glEnable(GL_DEPTH_TEST);
        glUseProgram(fill);
        glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
        glBindVertexArray(tile);
        for t in 0..TILES {
            glStencilFunc(GL_EQUAL, 4 + t, 255);
            glDrawElements(GL_TRIANGLES, FILL_INDICES as GLsizei, GL_UNSIGNED_SHORT, core::ptr::null());
        }
        step("background");
        glUseProgram(bg);
        glDepthRangef(0.99978, 0.99978);
        glDisable(GL_STENCIL_TEST);
        glBindVertexArray(quad);
        for _ in 0..TILES {
            glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, core::ptr::null());
        }
        glDepthRangef(0.0, 1.0);
        glBindVertexArray(0);
    })
}

#[test]
fn a_map_frame_is_one_kick_with_no_wait_inside_a_draw() {
    let (frames, events) = run(Gpu::Lag, map);
    let ceil = Counts { kicks: 1, ..Counts::default() };
    for (n, f) in frames.iter().enumerate() {
        let over = f.within(&ceil);
        assert!(over.is_empty(), "frame {}: {over:?} over {ceil:?}: {f:?}, last frame {events:?}", n + 3);
    }
}
