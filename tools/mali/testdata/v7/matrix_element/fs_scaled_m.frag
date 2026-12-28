// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform mat4 b[4];
uniform mat3 c[3];
void main() {
    mat4 m = b[2] * v.x;
    gl_FragColor = m * v;
}
