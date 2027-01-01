// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
vec4 mulf(vec4 a) { return m4 * a; }
void main() {
    vec4 a = u; if (mulf(u).x > 0.5) a = w;
    gl_FragColor = a;
}
