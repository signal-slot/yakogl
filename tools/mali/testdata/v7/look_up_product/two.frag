#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 v;
uniform highp vec4 h;
uniform mat4 m4;
uniform mat2 m2;
uniform highp sampler2D s0;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 p = m4 * v;
    o_color = texture(s0, vec2(length(v.xyz), distance(h.yzww, vec4(0.3) * p)));
}
