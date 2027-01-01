#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 pos;
in mediump vec4 d;
out highp vec4 z;
uniform float k;
vec3 f(vec3 x[2], float t) { return x[0] * t + x[1]; }
void main() {
    vec3 t[2]; t[0] = d.xyz; t[1] = d.yzw; vec4 c = vec4(f(t, k), d.w);
    z = c;
    gl_Position = pos;
}
