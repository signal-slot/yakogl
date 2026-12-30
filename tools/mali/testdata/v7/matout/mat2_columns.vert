// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 a_position;
attribute vec4 a_x;
attribute vec4 a_y;
uniform float u_k;
varying mat2 v_m;
void main() {
    gl_Position = a_position;
    v_m[0] = a_x.xy;
    v_m[1] = a_y.xy;
}
