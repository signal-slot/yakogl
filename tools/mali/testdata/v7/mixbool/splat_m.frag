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
    o = mix(w, w.wzyx, bvec4(true)) * k
        + mix(w, u, bvec4(false))
        + vec4(mix(w.xyz * k, w.wzy, bvec3(true)), mix(1.0, w.x, false))
        + vec4(mix(w.xy, w.zw, bvec2(false)), mix(vec2(1.0), w.yx, bvec2(true)));
}
