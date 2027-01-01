#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat2x3 m;
uniform mat2x3 n;
uniform mat3x2 tn;
uniform mat3x2 nn;
uniform vec4 r;
uniform float k;
uniform int i;
struct S { vec4 c; vec4 d; }; uniform S st;
void main() {
    vec3 a = outerProduct(st.c.xyz, st.d.xy) * u.xy;
    z = vec4(a, 1.0);
}
