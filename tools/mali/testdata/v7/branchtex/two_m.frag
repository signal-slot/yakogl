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
    
    gl_FragColor = (q ? texture2D(s, u.xy) : u) + (k > 0.5 ? texture2D(s2, w.xy) : w);
}
