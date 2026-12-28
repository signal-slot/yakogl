#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
flat in highp int v_i;
flat in highp uvec2 v_u;
flat in highp float v_f;
in highp vec4 v_v;
layout(location = 0) out mediump vec4 o_c;
void main() {
    o_c = vec4(float(v_i), vec2(v_u), v_f) * 0.1 + fwidth(v_v);
    gl_FragDepth = v_v.x * 0.5 + 0.5;
}
