// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec2 f(vec2 p) {
    return u.x < p.y ? p.yx : u.zw;
}
void main() {
    gl_FragColor = vec4(f(vec2(0.25, 1.5)), u.xy);
}
