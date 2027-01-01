#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 d;
out highp vec4 z;
struct Material { vec3 albedo; float rough; float metal; };
uniform Material ma;
vec3 f(Material m, vec3 p) {
    m.rough *= p.x;
    m.albedo += p;
    return m.albedo * m.rough;
}
void main() {
    vec3 c = f(ma, d.xyz);
    z = vec4(c, d.w);
    gl_Position = pos;
}
