#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 d;
out highp vec4 z;
struct Light { vec3 pos; vec3 color; float power; };
uniform Light la[4];
uniform int n;
vec3 shade(Light l, vec3 p, vec3 nn) {
    vec3 d = l.pos - p;
    float a = max(dot(nn, normalize(d)), 0.0);
    return l.color * (a * l.power / (1.0 + dot(d, d)));
}
void main() {
    vec3 c = vec3(0.0);
    for (int i = 0; i < n; i++) c += shade(la[i], d.xyz, d.wzy);
    z = vec4(c, d.w);
    gl_Position = pos;
}
