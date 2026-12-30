// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 u;
vec4 f(float p) {
    return u * p + vec4(p);
}
void main() {
    gl_FragColor = f(1.5);
}
