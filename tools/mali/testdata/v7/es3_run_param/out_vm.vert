#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 pos;
in mediump vec4 d;
out highp vec4 z;
struct Material { vec3 albedo; float rough; float metal; };
uniform float k;
void mk(vec4 v, out Material m) {
    m.albedo = v.xyz;
    m.rough = v.w * k;
    m.metal = 1.0 - v.x;
}
void main() {
    Material m;
    mk(d, m);
    vec3 c = m.albedo * m.rough + vec3(m.metal);
    z = vec4(c, d.w);
    gl_Position = pos;
}
