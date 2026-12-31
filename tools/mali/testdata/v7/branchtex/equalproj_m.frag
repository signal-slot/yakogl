// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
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
    return texture2D(s, p);
}
void main() {
    vec4 t = u * k;
    vec4 a = vec4(0.0);
    for (int i = 0; i < 3; i++) a += q ? texture2DProj(s, vec3(0.5)) : vec4(0.5);
    gl_FragColor = a;
}
