// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform sampler2D s2;
uniform float k;
uniform int n;
uniform bool q;
uniform vec4 r;
uniform vec4 ar[4];
uniform mat2 t;
float f(float x) {
    if (x > k) {
        return x * 2.0;
    }
    return x + 1.0;
}
void main() {
    gl_FragColor = vec4(texture2D(s2, vec2(max(max((t * u.xy).x, 0.5), 0.25), f(u.y))).x);
}
