#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in vec4 pos;
in highp vec4 u;
in mediump vec4 w;
out highp vec4 z;
uniform mat4x2 m;
uniform mat4x2 n;
uniform mat2x4 tn;
uniform mat2x4 nn;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    vec2 a = w.xy; if (k > 0.5) a = outerProduct(u.xy, w.xyzw) * u.xyzw;
    z = vec4(a, 0.0, 1.0);
    gl_Position = pos;
}
