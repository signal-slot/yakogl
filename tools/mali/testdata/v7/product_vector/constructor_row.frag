// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
uniform mat3 m;
uniform float k;
uniform sampler2D s;
uniform vec4 c4;
void main() {
    gl_FragColor = vec4(vec3(texture2D(s, u.xy).xy, 1.0) * m, 1.0);
}
