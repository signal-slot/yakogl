// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
precision mediump float;
varying mediump vec4 v;
uniform highp mat3 u_turn[3];
uniform mat3 u_part;
uniform int u_i;
void main() {
    vec3 n = u_turn[u_i] * (u_part * v.xyz);
    highp vec3 m = u_part * (u_turn[1] * v.xyz);
    gl_FragColor = vec4(n + m, 1.0);
}
