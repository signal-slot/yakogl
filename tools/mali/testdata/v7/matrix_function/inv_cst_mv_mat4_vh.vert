#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 u;
in mediump vec4 w;
out highp vec4 z;
uniform mat4 m;
uniform mat4 n;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    vec4 a = inverse(mat4(vec4(1.0, 5.1, 9.2, 13.3), vec4(2.1, 6.2, 10.3, 14.4), vec4(3.2, 7.3, 11.4, 15.5), vec4(4.3, 8.4, 12.5, 16.6))) * u.xyzw;
    z = a;
    gl_Position = pos;
}
