#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 pos;
in highp vec4 u;
in mediump vec4 w;
out highp vec4 z;
uniform mat4x2 m;
uniform mat4x2 n;
uniform mat2x4 tn;
uniform mat2x4 nn;
uniform vec4 r;
uniform float k;
uniform int i;
struct S { vec4 c; mat4x2 m; }; uniform S st;
void main() {
    vec4 a = transpose(st.m) * u.xy;
    z = a;
    gl_Position = pos;
}
