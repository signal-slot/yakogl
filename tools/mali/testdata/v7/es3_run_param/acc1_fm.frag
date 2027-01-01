#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
out vec4 o;
struct Light { vec3 pos; vec3 color; float power; };
struct Acc { vec3 diff; vec3 spec; };
uniform Light li;
void add(Light l, vec3 p, inout Acc a) {
    a.diff += l.color * l.power;
    a.spec += l.color * p;
}
void main() {
    Acc a;
    a.diff = d.xyz;
    a.spec = vec3(0.0);
    add(li, d.xyz, a);
    add(li, d.wzy, a);
    vec3 c = a.diff * 0.5 + a.spec;
    o = vec4(c, d.w);
}
