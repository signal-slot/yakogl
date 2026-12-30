// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
ivec2 f(ivec2 p) {
    return u.x < 0.5 ? p : ivec2(u.zw);
}
void main() {
    gl_FragColor = vec4(f(ivec2(2, 5)), 0.0, 1.0);
}
