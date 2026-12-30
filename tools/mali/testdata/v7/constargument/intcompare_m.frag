// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
float f(int i) {
    return i > 1 ? u.x : u.y * float(i);
}
void main() {
    gl_FragColor = vec4(f(1), f(3), u.zw);
}
