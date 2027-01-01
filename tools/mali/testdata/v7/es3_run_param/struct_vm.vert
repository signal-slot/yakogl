#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 pos;
in mediump vec4 d;
out highp vec4 z;
struct S { vec3 p; float w; };
uniform float k;
vec3 f(S x, vec3 v) { return x.p * x.w + v; }
void main() {
    S t; t.p = d.xyz; t.w = k; vec4 c = vec4(f(t, d.yzw), d.w);
    z = c;
    gl_Position = pos;
}
