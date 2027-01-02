// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
uniform mat3 m;
uniform float k;
void main() {
    vec4 o = w;
    if (u.x > 0.5) o = vec4(m * texture2D(s, u.xy).rgb, 1.0);
    gl_FragColor = o;
}
