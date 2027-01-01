#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat3x2 m;
uniform mat3x2 n;
uniform mat2x3 t;
uniform mat4 f4;
uniform vec4 r;
uniform float k;
uniform int i;
const mat3x2 K = mat3x2(1.0, 2.0, 3.0, 4.0, 5.0, 6.0);
void main() {
    vec2 a = K * u.xyz;
    z = vec4(a, 0.0, 1.0);
}
