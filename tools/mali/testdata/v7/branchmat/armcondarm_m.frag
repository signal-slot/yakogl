// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
uniform mat4 n4;
uniform vec4 r;
void main() {
    vec4 a = (m4 * u).x > 0.5 ? n4 * w : r;
    gl_FragColor = a;
}
