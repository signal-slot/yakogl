#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
precision highp int;
uniform highp sampler2DArray a;
uniform highp sampler2DArray b;
uniform highp sampler3D c;
uniform highp sampler3D d;
in vec4 v_v;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = texture(a, v_v.xyz)
        + texture(b, v_v.xyz)
        + texture(c, v_v.xyz)
        + texture(d, v_v.xyz);
}
