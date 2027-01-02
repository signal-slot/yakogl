#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
uniform float k;
out vec4 o;
struct S { float a; float b; };
S G;
float f(S x, float y) { return x.a * y + x.b; }
float h() { G.a = k; return d.z; }
void main() {
    S s = S(d.x, d.y); o = vec4(f(G = s, h()));
}
