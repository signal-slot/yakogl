#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
uniform float k;
out vec4 o;
struct S { float a; float b; };
S G;
float f(S x, S y) { return x.a * d.z + y.b; }
S g(float v) { G.a = v; return G; }
void main() {
    G.b = d.y; o = vec4(f(g(d.x), g(k)));
}
