// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
attribute highp vec4 a_pos;
attribute vec4 a_j;
attribute vec4 a_w;
varying vec4 v;
uniform mat4 b[8];
uniform highp mat4 vp;
uniform int i;
void main() {
    gl_Position = a_pos;
    mat4 m = a_w.x * b[int(a_j.x)] + a_w.y * b[int(a_j.y)] + a_w.z * b[int(a_j.z)] + a_w.w * b[int(a_j.w)];
    vec4 p = m * vec4(a_pos.xyz, 1.0);
    v = vec4(mat3(m[0].xyz, m[1].xyz, m[2].xyz) * a_w.xyz, p.w);
    gl_Position = vp * p;
}
