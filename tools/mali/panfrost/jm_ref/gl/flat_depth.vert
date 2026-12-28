#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in highp vec4 a_pos;
flat out highp int v_i;
flat out highp uvec2 v_u;
flat out highp float v_f;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos;
    v_i = int(a_pos.x * 4.0);
    v_u = uvec2(3u, 5u);
    v_f = a_pos.y;
    v_v = a_pos;
}
