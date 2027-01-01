#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 pos;
in mediump vec4 d;
out highp vec4 z;
uniform mat4x2 Nmat4x2;
vec2 f(mat4x2 x, vec4 v) { return x * v; }
void main() {
    vec4 c = vec4(f(Nmat4x2, d), d.zw);
    z = c;
    gl_Position = pos;
}
