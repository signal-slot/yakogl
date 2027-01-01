#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
out vec4 o;
uniform mat2 m2;
vec2 f(mat2 x, vec2 v) { return x * v; }
void main() {
    vec4 c = vec4(f(m2, d.xy), d.zw);
    o = c;
}
