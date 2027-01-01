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
uniform mat2x4 ma[3];
void main() {
    vec4 a = ma[i] * u.xy;
    z = a;
    gl_Position = pos;
}
