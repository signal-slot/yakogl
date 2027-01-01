#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat3 m;
uniform mat3 n;
uniform mat3 t;
uniform mat4 f4;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    mat3 p = mat3(k, 0.5, w.x, 2.0, u.y, 1.0, r.x, 3.0, k); vec3 a = transpose(p) * u.xyz;
    z = vec4(a, 1.0);
}
