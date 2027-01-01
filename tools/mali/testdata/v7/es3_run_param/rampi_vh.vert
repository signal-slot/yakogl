#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 d;
out highp vec4 z;
uniform float k;
uniform int n;
vec3 pick(vec3 x[3], int j) { return x[j]; }
void main() {
    vec3 t[3];
    t[0] = d.xyz;
    t[1] = d.wzy;
    t[2] = vec3(k);
    vec3 c = pick(t, n);
    z = vec4(c, d.w);
    gl_Position = pos;
}
