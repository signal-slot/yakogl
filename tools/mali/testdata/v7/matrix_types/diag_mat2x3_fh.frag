#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat2x3 m;
uniform mat2x3 n;
uniform mat3x2 t;
uniform mat4 f4;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    mat2x3 p = mat2x3(k); vec3 a = p * u.xy;
    z = vec4(a, 1.0);
}
