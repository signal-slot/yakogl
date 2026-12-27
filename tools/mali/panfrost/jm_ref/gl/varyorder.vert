// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// gl_test case 209 (varyorder, varyorder_src): three varyings in this order.
attribute vec4 a_pos;
attribute vec4 a_a;
attribute vec2 a_uv;
attribute vec4 a_b;
varying vec4 v_a;
varying vec2 v_uv;
varying vec4 v_b;
void main() {
    gl_Position = a_pos;
    v_a = a_a;
    v_uv = a_uv;
    v_b = a_b;
}
