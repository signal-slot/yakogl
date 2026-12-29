#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform highp samplerCubeShadow u_c;
layout(location = 0) out vec4 o_color;
void main() {
    vec3 t = v.xyz * h.xyz;
    o_color = vec4(texture(u_c, normalize(sqrt(abs(t.xyzx) + 0.25))));
}
