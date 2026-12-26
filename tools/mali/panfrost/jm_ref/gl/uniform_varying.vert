// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 pos;
uniform float u_x, u_q, u_a, u_b;
varying vec4 v;
void main() {
    gl_Position = pos;
    v = vec4(u_x, u_q, u_a, u_b);
}
