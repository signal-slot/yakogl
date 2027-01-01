// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
uniform mat4 n4;
uniform bool q;
void main() {
    vec4 a = q ? m4 * (n4 * u) : w;
    gl_FragColor = a;
}
