// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
float f(float p, float q) {
    return p < u.x ? p : q;
}
void main() {
    gl_FragColor = u * f(0.25, 1.5);
}
