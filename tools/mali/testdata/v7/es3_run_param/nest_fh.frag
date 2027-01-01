#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
out vec4 o;
struct Light { vec3 pos; vec3 color; float power; };
uniform Light li;
float att(Light l, vec3 p) { return l.power / (1.0 + dot(p, p)); }
vec3 f(Light l, vec3 p) { return l.color * att(l, l.pos - p); }
void main() {
    vec3 c = f(li, d.xyz);
    o = vec4(c, d.w);
}
