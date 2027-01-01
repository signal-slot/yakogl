#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in vec4 pos;
in highp vec4 u;
in mediump vec4 w;
out highp vec4 z;
uniform mat4 m;
uniform mat4 n;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    vec4 a = outerProduct(vec4(1.0, 2.0, 0.5, 4.0), u.xyzw) * u.xyzw;
    z = a;
    gl_Position = pos;
}
