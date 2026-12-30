// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec2 f(float p) {
    return vec2(0.25, 1.5);
}
void main() {
    gl_FragColor = u * f(u.x).y;
}
