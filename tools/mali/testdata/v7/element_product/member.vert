// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
attribute vec4 a_position;
attribute mediump vec4 a_normal;
attribute vec2 a_bones;
varying mediump vec4 v;
struct Part { mediump mat3 turn; mediump float shine; };
uniform Part u_part;
void main() {
    mediump vec3 n = u_part.turn * a_normal.xyz;
    gl_Position = a_position;
    v = vec4(n, u_part.shine);
}
