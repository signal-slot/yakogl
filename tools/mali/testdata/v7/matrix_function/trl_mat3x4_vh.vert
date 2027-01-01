#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 u;
in mediump vec4 w;
out highp vec4 z;
uniform mat3x4 m;
uniform mat3x4 n;
uniform mat4x3 t;
uniform mat4 f4;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    mat4x3 p = transpose(m); vec3 a = p * u.xyzw;
    z = vec4(a, 1.0);
    gl_Position = pos;
}
