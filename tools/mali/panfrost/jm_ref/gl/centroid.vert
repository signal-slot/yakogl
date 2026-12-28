#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in highp vec4 a_pos;
centroid out highp vec2 v_c;
centroid out mediump vec3 v_m;
out highp vec2 v_s;
void main() {
    gl_Position = a_pos;
    v_c = a_pos.xy;
    v_m = a_pos.yxz * 0.5;
    v_s = a_pos.yx * a_pos.yx;
}
