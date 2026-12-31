// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
attribute vec4 a_position;
attribute mediump vec4 a_normal;
attribute vec2 a_bones;
varying mediump vec4 v;
uniform mediump mat3 u_bones[4];
void main() {
    vec3 n = u_bones[2] * a_position.xyz;
    gl_Position = a_position;
    v = vec4(n, 1.0);
}
