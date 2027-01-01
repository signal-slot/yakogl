// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
uniform bool q;
vec4 mulf(vec4 a) { return m4 * a; }
void main() {
    vec4 a = mulf(q ? m4 * u : w);
    gl_FragColor = a;
}
