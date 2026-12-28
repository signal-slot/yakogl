#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
precision highp int;
uniform highp sampler2D a;
uniform highp sampler2DArray b;
uniform highp sampler3D c;
uniform highp samplerCube d;
in vec4 v_v;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = vec4(textureSize(a, 0), textureSize(d, 1))
        + vec4(textureSize(b, 0), 1)
        + vec4(textureSize(c, 0), 1)
        + texture(a, v_v.xy);
}
