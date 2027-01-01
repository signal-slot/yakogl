#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
out vec4 o;
uniform mat2x3 Nmat2x3;
vec3 f(mat2x3 x, vec2 v) { return x * v; }
void main() {
    vec4 c = vec4(f(Nmat2x3, d.xy), d.w);
    o = c;
}
