// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
uniform bool q;
void main() {
    vec4 a = u; if (q) { if ((m4 * u).x > 0.5) a = w; }
    gl_FragColor = a;
}
