#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
out vec4 o;
uniform mat3 a;
uniform float k;
vec3 f(mat3 x, vec3 v) { return x * v; }
void main() {
    mat3 t = a * k; vec4 c = vec4(f(t, d.xyz) + t[0], d.w);
    o = c;
}
