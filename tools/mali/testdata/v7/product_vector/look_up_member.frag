// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 u;
varying mediump vec4 w;
uniform sampler2D s;
struct S { float a; mat3 m; };
uniform S q0;
uniform float k;
void main() {
    gl_FragColor = vec4(q0.m * texture2D(s, u.xy).rgb, 1.0);
}
