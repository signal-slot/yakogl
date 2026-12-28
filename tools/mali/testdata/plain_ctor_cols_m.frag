// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
uniform mat4 m;
void main() {
    gl_FragColor = vec4(mat3(m[0].xyz, m[1].xyz, m[2].xyz) * v.xyz, 1.0);
}
