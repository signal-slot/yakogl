#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
out vec4 o;
uniform mat4x3 Nmat4x3;
vec3 f(mat4x3 x, vec4 v) { return x * v; }
void main() {
    vec4 c = vec4(f(Nmat4x3, d), d.w);
    o = c;
}
