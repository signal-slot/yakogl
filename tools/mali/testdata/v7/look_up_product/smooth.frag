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
    vec2 p = m2 * v.xy;
    o_color = texture(s0, smoothstep(vec2(-0.5), vec2(1.5), p));
}
