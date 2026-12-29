// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
uniform mat4 m;
void main() {
    vec3 a = mat3(m[0].xyz, m[1].xyz, m[2].xyz) * v.xyz;
    vec3 b = mat3(m[0].xyz, m[1].xyz, m[2].xyz) * u.xyz;
    gl_FragColor = vec4(a * b, 1.0);
}
