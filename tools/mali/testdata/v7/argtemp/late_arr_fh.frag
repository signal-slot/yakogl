#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
uniform float k;
out vec4 o;
float G[2];
float f(float x[2], float y) { return x[0] * y + x[1]; }
float h() { G[0] = k; return d.z; }
void main() {
    G[0] = d.x; G[1] = d.y; float t[2] = G; o = vec4(f(t, h()));
}
