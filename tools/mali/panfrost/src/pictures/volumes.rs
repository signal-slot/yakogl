// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A picture of four narrow 3D textures of sixteen slices, each slice drawn
//! into by itself (OpenGL ES 3.0): cleared to a colour of its own with a
//! triangle in the lower left corner, then, the slices in the other order
//! and without a clear, a white triangle in the upper right one. A quarter
//! of the picture shows a texture's slices, slice 0 at the lower left: RGBA8
//! 8 wide and RGBA8 5 wide below, R8 8 wide and RGBA16F 4 wide above. A
//! slice written at a wrong address shows in its neighbours.

use super::draw::*;
use super::gl::*;
use super::scenes::Scene;

/// This file's pictures.
pub const VOLUMES: &[Scene] = &[Scene { name: "volume_slices", vs: VS, fs: SHOW_FS, setup: slices }];

const SLICES: i32 = 16;
const ROWS: i32 = 6;

const VS: &str = "#version 300 es
in highp vec2 a_pos;
void main() {
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
";

const FILL_FS: &str = "#version 300 es
precision highp float;
uniform vec4 u_colour;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = u_colour;
}
";

/// The sixteen slices in 4 by 4 cells of 64 pixels, a line between them.
const SHOW_FS: &str = "#version 300 es
precision highp float;
precision highp int;
uniform highp sampler3D u_volume;
uniform vec2 u_corner;
uniform vec2 u_size;
layout(location = 0) out vec4 o_color;
void main() {
    vec2 at = (gl_FragCoord.xy - u_corner) / 64.0;
    vec2 cell = floor(at);
    vec2 in_cell = (at - cell) * 64.0;
    ivec3 texel = ivec3(ivec2((at - cell) * u_size), int(cell.y * 4.0 + cell.x));
    vec3 c = texelFetch(u_volume, texel, 0).rgb;
    bool line = min(in_cell.x, in_cell.y) < 2.0;
    o_color = vec4(line ? vec3(0.3) : c, 1.0);
}
";

/// Slice `z`'s two colours.
fn colours(z: i32) -> [[f32; 4]; 2] {
    let (r, g, b) = ((z & 3) as f32 / 3.0, (z >> 2) as f32 / 3.0, (z % 5) as f32 / 4.0);
    [[0.15 + 0.7 * r, 0.15 + 0.7 * g, 0.15 + 0.7 * b, 1.0], [0.85 - 0.7 * r, 0.5 - 0.3 * g, 0.85 - 0.7 * b, 1.0]]
}

fn slices(c: &Cx) -> Result<Frame, String> {
    const OF: [(i32, u32, u32, u32); 4] = [
        (8, RGBA8, RGBA, UNSIGNED_BYTE),
        (5, RGBA8, RGBA, UNSIGNED_BYTE),
        (8, R8, RED, UNSIGNED_BYTE),
        (4, RGBA16F, RGBA, HALF_FLOAT),
    ];
    let gl = c.gl;
    let mut fbo = 0;
    // SAFETY: plain GL calls; no texel data is given.
    let textures = unsafe {
        (gl.glGenFramebuffers)(1, &mut fbo);
        (gl.glActiveTexture)(TEXTURE0);
        OF.map(|(w, inner, format, ty)| {
            let mut t = 0;
            (gl.glGenTextures)(1, &mut t);
            (gl.glBindTexture)(TEXTURE_3D, t);
            (gl.glTexImage3D)(TEXTURE_3D, 0, inner as i32, w, ROWS, SLICES, 0, format, ty, std::ptr::null());
            for (what, v) in [(MIN_FILTER, NEAREST), (MAG_FILTER, NEAREST), (MAX_LEVEL, 0)] {
                (gl.glTexParameteri)(TEXTURE_3D, what, v);
            }
            t
        })
    };
    let fill = c.program_of(VS, FILL_FS)?;
    let corner = |x: f32, y: f32| c.vao(fill, &[("a_pos", 2, vec![x, y, -x * 0.5, y, x, -y * 0.5], 0)], &[]);
    let corners = [corner(-1.0, -1.0), corner(1.0, 1.0)];
    let show = c.program()?;
    c.int(show, "u_volume", 0);
    let quad = c.vao(show, &[("a_pos", 2, vec![-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0], 0)], &[0, 1, 2, 2, 1, 3]);
    Ok(Box::new(move |c| {
        let gl = c.gl;
        c.using(fill);
        for (&t, (w, ..)) in textures.iter().zip(OF) {
            for (again, k) in [false, true].into_iter().flat_map(|a| (0..SLICES).map(move |k| (a, k))) {
                let z = if again { SLICES - 1 - k } else { k };
                let [clear, colour] = colours(z);
                // SAFETY: plain GL calls.
                unsafe {
                    (gl.glBindTexture)(TEXTURE_3D, 0);
                    (gl.glBindFramebuffer)(FRAMEBUFFER, fbo);
                    (gl.glFramebufferTextureLayer)(FRAMEBUFFER, COLOR0, t, 0, z);
                    let st = (gl.glCheckFramebufferStatus)(FRAMEBUFFER);
                    if st != COMPLETE {
                        c.note(format!("framebuffer of a slice: status {st:#x}"));
                    }
                    (gl.glViewport)(0, 0, w, ROWS);
                    (gl.glDisable)(DEPTH_TEST);
                    (gl.glDisable)(BLEND);
                    if !again {
                        (gl.glClearColor)(clear[0], clear[1], clear[2], clear[3]);
                        (gl.glClear)(COLOR_BIT);
                    }
                }
                c.set(fill, "u_colour", 4, if again { &[1.0; 4] } else { &colour });
                c.draw(corners[usize::from(again)]);
            }
        }
        c.picture([0.0; 3]);
        c.using(show);
        for (k, (&t, (w, ..))) in textures.iter().zip(OF).enumerate() {
            let at = [(k % 2 * 256) as i32, (k / 2 * 256) as i32];
            // SAFETY: plain GL calls.
            unsafe {
                (gl.glBindTexture)(TEXTURE_3D, t);
                (gl.glViewport)(at[0], at[1], 256, 256);
            }
            c.set(show, "u_corner", 2, &at.map(|v| v as f32));
            c.set(show, "u_size", 2, &[w as f32, ROWS as f32]);
            c.draw(quad);
        }
        // SAFETY: as above.
        unsafe { (gl.glBindTexture)(TEXTURE_3D, 0) };
    }))
}
