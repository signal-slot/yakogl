#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
uniform float k;
out vec4 o;
float G[2];
float f(float x[2], float y[2]) { return x[0] * d.z + y[1]; }
float[2] g(float v) { G[0] = v; return G; }
void main() {
    G[1] = d.y; o = vec4(f(g(d.x), g(k)));
}
