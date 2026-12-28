// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
attribute highp vec4 a_pos;
attribute vec4 a_j;
attribute vec4 a_w;
varying vec4 v;
uniform mat4 b[8];
uniform highp mat4 vp;
uniform int i;
void main() {
    gl_Position = a_pos;
    mat4 m = b[i] * a_w.x + b[i + 1] * a_w.y;
    v = m * a_pos;
}
