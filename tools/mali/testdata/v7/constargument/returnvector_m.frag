// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec4 f(vec2 p) {
    return vec4(0.25, 1.5, -0.75, 2.0);
}
void main() {
    gl_FragColor = u + f(vec4(0.25, 1.5, -0.75, 2.0).wy);
}
