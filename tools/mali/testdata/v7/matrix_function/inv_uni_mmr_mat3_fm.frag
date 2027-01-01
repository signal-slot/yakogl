#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat3 m;
uniform mat3 n;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    mat3 e = n * inverse(m); vec3 a = e * u.xyz;
    z = vec4(a, 1.0);
}
