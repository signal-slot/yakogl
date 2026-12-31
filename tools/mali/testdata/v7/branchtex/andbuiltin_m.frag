// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 h;
uniform vec4 w;
uniform mat4 m;
uniform float k;
uniform bool q;
float g(vec2 p) {
    return p.x * 2.0 + p.y;
}
void main() {
    gl_FragColor = v;
    if (q && h.x > dot(vec2(h.x, w.y), v.xy)) gl_FragColor = v.yxzw;
}
