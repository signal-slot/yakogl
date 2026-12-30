// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec4 f(vec2 p) {
    return vec4(p, u.x, p.y);
}
void main() {
    gl_FragColor = f(vec2(0.25, 1.5)) + u;
}
