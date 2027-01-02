// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
precision mediump int;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m[3];
uniform int j;
uniform float k;
uniform sampler2D s;
uniform vec4 c4;
void main() {
    vec3 t = texture2D(s, u.xy).xyz;
    gl_FragColor = vec4(t * m[j], 1.0);
}
