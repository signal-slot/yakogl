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
struct S { vec4 c; mat4x2 m; }; uniform S st;
void main() {
    vec2 a = st.m * u.xyzw + st.c.xy;
    z = vec4(a, 0.0, 1.0);
}
