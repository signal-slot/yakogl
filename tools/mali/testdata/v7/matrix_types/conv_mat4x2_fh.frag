#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat4x2 m;
uniform mat4x2 n;
uniform mat2x4 t;
uniform mat4 f4;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    mat4x2 p = mat4x2(f4); vec2 a = p * u.xyzw;
    z = vec4(a, 0.0, 1.0);
}
