// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
vec4 f(vec4 p) {
    return vec4(0.5, 3.0, -0.75, 2.0) / p;
}
void main() {
    gl_FragColor = f(vec4(0.5, 3.0, -0.75, 2.0)) * u;
}
