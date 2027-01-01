// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
uniform mat4 m4;
uniform mat4 n4;
uniform vec4 r;
void main() {
    vec4 a = u; if (-(m4 * u).x > (n4 * u).x) a = r;
    gl_FragColor = a;
}
