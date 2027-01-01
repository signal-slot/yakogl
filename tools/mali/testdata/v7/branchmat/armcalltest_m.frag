// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
uniform vec4 r;
uniform bool q;
bool test(vec4 a) { return q && (m4 * a).x > 0.5; }
void main() {
    vec4 a = test(u) ? w : r;
    gl_FragColor = a;
}
