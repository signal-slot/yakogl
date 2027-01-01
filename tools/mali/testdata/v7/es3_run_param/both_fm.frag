#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
out vec4 o;
struct Light { vec3 pos; vec3 color; float power; };
struct Material { vec3 albedo; float rough; float metal; };
uniform Light li;
uniform Material ma;
vec3 f(Light l, Material m, vec3 p) {
    vec3 h = normalize(l.pos - p);
    return m.albedo * l.color * (1.0 - m.metal) + vec3(pow(max(h.z, 0.0), m.rough * 8.0 + 1.0));
}
void main() {
    vec3 c = f(li, ma, d.xyz);
    o = vec4(c, d.w);
}
