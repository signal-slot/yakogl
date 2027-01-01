#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 u;
in mediump vec4 w;
out highp vec4 z;
uniform mat2x3 m;
uniform mat2x3 n;
uniform mat3x2 t;
uniform mat4 f4;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    mat2x3 p = mat2x3(k, 0.5, w.x, 2.0, u.y, 1.0); vec3 a = p * u.xy;
    z = vec4(a, 1.0);
    gl_Position = pos;
}
