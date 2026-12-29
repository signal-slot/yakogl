// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform sampler2D s;
uniform mat4 m;
void main() {
    vec3 a = v.xyz;
    for (int i = 0; i < 3; ++i) a = mat3(m[0].xyz, m[1].xyz, m[2].xyz) * a;
    gl_FragColor = vec4(a, 1.0);
}
