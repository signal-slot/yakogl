#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mediump sampler2DShadow u_s;
layout(location = 0) out vec4 o_color;
void main() {
    vec3 t = v.xyz * h.xyz;
    o_color = vec4(textureOffset(u_s, normalize(sqrt(abs(t) + 0.25)), ivec2(1, -2)));
}
