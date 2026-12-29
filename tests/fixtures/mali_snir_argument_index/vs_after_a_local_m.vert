// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 u[8];
uniform mediump int i, j;
void main() {
    vec4 a = a_pos * 2.0;
    float d = distance(a.xy, u[i].xy);
    v_o = a * d;
    gl_Position = a_pos;
}
