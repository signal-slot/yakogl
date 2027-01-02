// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
precision mediump int;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform mat3 m[3];
uniform int j;
uniform float k;
void main() {
    gl_FragColor = vec4(m[j] * texture2D(s, u.xy).rgb, 1.0);
}
