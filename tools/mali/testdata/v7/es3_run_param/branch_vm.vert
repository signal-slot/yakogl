#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 pos;
in mediump vec4 d;
out highp vec4 z;
struct Light { vec3 pos; vec3 color; float power; };
uniform Light li;
uniform float k;
vec3 shade(Light l, vec3 p, vec3 nn) {
    vec3 d = l.pos - p;
    float a = max(dot(nn, normalize(d)), 0.0);
    return l.color * (a * l.power / (1.0 + dot(d, d)));
}
void main() {
    vec3 c = k > 0.5 ? shade(li, d.xyz, d.wzy) : d.xyz;
    z = vec4(c, d.w);
    gl_Position = pos;
}
