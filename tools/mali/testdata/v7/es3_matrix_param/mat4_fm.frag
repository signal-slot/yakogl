#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in mediump vec4 d;
out vec4 o;
uniform mat4 m;
vec4 f(mat4 x, vec4 v) { return x * v; }
void main() {
    vec4 c = f(m, d);
    o = c;
}
