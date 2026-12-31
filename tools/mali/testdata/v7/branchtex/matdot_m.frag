// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform mat3 m3;
uniform float k;
uniform bool q;
void main() {
    gl_FragColor = vec4(q ? dot(texture2D(s, u.xy).xyz, m3 * u.xyz) : k);
}
