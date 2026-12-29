#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
in highp vec4 a_pos;
uniform highp vec4 h;
uniform highp sampler2DShadow u_s;
out highp vec4 v;
void main() {
    gl_Position = a_pos;
    vec3 t = a_pos.xyz * h.xyz;
    v = vec4(textureLod(u_s, normalize(sqrt(abs(t) + 0.25)), 0.0));
}
