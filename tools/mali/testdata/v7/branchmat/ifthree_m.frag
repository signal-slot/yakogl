// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
uniform mat4 n4;
void main() {
    vec4 a = u; if ((m4 * u).x + (n4 * w).y > (n4 * u).z) a = w;
    gl_FragColor = a;
}
