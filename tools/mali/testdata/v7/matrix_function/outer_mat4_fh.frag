#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 u;
in mediump vec4 w;
out vec4 z;
uniform mat4 m;
uniform mat4 n;
uniform mat4 t;
uniform mat4 f4;
uniform vec4 r;
uniform float k;
uniform int i;
void main() {
    mat4 p = outerProduct(u.xyzw, w.xyzw); vec4 a = p * u.xyzw;
    z = a;
}
