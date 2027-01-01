#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
out vec4 o;
uniform float k;
void add(inout float h[4], float v) { h[0] += v; h[1] += v * v; h[3] = h[2] * v; }
void main() {
    float h[4];
    h[0] = d.x; h[1] = d.y; h[2] = d.z; h[3] = k;
    add(h, d.w);
    add(h, k);
    vec3 c = vec3(h[0], h[1], h[3]);
    o = vec4(c, d.w);
}
