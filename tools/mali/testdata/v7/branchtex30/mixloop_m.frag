#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform sampler2D s;
uniform sampler2D s2;
uniform samplerCube cu;
uniform highp sampler3D v3;
uniform highp sampler2DArray ar2;
uniform highp sampler2DShadow sh;
uniform highp isampler2D is2;
const bvec4 BT = bvec4(true);
uniform float k;
uniform bool q;
uniform vec4 r;
vec4 h(vec4 x) {
    return x * k + 1.0;
}
void main() {
    vec4 t = u * k;
    vec4 a = u;
    for (int i = 0; i < 3; i++) a += q ? mix(texture(s, u.xy), w, bvec4(q)) : vec4(0.5);
    z = a;
}
