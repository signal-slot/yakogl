#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
out vec4 o;
uniform mat3 a;
vec3 f(mat3 x, vec3 v) { x[1] = v; return x * v; }
void main() {
    vec4 c = vec4(f(a, d.xyz), d.w);
    o = c;
}
