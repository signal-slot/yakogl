// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform mat4 b[4];
uniform mat3 c[3];
void main() {
    mat3 m = v.x * c[0] + v.y * c[1] - c[2];
    gl_FragColor = vec4(m * v.xyz, 1.0);
}
