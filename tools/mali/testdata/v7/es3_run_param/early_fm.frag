#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
out vec4 o;
struct Light { vec3 pos; vec3 color; float power; };
uniform Light li;
vec3 f(Light l, vec3 p) {
    if (l.power < 0.1) return vec3(0.0);
    return l.color * dot(l.pos, p);
}
void main() {
    vec3 c = f(li, d.xyz);
    o = vec4(c, d.w);
}
