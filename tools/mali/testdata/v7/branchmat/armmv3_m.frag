// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m3;
uniform bool q;
void main() {
    vec3 a = q ? m3 * u.xyz : w.xyz;
    gl_FragColor = vec4(a, 1.0);
}
