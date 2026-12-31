// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform mat4 m4;
uniform vec4 r;
uniform bool q;
void main() {
    vec4 o = r;
    if ((m4 * u).x > 0.5) o = q ? texture2D(s, u.xy) : u;
    gl_FragColor = o;
}
