#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
centroid in highp vec2 v_c;
centroid in mediump vec3 v_m;
in highp vec2 v_s;
layout(location = 0) out mediump vec4 o_c;
void main() {
    o_c = vec4(v_c * v_s, v_m.xy * v_m.z);
}
