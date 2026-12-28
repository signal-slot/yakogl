// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
float f(float x) {
    if (x < u.x) {
        return clamp(x * u.y, 0.0, 1.0);
    } else if (x < u.z) {
        return exp(-u.w * x);
    }
    float g = u.w * x;
    return exp(-g * g);
}
void main() {
    gl_FragColor = v * f(v.x);
}
