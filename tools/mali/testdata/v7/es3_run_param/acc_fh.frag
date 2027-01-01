#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
out vec4 o;
struct Light { vec3 pos; vec3 color; float power; };
struct Acc { vec3 diff; vec3 spec; };
uniform Light la[4];
void add(Light l, vec3 p, inout Acc a) {
    vec3 d = l.pos - p;
    a.diff += l.color * l.power;
    a.spec += l.color * max(d.z, 0.0);
}
void main() {
    Acc a;
    a.diff = vec3(0.0);
    a.spec = vec3(0.0);
    for (int i = 0; i < 4; i++) add(la[i], d.xyz, a);
    vec3 c = a.diff * 0.5 + a.spec;
    o = vec4(c, d.w);
}
