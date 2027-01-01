// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m3;
uniform bool q;
void main() {
    vec4 a = q ? vec4(u.xyz * m3, 1.0) : w;
    gl_FragColor = a;
}
