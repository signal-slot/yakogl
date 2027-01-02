#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
uniform float k;
out vec4 o;
mat2 G;
float f(mat2 m, float y) { return m[0].x * y + m[1].y; }
mat2 g() { return G; }
float h() { G[0] = vec2(k); return d.z; }
void main() {
    G = mat2(d.x, 0., 0., d.y); mat2 t = G; o = vec4(f(t, h()));
}
