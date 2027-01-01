#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat4x2 m;
uniform mat4x2 n;
uniform mat2x4 tn;
uniform mat2x4 nn;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    vec4 a = transpose(m) * (m * u.xyzw);
    z = a;
}
