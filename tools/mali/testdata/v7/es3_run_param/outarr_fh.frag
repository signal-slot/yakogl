#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
out vec4 o;
void f(vec4 v, out float x[3]) { x[0] = v.x; x[1] = v.y; x[2] = v.z * v.w; }
void main() {
    float t[3]; f(d, t); vec4 c = vec4(t[0], t[1], t[2], t[0] * t[2]);
    o = c;
}
