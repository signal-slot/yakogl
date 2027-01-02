// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 d;
uniform float k;
struct S { float a; float b; };
S G;
float f(S x, S y) { return x.a * d.z + y.b; }
S g(float v) { G.a = v; return G; }
void main() {
    G.b = d.y; gl_FragColor = vec4(f(g(d.x), g(k)));
}
