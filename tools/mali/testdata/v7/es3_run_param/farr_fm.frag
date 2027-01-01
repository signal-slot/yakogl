#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
out vec4 o;
uniform float k;
float f(float x[4]) { return x[0] * x[1] + x[3]; }
void main() {
    float t[4]; t[0] = d.x; t[1] = d.y; t[2] = k; t[3] = d.w; vec4 c = d * f(t);
    o = c;
}
