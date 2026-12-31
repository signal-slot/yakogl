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
uniform float k;
uniform bool q;
uniform vec4 r;
vec4 h(vec4 x) {
    return x * k + 1.0;
}
const vec2 C2 = vec2(0.25);
const vec4 C4 = vec4(0.5);
vec4 h2(vec4 x, vec4 y) {
    return x * y + k;
}
vec4 tx(vec2 p) {
    return texture(s, p);
}
void main() {
    vec4 t = u * k;
    
    z = q ? textureGrad(s, u.xy, vec2(0.0), vec2(0.0)) : texture(s2, w.xy);
}
