#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 pos;
in mediump vec4 d;
out highp vec4 z;
uniform mat3 a;
vec3 f(mat3 x, vec3 v) { return x * v; }
void main() {
    vec4 c = vec4(f(a, d.xyz), d.w);
    z = c;
    gl_Position = pos;
}
