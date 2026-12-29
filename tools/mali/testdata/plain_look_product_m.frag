// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
uniform mat3 m;
void main() {
    vec3 w = m * v.xyz;
    vec2 p = w.xy / w.z;
    vec4 c = texture2D(s, p);
    gl_FragColor = c * u;
}
