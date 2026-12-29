// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
float f(float x) {
    return x * x + 0.5;
}
void main() {
    float b = v.x * u.x;
    gl_FragColor = vec4(b, f(v.y), 0.0, 1.0);
}
