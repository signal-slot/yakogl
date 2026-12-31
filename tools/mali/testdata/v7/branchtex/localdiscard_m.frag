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
    vec2 t = u.xy;
    if (u.x < 0.0) discard;
    vec4 c = texture2D(s, t);
    gl_FragColor = c;
}
