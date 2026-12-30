// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
float f(float p) {
    return 1.0;
}
void main() {
    gl_FragColor = u * f(1.0);
}
