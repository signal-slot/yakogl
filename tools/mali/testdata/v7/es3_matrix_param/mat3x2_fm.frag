#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
out vec4 o;
uniform mat3x2 Nmat3x2;
vec2 f(mat3x2 x, vec3 v) { return x * v; }
void main() {
    vec4 c = vec4(f(Nmat3x2, d.xyz), d.zw);
    o = c;
}
