#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in highp vec4 a_pos;
in highp ivec4 a_i;
in highp uvec4 a_u;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos + vec4(a_i);
    v_v = vec4(a_u >> 1u);
}
