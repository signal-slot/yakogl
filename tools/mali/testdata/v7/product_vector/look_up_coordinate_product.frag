// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform mat3 m;
uniform float k;
uniform mat4 r4;
void main() {
    gl_FragColor = vec4(m * texture2D(s, (r4 * u).xy).rgb, 1.0);
}
