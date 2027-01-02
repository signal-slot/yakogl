#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
uniform float k;
out vec4 o;
struct S { float a; float b; };
float G;
float f(S x, float y) { return x.a * y + x.b; }
float h() { G = k; return d.z; }
void main() {
    G = d.x; o = vec4(f(S(G, d.y), h()));
}
