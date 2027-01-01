#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 u;
in mediump vec4 w;
out highp vec4 z;
uniform mat3 m;
uniform mat3 n;
uniform vec4 r;
uniform float k;
uniform int i;
const mat3 K = mat3(vec3(1.0, 4.1, 7.2), vec3(2.1, 5.2, 8.3), vec3(3.2, 6.3, 9.4));
void main() {
    vec3 a = inverse(K) * u.xyz;
    z = vec4(a, 1.0);
    gl_Position = pos;
}
