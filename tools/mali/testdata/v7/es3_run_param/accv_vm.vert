#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 pos;
in mediump vec4 d;
out highp vec4 z;
struct Light { vec3 pos; vec3 color; float power; };
uniform Light la[4];
void add(Light l, vec3 p, inout vec3 a) { a += l.color * max(dot(l.pos, p), 0.0); }
void main() {
    vec3 c = vec3(0.1);
    for (int i = 0; i < 4; i++) add(la[i], d.xyz, c);
    z = vec4(c, d.w);
    gl_Position = pos;
}
