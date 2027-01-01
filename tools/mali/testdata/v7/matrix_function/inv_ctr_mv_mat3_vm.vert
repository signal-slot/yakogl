#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 pos;
in highp vec4 u;
in mediump vec4 w;
out highp vec4 z;
uniform mat3 m;
uniform mat3 n;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    vec3 a = inverse(mat3(u.xyz * k, u.yzw * k, u.zwx * k)) * u.xyz;
    z = vec4(a, 1.0);
    gl_Position = pos;
}
