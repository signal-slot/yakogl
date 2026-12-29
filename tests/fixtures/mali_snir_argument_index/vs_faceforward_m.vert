// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 u[8];
uniform mediump int i, j;
void main() {
    v_o = a_pos;
    if (a_pos.w > 0.0) {
        v_o = vec4(faceforward(u[i].xyz, a_pos.xyz, u[j].xyz), 1.0);
    }
    gl_Position = a_pos;
}
