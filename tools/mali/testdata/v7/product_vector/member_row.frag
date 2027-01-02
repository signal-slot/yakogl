// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying highp vec4 u;
varying mediump vec4 w;
struct S { float a; mat4 m; };
uniform S q0;
uniform float k;
void main() {
    gl_FragColor = u.xyzw * q0.m;
}
