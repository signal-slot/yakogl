// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! Two pictures of a constant whose name another scope has too. `const_array`
//! is the colour of an array's last element, where another function has a
//! smaller constant of the size's name: green, and red where that one is
//! taken. `const_loop` is a sum over a loop whose variable has the name of a
//! constant outside: white, and blue where the constant is taken.

use super::draw::*;
use super::scenes::Scene;

/// This file's pictures.
pub const NAMES: &[Scene] = &[
    Scene { name: "const_array", vs: VS, fs: ARRAY, setup: names },
    Scene { name: "const_loop", vs: VS, fs: LOOP, setup: names },
];

const VS: &str = "attribute highp vec2 a_pos;
varying mediump vec2 v_at;
void main() {
    gl_Position = vec4(a_pos, 0.0, 1.0);
    v_at = a_pos * 0.5 + 0.5;
}
";

const ARRAY: &str = "precision highp float;
varying mediump vec2 v_at;
uniform vec4 u_colour[4];
vec4 f() {
    const int N = 2;
    vec4 a[N];
    for (int k = 0; k < N; k++) a[k] = u_colour[k] * v_at.x;
    return a[N - 1];
}
vec4 g() {
    const int N = 4;
    vec4 a[N];
    for (int k = 0; k < N; k++) a[k] = u_colour[k] * (0.5 + 0.5 * v_at.y);
    return a[N - 1];
}
void main() { gl_FragColor = vec4((g() + 0.1 * f()).rgb, 1.0); }
";

const LOOP: &str = "precision highp float;
varying mediump vec2 v_at;
uniform vec4 u_colour[4];
const int i = 2;
void main() {
    vec4 a[3];
    a[0] = u_colour[1] * (0.5 + 0.5 * v_at.y);
    a[1] = u_colour[3] * (0.5 + 0.5 * v_at.y);
    a[i] = u_colour[2] * (0.5 + 0.5 * v_at.x);
    vec4 r = vec4(0.0);
    for (int i = 0; i < 3; i++) r += a[i];
    gl_FragColor = vec4(r.rgb, 1.0);
}
";

fn names(c: &Cx) -> Result<Frame, String> {
    let p = c.program()?;
    let at = vec![-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
    let v = c.vao(p, &[("a_pos", 2, at, 0)], &[0, 1, 2, 2, 1, 3]);
    let (grey, red, blue, green) =
        ([0.2, 0.2, 0.2, 1.0], [0.9, 0.0, 0.0, 1.0], [0.0, 0.0, 0.9, 1.0], [0.0, 0.9, 0.0, 1.0]);
    c.set(p, "u_colour", 4, &[grey, red, blue, green].concat());
    Ok(Box::new(move |c| {
        c.picture([0.0; 3]);
        c.draw(v);
    }))
}
