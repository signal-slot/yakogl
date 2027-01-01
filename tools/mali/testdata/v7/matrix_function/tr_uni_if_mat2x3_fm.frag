#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat2x3 m;
uniform mat2x3 n;
uniform mat3x2 tn;
uniform mat3x2 nn;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    vec2 a = w.xy; if (k > 0.5) a = transpose(m) * u.xyz;
    z = vec4(a, 0.0, 1.0);
}
