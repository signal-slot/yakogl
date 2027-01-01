#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
out vec4 o;
struct S { vec3 p; float w; };
uniform S LA[2];
vec3 f(S x, vec3 v) { return x.p * x.w + v; }
void main() {
    vec4 c = vec4(f(LA[1], d.xyz), d.w);
    o = c;
}
