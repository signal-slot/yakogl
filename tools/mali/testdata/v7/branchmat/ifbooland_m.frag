// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
uniform bool q;
void main() {
    vec4 a = u; bool b = (m4 * u).x > 0.5; if (b && q) a = w;
    gl_FragColor = a;
}
