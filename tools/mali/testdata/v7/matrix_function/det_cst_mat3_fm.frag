#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat3 m;
uniform mat3 n;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    float a = determinant(mat3(vec3(1.0, 4.1, 7.2), vec3(2.1, 5.2, 8.3), vec3(3.2, 6.3, 9.4)));
    z = vec4(a);
}
