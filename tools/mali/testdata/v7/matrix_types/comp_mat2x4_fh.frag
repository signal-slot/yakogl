#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat2x4 m;
uniform mat2x4 n;
uniform mat4x2 t;
uniform mat4 f4;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    mat2x4 p = matrixCompMult(m, n); vec4 a = p * u.xy;
    z = a;
}
