// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m0;
uniform float k;
uniform vec4 c4;
void main() {
    mat3 m = m0;
    m[0] *= k;
    gl_FragColor = vec4(u.yzw * m, 1.0);
}
