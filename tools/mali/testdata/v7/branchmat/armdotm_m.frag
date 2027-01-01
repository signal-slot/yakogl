// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m3;
uniform float k;
void main() {
    float a = u.x < 0.0 ? max(dot(m3 * u.xyz, w.xyz), 0.0) : k;
    gl_FragColor = vec4(a);
}
