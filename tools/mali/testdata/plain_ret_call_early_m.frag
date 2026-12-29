// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
float g(float x) {
    return x * x + u.y;
}
float f(float x) {
    if (x < u.x) {
        return g(x);
    }
    return g(x * u.z);
}
void main() {
    gl_FragColor = v * f(v.x);
}
