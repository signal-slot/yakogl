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
    o = mix(vec4(3.0, 1.0, 1.0, 1.0).yyyy, w, p)
        + mix(w.wzyx, vec4(5.0, 2.0, 2.0, 2.0).zzzz, bvec4(true))
        + vec4(mix(vec4(3.0, 1.0, 1.0, 1.0).yyy, vec4(5.0, 2.0, 2.0, 2.0).yyy, p.xyz), 0.0)
        + vec4(mix(vec4(3.0, 1.0, 1.0, 1.0).yy, w.xy, bvec2(false)), mix(w.zw, vec4(5.0, 2.0, 2.0, 2.0).ww, bvec2(q)));
}
