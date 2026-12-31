// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
precision mediump float;
varying mediump vec4 v;
uniform mat3 u_turn[3];
uniform int u_i;
void main() {
    vec3 n = u_turn[u_i] * v.xyz;
    gl_FragColor = vec4(n, 1.0);
}
