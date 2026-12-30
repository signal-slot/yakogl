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
out vec4 o;
void main() {
    bvec3 b = lessThan(w.xyz, vec3(k)); o = vec4(1.0); o.xyz = mix(mix(w.xyz, w.wzy, b), w.xyz, 0.25);
}
