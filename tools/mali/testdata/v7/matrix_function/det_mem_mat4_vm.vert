#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 pos;
in highp vec4 u;
in mediump vec4 w;
out highp vec4 z;
uniform mat4 m;
uniform mat4 n;
uniform vec4 r;
uniform float k;
uniform int i;
struct S { vec4 c; mat4 m; }; uniform S st;
void main() {
    float a = determinant(st.m);
    z = vec4(a);
    gl_Position = pos;
}
