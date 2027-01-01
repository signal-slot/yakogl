#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat3x4 m;
uniform mat3x4 n;
uniform mat4x3 t;
uniform mat4 f4;
uniform vec4 r;
uniform float k;
uniform int i;
struct S { vec4 c; mat3x4 m; }; uniform S st;
void main() {
    vec4 a = st.m * u.xyz + st.c.xyzw;
    z = a;
}
