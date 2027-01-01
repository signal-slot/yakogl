// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m3;
void main() {
    vec4 a = u; if (all(lessThan(m3 * u.xyz, w.xyz))) a = w;
    gl_FragColor = a;
}
