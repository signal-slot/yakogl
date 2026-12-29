// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
vec3 g(vec3 n) {
    vec3 c = u.xyz;
    c += n * n.x;
    return c;
}
void main() {
    vec3 b = v.xyz * u.xyz;
    gl_FragColor = vec4(b * g(v.xyz - u.yzw), 1.0);
}
