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
uniform bvec3 ba3[3];
uniform vec3 fa3[3];
out vec4 o;
void main() {
    o = vec4(mix(u.xyz, w.wzy, lessThan(w.xyz, fa3[n])), 1.0);
}
