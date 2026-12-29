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
    gl_FragColor = vec4(pow(b, 2.0) * f(v.y));
}
