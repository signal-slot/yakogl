#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
precision mediump int;
in highp vec4 u;
in mediump vec4 w;
uniform float k;
uniform int n;
uniform bool q;
uniform bvec4 p;
uniform vec4 z;
uniform uvec4 y;
uniform ivec4 t;
out vec4 o;
void main() {
    o = mix(vec4(0.25, 0.5, 1.0, 2.0), vec4(4.0, 3.0, 2.0, 1.0), bvec4(true, false, true, false)) * w;
}
