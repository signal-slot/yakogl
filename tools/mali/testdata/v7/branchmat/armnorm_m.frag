// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
uniform mat3 m3;
void main() {
    vec3 a = u.x < 0.0 ? normalize(m3 * u.xyz) : u.xyz;
    gl_FragColor = vec4(a, 1.0);
}
