// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
float f(float p) {
    return 3.0 / p;
}
void main() {
    gl_FragColor = vec4(f(2.0)) * u;
}
