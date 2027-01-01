#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 u;
in mediump vec4 w;
out highp vec4 z;
uniform mat2x4 m;
uniform mat2x4 n;
uniform mat4x2 t;
uniform mat4 f4;
uniform vec4 r;
uniform float k;
uniform int i;
const mat2x4 K = mat2x4(1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0);
void main() {
    vec4 a = K * u.xy;
    z = a;
    gl_Position = pos;
}
