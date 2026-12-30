// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
float g(vec2 q) {
    return u.x < 0.5 ? q.x : q.y;
}
float f(vec2 p) {
    return g(p.yx) * p.y;
}
void main() {
    gl_FragColor = u * f(vec2(0.25, 1.5));
}
