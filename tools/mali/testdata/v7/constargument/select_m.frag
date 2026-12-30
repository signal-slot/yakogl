// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
float f(float p) {
    return u.x < 0.5 ? p : u.y;
}
void main() {
    gl_FragColor = vec4(f(3.0), u.zw, 1.0);
}
