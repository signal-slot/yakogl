// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
uniform mat4 m4;
uniform float k;
void main() {
    vec4 a = u; for (int i = 0; i < 3; i++) { a *= k; if ((m4 * a).x > 0.5) break; }
    gl_FragColor = a;
}
