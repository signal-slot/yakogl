#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat2x3 m;
uniform mat2x3 n;
uniform mat3x2 tn;
uniform mat3x2 nn;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    vec2 a = transpose(mat2x3(vec3(1.0, 3.1, 5.2), vec3(2.1, 4.2, 6.3))) * u.xyz;
    z = vec4(a, 0.0, 1.0);
}
