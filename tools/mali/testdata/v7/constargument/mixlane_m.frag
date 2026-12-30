// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec4 f(vec2 p) {
    return mix(u, u.wzyx, p.y);
}
void main() {
    gl_FragColor = f(vec2(1.5, 0.25));
}
