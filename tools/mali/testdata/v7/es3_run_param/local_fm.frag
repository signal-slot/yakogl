#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
out vec4 o;
struct Light { vec3 pos; vec3 color; float power; };
uniform float k;
vec3 shade(Light l, vec3 p, vec3 nn) {
    vec3 d = l.pos - p;
    float a = max(dot(nn, normalize(d)), 0.0);
    return l.color * (a * l.power / (1.0 + dot(d, d)));
}
void main() {
    Light l;
    l.pos = d.xyz;
    l.color = vec3(k, 0.5, 1.0);
    l.power = k;
    vec3 c = shade(l, d.wzy, d.yzx);
    o = vec4(c, d.w);
}
