#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
in highp vec4 u;
in mediump vec4 w;
uniform float k;
uniform int n;
uniform bool q;
uniform bvec4 p;
uniform bvec4 ba4[3];
uniform vec4 fa4[3];
out vec4 o;
void main() {
    bvec4 b = p.xyzw;
    o = vec4(mix(vec4(k), w.xyzw, not(b)));
}
