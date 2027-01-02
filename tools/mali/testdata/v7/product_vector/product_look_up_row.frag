// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m;
uniform float k;
uniform sampler2D s;
uniform mat3 m2;
uniform vec4 c4;
void main() {
    gl_FragColor = vec4((texture2D(s, u.xy).xyz * m2) * m, 1.0);
}
