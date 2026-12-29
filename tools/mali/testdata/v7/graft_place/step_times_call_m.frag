// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
float f(float x) {
    return x * x + 0.5;
}
void main() {
    gl_FragColor = vec4(v.x * u.x + step(0.5, v.y) * f(v.z), 0.0, 0.0, 1.0);
}
