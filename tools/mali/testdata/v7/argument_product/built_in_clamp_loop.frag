// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m;
uniform float k;
void main() {
    vec4 o = w;
    for (int i = 0; i < 3; i++) o += vec4(clamp(m * u.xyz, 0.0, 1.0), 1.0);
    gl_FragColor = o;
}
