// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
vec4 f(vec2 x) {
    if (x.x < u.x) {
        return texture2D(s, x);
    }
    return u;
}
void main() {
    gl_FragColor = f(v.xy) * v;
}
