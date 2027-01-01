#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 d;
out highp vec4 z;
struct S { vec3 p; float w; };
void f(vec4 v, out S x) { x.p = v.xyz; x.w = v.w * v.x; }
void main() {
    S t; f(d, t); vec4 c = vec4(t.p, t.w);
    z = c;
    gl_Position = pos;
}
