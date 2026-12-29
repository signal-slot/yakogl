// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
float g(float x) {
    return exp(-x);
}
float f(float x) {
    return g(x * u.x);
}
void main() {
    gl_FragColor = vec4(f(v.x), f(v.y), 0.0, 1.0);
}
