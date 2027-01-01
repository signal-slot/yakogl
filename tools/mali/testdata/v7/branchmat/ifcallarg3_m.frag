// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m3;
uniform mat4 n4;
void main() {
    vec4 a = u; if ((n4 * u).x > normalize(m3 * u.xyz).y) a = w;
    gl_FragColor = a;
}
