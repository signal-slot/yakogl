#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 d;
out highp vec4 z;
uniform mat4 m;
vec4 f(const mat4 x, const vec4 v) { return x * v; }
void main() {
    vec4 c = f(m, d);
    z = c;
    gl_Position = pos;
}
