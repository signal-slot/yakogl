#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
uniform float k;
out vec4 o;
struct S { float a; float b; };
S G;
float h() { G.a = k; return d.z; }
void main() {
    G = S(d.x, d.y); S t = G; float y = h(); o = vec4(t.a * y + t.b);
}
