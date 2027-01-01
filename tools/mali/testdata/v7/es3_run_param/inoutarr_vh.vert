#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 d;
out highp vec4 z;
uniform float k;
void f(inout float x[2], float t) { x[1] = x[0] * t; }
void main() {
    float t[2]; t[0] = d.x; t[1] = d.y; f(t, k); vec4 c = vec4(t[0], t[1], d.zw);
    z = c;
    gl_Position = pos;
}
