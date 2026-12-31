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
void main() {
    vec4 g = u * 2.0;
    vec2 t = u.xy * k;
    vec4 c = w;
    for (int i = 0; i < 3; i++) c += textureCube(cu, vec3(t, 1.0));
    gl_FragColor = c;
}
