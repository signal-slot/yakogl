// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D t;
vec3 g(vec3 n) {
    vec3 c = u.xyz;
    c += n * n.x;
    return c;
}
void main() {
    gl_FragColor = vec4(texture2D(t, v.xy).rgb * g(v.xyz), 1.0);
}
