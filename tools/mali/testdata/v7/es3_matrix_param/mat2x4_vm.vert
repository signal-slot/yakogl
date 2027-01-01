#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 pos;
in mediump vec4 d;
out highp vec4 z;
uniform mat2x4 Nmat2x4;
vec4 f(mat2x4 x, vec2 v) { return x * v; }
void main() {
    vec4 c = vec4(f(Nmat2x4, d.xy));
    z = c;
    gl_Position = pos;
}
