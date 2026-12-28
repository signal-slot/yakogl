#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
precision highp int;
uniform highp usampler2DArray a;
uniform highp isampler3D b;
uniform highp usamplerCube c;
uniform highp isampler2DArray d;
in vec4 v_v;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = vec4(texture(a, v_v.xyz))
        + vec4(texture(b, v_v.xyz))
        + vec4(texture(c, v_v.xyz))
        + vec4(texture(d, v_v.xyz));
}
