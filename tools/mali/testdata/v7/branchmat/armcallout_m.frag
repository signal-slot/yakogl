// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
uniform mat4 m4;
void two(in vec4 a, out vec4 b) { b = a.x < 0.0 ? a : m4 * a; }
void main() {
    vec4 a; two(u, a);
    gl_FragColor = a;
}
