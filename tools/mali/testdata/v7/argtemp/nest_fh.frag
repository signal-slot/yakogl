#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
uniform float k;
out vec4 o;
float G[2];
float[2] g(float v) { G[0] = v; return G; }
float[2] p(float x[2]) { G[1] = x[0] * d.w; return G; }
float f(float x[2], float y[2]) { return x[0] * d.z + x[1] + y[0]; }
void main() {
    G[1] = d.y; o = vec4(f(p(g(d.x)), g(k)));
}
