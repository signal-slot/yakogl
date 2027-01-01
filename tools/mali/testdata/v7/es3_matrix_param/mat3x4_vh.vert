#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 d;
out highp vec4 z;
uniform mat3x4 Nmat3x4;
vec4 f(mat3x4 x, vec3 v) { return x * v; }
void main() {
    vec4 c = vec4(f(Nmat3x4, d.xyz));
    z = c;
    gl_Position = pos;
}
