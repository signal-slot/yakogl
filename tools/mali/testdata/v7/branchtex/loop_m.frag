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
void main() {
    vec4 t = u * k;
    vec4 a = u;
    for (int i = 0; i < 3; i++) a += q ? texture2D(s, u.xy) : w;
    gl_FragColor = a;
}
