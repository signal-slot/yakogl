#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 d;
out highp vec4 z;
struct Material { vec3 albedo; float rough; float metal; };
uniform float k;
Material mk(vec4 v) {
    Material m;
    m.albedo = v.xyz;
    m.rough = v.w * k;
    m.metal = 1.0 - v.x;
    return m;
}
vec3 f(Material m) { return m.albedo * m.rough + vec3(m.metal); }
void main() {
    vec3 c = f(mk(d));
    z = vec4(c, d.w);
    gl_Position = pos;
}
