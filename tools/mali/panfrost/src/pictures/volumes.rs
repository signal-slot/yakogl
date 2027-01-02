// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A picture of four narrow 3D textures of sixteen slices, each slice drawn
//! into by itself (OpenGL ES 3.0): cleared to a colour of its own with a
//! triangle in the lower left corner, then, the slices in the other order
//! and without a clear, a white triangle in the upper right one. A quarter
//! of the picture shows a texture's slices, slice 0 at the lower left: RGBA8
//! 8 wide and RGBA8 5 wide below, R8 8 wide and RGBA16F 4 wide above. A
//! slice written at a wrong address shows in its neighbours.
//!
//! `volume_again` only samples them: sixteen draws that differ in the
//! texture they read, its filter or its texels, and in uniforms, which the
//! library may record as the draw before over again ([`STEPS`]).

use super::draw::*;
use super::gl::*;
use super::scenes::Scene;

/// This file's pictures.
pub const VOLUMES: &[Scene] = &[
    Scene { name: "volume_slices", vs: VS, fs: SHOW_FS, setup: slices },
    Scene { name: "volume_again", vs: CELL_VS, fs: CELL_FS, setup: again },
];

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

/// One of sixteen cells of 128 pixels.
const CELL_VS: &str = "#version 300 es
in highp vec2 a_pos;
uniform highp vec2 u_cell;
out highp vec2 v_at;
void main() {
    gl_Position = vec4((a_pos + u_cell) * 0.5 - 1.0, 0.0, 1.0);
    v_at = a_pos;
}
";

/// A slice, a grey line to the left and below.
const CELL_FS: &str = "#version 300 es
precision highp float;
uniform highp sampler3D u_volume;
uniform float u_slice;
in highp vec2 v_at;
layout(location = 0) out vec4 o_color;
void main() {
    vec3 c = texture(u_volume, vec3(v_at, u_slice)).rgb;
    o_color = vec4(min(v_at.x, v_at.y) < 0.03 ? vec3(0.3) : c, 1.0);
}
";

/// What happens before a draw.
#[derive(Clone, Copy)]
enum Before {
    Nothing,
    Bind(usize),
    /// Texture 0 is bound: no texture, which reads black.
    Unbind,
    Filter(i32),
    /// Every slice of the texture bound gets other texels.
    Texels,
}

/// The sixteen draws, from the lower left: each with what comes before it
/// and the slice it shows.
const STEPS: [(Before, i32); 16] = [
    (Before::Bind(0), 0),
    (Before::Nothing, 5),
    (Before::Nothing, 10),
    (Before::Nothing, 15),
    (Before::Bind(1), 1),
    (Before::Nothing, 9),
    (Before::Bind(0), 9),
    (Before::Bind(1), 14),
    (Before::Bind(0), 3),
    (Before::Filter(LINEAR), 3),
    (Before::Texels, 3),
    (Before::Nothing, 12),
    (Before::Bind(2), 12),
    (Before::Unbind, 12),
    (Before::Bind(2), 6),
    (Before::Bind(0), 6),
];

/// The texels of a texture `w` wide of `n` bytes each: no two slices alike,
/// and none as with another `salt`.
fn texels(w: i32, n: i32, salt: i32) -> Vec<u8> {
    let at = move |z: i32, y: i32, x: i32, k: i32| {
        let v = match k {
            0 => x * 255 / (w - 1),
            1 => y * 255 / (ROWS - 1),
            _ => z * 255 / (SLICES - 1),
        };
        let lit = (x + y + z + salt) % 3 != 0;
        if lit {
            (v + 60 * salt) % 256
        } else {
            40 * ((z + k + salt) % 4)
        }
    };
    let rows = (0..SLICES).flat_map(|z| (0..ROWS).map(move |y| (z, y)));
    rows.flat_map(|(z, y)| (0..w).flat_map(move |x| (0..n).map(move |k| at(z, y, x, k) as u8))).collect()
}

fn again(c: &Cx) -> Result<Frame, String> {
    const OF: [(i32, u32, u32, i32); 3] = [(8, RGBA8, RGBA, 4), (5, RGBA8, RGBA, 4), (8, R8, RED, 1)];
    let gl = c.gl;
    let data: Vec<_> = OF.iter().zip(0..).map(|(&(w, _, _, n), k)| texels(w, n, k)).collect();
    let others = texels(OF[0].0, OF[0].3, 3);
    // SAFETY: plain GL calls; the texels are of the size given.
    let textures = unsafe {
        (gl.glActiveTexture)(TEXTURE0);
        let mut textures = [0; OF.len()];
        (gl.glGenTextures)(OF.len() as i32, textures.as_mut_ptr());
        for ((&t, (w, inner, format, _)), d) in textures.iter().zip(OF).zip(&data) {
            (gl.glBindTexture)(TEXTURE_3D, t);
            let d = d.as_ptr().cast();
            (gl.glTexImage3D)(TEXTURE_3D, 0, inner as i32, w, ROWS, SLICES, 0, format, UNSIGNED_BYTE, d);
            for (what, v) in [(MIN_FILTER, NEAREST), (MAG_FILTER, NEAREST), (MAX_LEVEL, 0)] {
                (gl.glTexParameteri)(TEXTURE_3D, what, v);
            }
        }
        textures
    };
    let p = c.program()?;
    c.int(p, "u_volume", 0);
    let quad = c.vao(p, &[("a_pos", 2, vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0], 0)], &[0, 1, 2, 2, 1, 3]);
    Ok(Box::new(move |c| {
        let gl = c.gl;
        // SAFETY: plain GL calls, of texture 0 with texels of its size.
        let filter = |v| unsafe {
            (gl.glTexParameteri)(TEXTURE_3D, MIN_FILTER, v);
            (gl.glTexParameteri)(TEXTURE_3D, MAG_FILTER, v);
        };
        // SAFETY: as above.
        let fill = |d: &[u8]| unsafe {
            let (w, _, format, _) = OF[0];
            let d = d.as_ptr().cast();
            (gl.glTexSubImage3D)(TEXTURE_3D, 0, 0, 0, 0, w, ROWS, SLICES, format, UNSIGNED_BYTE, d);
        };
        // SAFETY: a plain GL call.
        let bind = |t| unsafe { (gl.glBindTexture)(TEXTURE_3D, t) };
        bind(textures[0]);
        filter(NEAREST);
        fill(&data[0]);
        c.picture([0.0; 3]);
        c.using(p);
        for (k, (before, slice)) in STEPS.into_iter().enumerate() {
            match before {
                Before::Nothing => {}
                Before::Bind(t) => bind(textures[t]),
                Before::Unbind => bind(0),
                Before::Filter(v) => filter(v),
                Before::Texels => fill(&others),
            }
            c.set(p, "u_cell", 2, &[(k % 4) as f32, (k / 4) as f32]);
            c.set(p, "u_slice", 1, &[(slice as f32 + 0.5) / SLICES as f32]);
            c.draw(quad);
        }
        bind(0);
    }))
}
