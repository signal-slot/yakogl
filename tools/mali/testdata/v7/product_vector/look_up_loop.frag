// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform mat3 m;
uniform float k;
void main() {
    vec3 o = w.xyz;
    for (int i = 0; i < 3; i++) o += texture2D(s, u.xy).rgb * m;
    gl_FragColor = vec4(o, 1.0);
}
