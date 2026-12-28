// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
uniform float f;
void main() {
    vec3 n = normalize(v.xyz);
    vec3 c = texture2D(s, n.xy).rgb;
    vec3 b = texture2D(s, v.zw).rgb;
    gl_FragColor = vec4(mix(b, c, f), 1.0);
}
