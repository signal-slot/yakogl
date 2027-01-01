// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
// A row vector in a local times a matrix of an array, at one place and at an index.
struct Joint {
    mat4 rest;
};
uniform mat4 u_bones[4];
uniform mediump mat4 u_tint[2];
uniform Joint u_joint[2];
uniform int u_at;
attribute vec4 a_position;
attribute mediump vec4 a_color;
varying mediump vec4 v_color;
void main() {
    vec4 p = a_position * 2.0;
    vec4 q = p * u_bones[u_at];
    vec4 r = q * u_bones[1] + a_position;
    gl_Position = r * u_joint[u_at].rest;
    mediump vec4 c = a_color * 0.5;
    v_color = c * u_tint[u_at];
}
