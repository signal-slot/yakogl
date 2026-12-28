#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in vec4 a_pos;
in vec4 a_v;
in vec2 a_i;
in vec4 a_j;
out vec4 v_v;
void main() {
    gl_Position = a_pos + vec4(a_i, 0.0, 0.0);
    gl_PointSize = a_i.x;
    v_v = a_v + a_j;
}
