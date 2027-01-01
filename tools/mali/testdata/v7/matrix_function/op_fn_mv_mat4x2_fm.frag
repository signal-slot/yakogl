#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat4x2 m;
uniform mat4x2 n;
uniform mat2x4 tn;
uniform mat2x4 nn;
uniform vec4 r;
uniform float k;
uniform int i;
vec2 g(vec2 a) { return a * k + r.xy; }
void main() {
    vec2 a = outerProduct(g(u.xy), u.xyzw) * u.xyzw;
    z = vec4(a, 0.0, 1.0);
}
