// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform mat4 m4;
void main() {
    vec4 a = u; if ((m4 * u).y > texture2D(s, u.xy).x) a = w;
    gl_FragColor = a;
}
