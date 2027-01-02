// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m[3];
uniform float k;
void main() {
    gl_FragColor = vec4(clamp(m[1] * u.xyz, 0.0, 1.0), 1.0);
}
