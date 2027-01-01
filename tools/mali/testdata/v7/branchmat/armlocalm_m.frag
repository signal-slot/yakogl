// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
uniform vec4 r;
uniform bool q;
void main() {
    mat4 l = m4; l[1] = r; vec4 a = q ? l * u : w;
    gl_FragColor = a;
}
