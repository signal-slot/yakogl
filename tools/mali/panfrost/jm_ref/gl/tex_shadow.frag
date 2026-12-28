#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
precision highp int;
uniform highp sampler2DShadow a;
uniform highp sampler2DShadow b;
uniform highp sampler2DArrayShadow c;
uniform highp samplerCubeShadow d;
in vec4 v_v;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = vec4(texture(a, v_v.xyz))
        + vec4(texture(b, v_v.xyz))
        + vec4(texture(c, v_v))
        + vec4(texture(d, v_v));
}
