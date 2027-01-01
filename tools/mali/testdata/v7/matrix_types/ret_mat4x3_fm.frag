#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat4x3 m;
uniform mat4x3 n;
uniform mat3x4 t;
uniform mat4 f4;
uniform vec4 r;
uniform float k;
uniform int i;
mat4x3 f(vec4 y) { return mat4x3(vec3(y.x, k, k), vec3(y.x, k, k), vec3(y.x, k, k), vec3(y.x, k, k)); }
void main() {
    vec3 a = f(u.xyzw) * w.xyzw;
    z = vec4(a, 1.0);
}
