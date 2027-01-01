#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat2 m;
uniform mat2 n;
uniform mat2 t;
uniform mat4 f4;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    mat2 p = mat2(k, 0.5, w.x, 2.0); vec2 a = transpose(p) * u.xy;
    z = vec4(a, 0.0, 1.0);
}
