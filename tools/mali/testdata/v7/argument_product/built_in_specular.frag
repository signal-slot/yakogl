// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m;
uniform float k;
void main() {
    gl_FragColor = vec4(pow(max(dot(normalize(m * u.xyz), normalize(w.xyz)), 0.0), 8.0), w.xyz);
}
