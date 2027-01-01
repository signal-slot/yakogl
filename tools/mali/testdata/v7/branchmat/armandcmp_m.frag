// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat4 m4;
uniform bool q;
void main() {
    bool b = q && m4 * u == w;
    gl_FragColor = vec4(b);
}
