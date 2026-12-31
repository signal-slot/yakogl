// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform mat3 m3;
uniform vec4 r;
uniform bool q;
void main() {
    gl_FragColor = q ? texture2D(s, (m3 * u.xyz).xy) : r;
}
