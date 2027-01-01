// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
uniform bool q;
void main() {
    vec4 t = m4 * u; vec4 a = q ? t : w;
    gl_FragColor = a + t;
}
