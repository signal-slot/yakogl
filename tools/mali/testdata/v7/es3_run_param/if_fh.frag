#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
out vec4 o;
struct Light { vec3 pos; vec3 color; float power; };
uniform Light la[4];
uniform float k;
vec3 shade(Light l, vec3 p, vec3 nn) {
    vec3 d = l.pos - p;
    float a = max(dot(nn, normalize(d)), 0.0);
    return l.color * (a * l.power / (1.0 + dot(d, d)));
}
void main() {
    vec3 c = d.xyz;
    if (k > 0.5) c = shade(la[2], d.xyz, d.wzy); else c += shade(la[0], d.xyz, d.wzy);
    o = vec4(c, d.w);
}
