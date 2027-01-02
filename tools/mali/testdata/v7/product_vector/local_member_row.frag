// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
struct S { float a; mat3 m; };
uniform S q0;
uniform float k;
uniform vec4 c4;
void main() {
    vec3 t = w.yzw;
    gl_FragColor = vec4(t * q0.m, 1.0);
}
