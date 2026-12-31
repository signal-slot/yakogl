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
void main() {
    vec4 u = c;
    vec4 w = d;
    vec4 t = c * k;
    
    o = vec4(q && textureCubeLod(cu, u.xyz, 0.0).x > 0.5);
    gl_Position = pos;
}
