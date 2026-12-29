// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 u[8];
uniform mediump int i, j;
void main() {
    float s = 0.0;
    for (int k = 0;
    k < 8;
    k++) { s += distance(a_pos.xy, u[k].xy);
    } v_o = vec4(s);
    gl_Position = a_pos;
}
