#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
uniform float k;
out vec4 o;
float K;
float h() { K = k; return d.w * K; }
struct S { float a; float b; };
float f(S x, float y) { return x.a * d.z + x.b + y; }
S g(float v) { return S(v, d.y); }
void main() {
    o = vec4(f(g(d.x), h()));
}
