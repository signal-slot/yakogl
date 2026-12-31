// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
attribute highp vec4 c;
attribute mediump vec4 d;
varying mediump vec4 o;
precision mediump float;
uniform sampler2D s;
uniform sampler2D s2;
uniform samplerCube cu;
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
    return texture2DLod(s, p, 0.0);
}
void main() {
    vec4 u = c;
    vec4 w = d;
    vec4 t = c * k;
    
    o = q ? texture2DLod(s, vec2(0.5), 1.0) : vec4(0.0);
    gl_Position = pos;
}
