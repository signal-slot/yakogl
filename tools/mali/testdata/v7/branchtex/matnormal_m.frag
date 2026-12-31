// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform mat3 m3;
uniform bool q;
void main() {
    vec3 n = q ? normalize(m3 * (texture2D(s, u.xy).xyz * 2.0 - 1.0)) : u.xyz;
    gl_FragColor = vec4(n, 1.0);
}
