#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
out vec4 o;
struct SA { vec3 p[2]; float w; };
uniform float k;
vec3 f(SA x) { return x.p[0] * x.w + x.p[1]; }
void main() {
    SA t; t.p[0] = d.xyz; t.p[1] = d.yzw; t.w = k; vec4 c = vec4(f(t), d.w);
    o = c;
}
