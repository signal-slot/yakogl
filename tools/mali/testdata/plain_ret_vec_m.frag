// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
vec3 f(vec3 x) {
    if (x.x < u.x) {
        return normalize(x);
    }
    return max(x, u.xyz);
}
void main() {
    gl_FragColor = vec4(f(v.xyz), 1.0);
}
