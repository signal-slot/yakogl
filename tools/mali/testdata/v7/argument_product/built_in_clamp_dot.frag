// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m;
uniform float k;
void main() {
    gl_FragColor = vec4(clamp(dot(m * u.xyz, w.xyz), 0.0, 1.0), w.xyz);
}
