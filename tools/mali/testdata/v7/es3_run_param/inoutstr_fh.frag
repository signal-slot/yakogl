#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
out vec4 o;
struct S { vec3 p; float w; };
uniform float k;
void f(inout S x, float t) { x.p = x.p * t; }
void main() {
    S t; t.p = d.xyz; t.w = d.w; f(t, k); vec4 c = vec4(t.p, t.w);
    o = c;
}
