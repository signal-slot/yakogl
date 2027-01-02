// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform mat3 m0;
uniform float k;
void main() {
    mat3 m = m0;
    m[0] *= k;
    gl_FragColor = vec4(texture2D(s, u.xy).rgb * m, 1.0);
}
