// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A picture of a highp varying that the linker puts into one slot with a
//! mediump one. The varying is 2.9995 everywhere, which is 3.0 at 16 bits.
//! The left half takes the colour of an array at it, the right half a colour
//! by comparing it with 3.0: green where the varying is read at 32 bits, red
//! where it is read at 16.

use super::draw::*;
use super::scenes::Scene;

/// This file's pictures.
pub const SLOTS: &[Scene] = &[Scene { name: "slots", vs: VS, fs: FS, setup: slots }];

/// `a_w` is an attribute: of a constant the linker moves the constant into
/// the fragment shader, and there is no varying.
const VS: &str = "#version 300 es
in highp vec2 a_pos;
in highp float a_w;
out mediump vec2 v_at;
out highp float v_w;
void main() {
    gl_Position = vec4(a_pos, 0.0, 1.0);
    v_at = a_pos * 0.5 + 0.5;
    v_w = a_w;
}
";

const FS: &str = "#version 300 es
precision highp float;
precision highp int;
in mediump vec2 v_at;
in highp float v_w;
uniform mediump vec2 u_scale;
uniform highp vec4 u_colour[4];
layout(location = 0) out highp vec4 o_color;
void main() {
    mediump vec2 at = v_at * u_scale;
    vec4 indexed = u_colour[int(v_w)];
    vec4 stepped = mix(vec4(0.1, 0.8, 0.2, 1.0), vec4(0.9, 0.1, 0.1, 1.0), step(3.0, v_w));
    o_color = mix(indexed, stepped, step(0.5, at.x)) * (0.5 + 0.5 * at.y);
}
";

fn slots(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let at = vec![-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
    let v = c.vao(p, &[("a_pos", 2, at, 0), ("a_w", 1, vec![2.9995; 4], 0)], &[0, 1, 2, 2, 1, 3]);
    c.set(p, "u_scale", 2, &[1.0; 2]);
    let (blue, green, red) = ([0.1, 0.1, 0.9, 1.0], [0.1, 0.8, 0.2, 1.0], [0.9, 0.1, 0.1, 1.0]);
    c.set(p, "u_colour", 4, &[blue, blue, green, red].concat());
    Ok(Box::new(move |c| {
        c.picture([0.0; 3]);
        c.draw(v);
    }))
}
