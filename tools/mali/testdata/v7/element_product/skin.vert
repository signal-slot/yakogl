// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
attribute vec4 a_position;
attribute mediump vec4 a_normal;
attribute vec2 a_bones;
varying mediump vec4 v;
uniform mediump mat4 u_bones[8];
void main() {
    mediump vec4 n = u_bones[int(a_bones.x)] * a_normal * 0.75 + u_bones[int(a_bones.y)] * a_normal * 0.25;
    gl_Position = a_position;
    v = n;
}
