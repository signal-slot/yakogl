// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 u[8];
uniform mediump int i, j;
void main() {
    v_o = vec4(smoothstep(0.0, u[i].x, a_pos.x));
    gl_Position = a_pos;
}
