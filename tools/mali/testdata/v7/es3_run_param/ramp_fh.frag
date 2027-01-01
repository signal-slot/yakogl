#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
out vec4 o;
uniform float k;
vec3 ramp(vec3 x[3], float t) { return mix(mix(x[0], x[1], t), x[2], t); }
void main() {
    vec3 t[3];
    t[0] = d.xyz;
    t[1] = d.wzy;
    t[2] = vec3(k);
    vec3 c = ramp(t, d.w);
    o = vec4(c, d.w);
}
