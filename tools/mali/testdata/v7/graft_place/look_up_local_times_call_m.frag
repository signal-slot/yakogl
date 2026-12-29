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
    vec3 b = texture2D(t, v.xy).rgb;
    gl_FragColor = vec4(b * g(normalize(v.xyz)), 1.0);
}
